//! Przebieg aktualizacji (PLAN.md §4.2) i sprzątanie `versions\`.
//!
//! ```text
//! <katalog stanu>\
//! ├─ current.json, current.lock          launcher (tp-launcher)
//! ├─ update.lock                         blokada: jedna aktualizacja naraz (nie jest usuwana)
//! └─ versions\
//!    ├─ 1.2.0\                           aktywna / poprzednia – nietykalne
//!    ├─ 1.3.0.tmp\                       pobieranie: archiwum + app\ (rozpakowane)
//!    └─ 1.1.0.trash-<pid>-<n>\           usuwane (stara wersja po przemianowaniu)
//! ```
//!
//! Kolejność [`Updater::install`] (pod `update.lock`):
//! 1. sprzątanie pozostałości (`*.tmp`, `*.trash-*`) po przerwanych próbach;
//! 2. ponowne sprawdzenie reguł na świeżym `current.json` (nowsza wersja, `pinned`,
//!    `failed_versions`);
//! 3. `SHA256SUMS` → skrót archiwum; pobranie archiwum do `versions\<w>.tmp\` z liczeniem
//!    SHA-256 i limitem = rozmiar z API (≤ limit twardy); porównanie rozmiaru i skrótu;
//! 4. bezpieczne rozpakowanie do `versions\<w>.tmp\app\` (pliki utrwalone na dysku);
//! 5. weryfikacja: zawartość paczki, Authenticode (zaufany łańcuch, ten sam wydawca),
//!    wersja w podpisanym programie = wersja wydania;
//! 6. przeniesienie `app\` → `versions\<w>\` jedną operacją (`MoveFileEx`, ponowienia
//!    przy blokadzie antywirusa);
//! 7. `before_activate` (np. snapshot bazy – zadanie „rollback”);
//! 8. atomowa zmiana `current.json` (`StateStore::update` → `activate`; ponowne
//!    sprawdzenie reguł pod blokadą stanu);
//! 9. usunięcie wersji spoza `retained_versions()` (najpierw przemianowanie – wersja
//!    w użyciu nie da się przemianować i zostaje).
//!
//! Przerwanie w dowolnym miejscu (prąd, zamknięcie programu): do kroku 8 `current.json`
//! wskazuje starą wersję, której nic nie dotyka; pozostałości usuwa krok 1/9 następnej
//! próby. Po kroku 8 nowa wersja jest kompletna i zweryfikowana.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tp_launcher::client::LaunchContext;
use tp_launcher::package::is_reparse_point;
use tp_launcher::store::StoreError;
use tp_launcher::user_floor::UserFloorFile;
use tp_launcher::{AppVersion, CurrentState, StateStore};

use crate::archive;
use crate::config::UpdateConfig;
use crate::error::{BlockReason, HttpError, UpdateError};
use crate::github::{self, ReleaseInfo};
use crate::http::{self, HttpClient, Request};
use crate::manifest::{to_hex, Sha256Sums};
use crate::status::{Observer, Phase};
use crate::verify::{AuthenticodeVerifier, PackageVerifier};

/// Blokada aktualizacji w katalogu stanu (lista deinstalacji, Faza 6).
pub const UPDATE_LOCK_FILE: &str = "update.lock";
/// `versions\<wersja>.tmp` – pobieranie w toku (launcher go pomija).
pub const STAGING_SUFFIX: &str = ".tmp";
/// `versions\<nazwa>.trash-<pid>-<n>` – do usunięcia.
pub const TRASH_MARKER: &str = ".trash-";
const STAGED_APP_DIR: &str = "app";

/// Wywołanie przed przełączeniem wersji (np. snapshot bazy). Błąd = brak przełączenia.
pub type BeforeActivate = dyn Fn(&Activation) -> Result<(), String> + Send + Sync;

/// Planowane przełączenie wersji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activation {
    pub from: AppVersion,
    pub to: AppVersion,
}

/// Czy wersja może zostać zainstalowana teraz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Nie nowsza niż aktywna/działająca (także obniżenie i powtórzenie).
    UpToDate,
    Install,
    Blocked(BlockReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallMode {
    /// Automatycznie: tylko gdy [`decide`] = `Install`.
    Auto,
    /// Na prośbę użytkownika („Zainstaluj”): wymaga tylko wersji nowszej od aktywnej;
    /// zdejmuje `pinned`.
    Manual,
}

/// Wynik sprawdzenia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckOutcome {
    /// Najnowsze stabilne wydanie (`None` – brak wydań).
    pub release: Option<ReleaseInfo>,
    pub active: AppVersion,
    pub decision: Decision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub version: AppVersion,
    pub previous: AppVersion,
    /// `false` – wersja była już na dysku (np. poprzednia po powrocie), tylko sprawdzona.
    pub downloaded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoOutcome {
    UpToDate,
    Blocked {
        release: ReleaseInfo,
        reason: BlockReason,
    },
    Installed(Installed),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanupReport {
    pub removed: Vec<String>,
    /// Nie dało się usunąć (np. wersja działa w innej sesji) – próba przy kolejnej okazji.
    pub kept: Vec<String>,
}

/// Reguła automatycznej instalacji (PLAN.md §4.2–4.3): wersja nowsza niż aktywna i niż
/// działająca (obniżenie / powtórzenie = `UpToDate`), nie przy `pinned`, nie wersja
/// porzucona przez crash-fallback, nie przy `current.json` w nowszym formacie.
pub fn decide(state: &CurrentState, running: &AppVersion, candidate: &AppVersion) -> Decision {
    let current = std::cmp::max(&state.active, running);
    if candidate <= current {
        return Decision::UpToDate;
    }
    if state.is_newer_format() {
        return Decision::Blocked(BlockReason::StateReadOnly);
    }
    if state.pinned {
        return Decision::Blocked(BlockReason::Pinned);
    }
    if state.is_failed(candidate) {
        return Decision::Blocked(BlockReason::FailedBefore);
    }
    Decision::Install
}

fn allowed(
    state: &CurrentState,
    running: &AppVersion,
    v: &AppVersion,
    mode: InstallMode,
) -> Result<(), UpdateError> {
    match mode {
        InstallMode::Auto => match decide(state, running, v) {
            Decision::Install => Ok(()),
            Decision::UpToDate => Err(UpdateError::NotNewer {
                candidate: v.clone(),
                current: std::cmp::max(&state.active, running).clone(),
            }),
            Decision::Blocked(r) => Err(UpdateError::Blocked(r)),
        },
        InstallMode::Manual => {
            if v <= &state.active {
                return Err(UpdateError::NotNewer {
                    candidate: v.clone(),
                    current: state.active.clone(),
                });
            }
            if state.is_newer_format() {
                return Err(UpdateError::Blocked(BlockReason::StateReadOnly));
            }
            Ok(())
        }
    }
}

/// Instalacja „dla wszystkich” (decyzja autora 10.12.2026): `current.json` jest
/// zapisywalny dla wszystkich użytkowników, więc jego `pinned` jest pomijane.
/// Zamiast niego:
/// - `machine_pinned` – zasada komputera od administratora (`tp_launcher::policy`);
///   gdy ten użytkownik nie może jej zmienić (`admin = false`), zablokowana jest też
///   ręczna instalacja ([`BlockReason::PinnedByAdmin`]);
/// - świadomy powrót tego użytkownika („Wróć…”, `tp_launcher::user_floor`) działa jak
///   jego własne `pinned`; ręczna instalacja go kończy.
///
/// Po przełączeniu wersji plik progu użytkownika dostaje wersję, która działała (`running` –
/// tę wersję użytkownik uruchomił, `UserFloor::record_run`). Gdy launcher potwierdzi
/// start nowej, próg rośnie do `running` (poprzednia zatwierdzona wersja), więc powrót
/// po awarii i „Wróć…” do wersji, z której zaktualizowano, działają także długo po udanym
/// starcie nowej (decyzja autora 10.12.2026, PLAN.md §4.3); starsze są zablokowane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedPolicy {
    pub machine_pinned: bool,
    pub admin: bool,
    pub user_floor: Option<UserFloorFile>,
}

impl SharedPolicy {
    fn pinned_by_admin(&self) -> bool {
        self.machine_pinned && !self.admin
    }

    /// `pinned` w tej instalacji dla tego użytkownika.
    fn pinned(&self) -> bool {
        self.machine_pinned
            || self
                .user_floor
                .as_ref()
                .is_some_and(|f| f.load().rollback_active())
    }
}

/// Aktualizator. Tani w klonowaniu (wspólne części za `Arc`).
#[derive(Clone)]
pub struct Updater {
    config: UpdateConfig,
    store: StateStore,
    client: Arc<dyn HttpClient>,
    verifier: Arc<dyn PackageVerifier>,
    before_activate: Option<Arc<BeforeActivate>>,
    shared: Option<SharedPolicy>,
}

impl Updater {
    pub fn new(
        config: UpdateConfig,
        store: StateStore,
        client: Arc<dyn HttpClient>,
        verifier: Arc<dyn PackageVerifier>,
    ) -> Self {
        Updater {
            config,
            store,
            client,
            verifier,
            before_activate: None,
            shared: None,
        }
    }

    /// Instalacja „dla wszystkich”: zasady opisane przy [`SharedPolicy`].
    pub fn with_shared_policy(mut self, policy: SharedPolicy) -> Self {
        self.shared = Some(policy);
        self
    }

    /// Stan z `pinned` według [`SharedPolicy`] (bez zasad – z `current.json`).
    fn effective(&self, mut state: CurrentState) -> CurrentState {
        if let Some(p) = &self.shared {
            state.pinned = p.pinned();
        }
        state
    }

    /// [`decide`] z zasadami instalacji „dla wszystkich”.
    fn decide_here(&self, state: &CurrentState, candidate: &AppVersion) -> Decision {
        match decide(state, &self.config.current_version, candidate) {
            Decision::Blocked(BlockReason::Pinned)
                if self
                    .shared
                    .as_ref()
                    .is_some_and(SharedPolicy::pinned_by_admin) =>
            {
                Decision::Blocked(BlockReason::PinnedByAdmin)
            }
            d => d,
        }
    }

    /// [`allowed`] na stanie efektywnym; ręcznie – nie wbrew zasadzie administratora.
    fn allowed_here(
        &self,
        state: &CurrentState,
        v: &AppVersion,
        mode: InstallMode,
    ) -> Result<(), UpdateError> {
        if self
            .shared
            .as_ref()
            .is_some_and(SharedPolicy::pinned_by_admin)
        {
            return Err(UpdateError::Blocked(BlockReason::PinnedByAdmin));
        }
        let state = self.effective(state.clone());
        allowed(&state, &self.config.current_version, v, mode)
    }

    /// Po przełączeniu: ostatnia wersja użytkownika = wersja, która działała (z niej
    /// nastąpiła aktualizacja); ręczna instalacja kończy świadomy powrót. Błąd zapisu nie
    /// cofa aktualizacji.
    fn record_user_floor(&self, mode: InstallMode) {
        let Some(file) = self.shared.as_ref().and_then(|p| p.user_floor.as_ref()) else {
            return;
        };
        let running = &self.config.current_version;
        let _ = file.update(|f| {
            f.record_run(running);
            if mode == InstallMode::Manual {
                f.rollback = None;
            }
        });
    }

    /// Produkcyjnie, dla programu uruchomionego przez launcher: GitHub
    /// `Kolachow/TeacherPlay`, WinHTTP, wydawca = podpis launchera (albo bieżącego
    /// programu, gdy launcher nieznany).
    pub fn for_launch_context(ctx: &LaunchContext) -> Result<Self, UpdateError> {
        let reference = match ctx.launcher_exe.clone().filter(|p| p.is_file()) {
            Some(p) => p,
            None => std::env::current_exe()?,
        };
        let verifier = AuthenticodeVerifier::from_reference(&reference)?;
        let config = UpdateConfig::github(ctx.version.clone());
        let client = crate::winhttp::WinHttpClient::new(&config.user_agent)?;
        Ok(Self::new(
            config,
            ctx.store(),
            Arc::new(client),
            Arc::new(verifier),
        ))
    }

    /// Wywołanie przed przełączeniem `current.json` (snapshot bazy itp.).
    pub fn with_before_activate(
        mut self,
        f: impl Fn(&Activation) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.before_activate = Some(Arc::new(f));
        self
    }

    pub fn config(&self) -> &UpdateConfig {
        &self.config
    }

    pub fn store(&self) -> &StateStore {
        &self.store
    }

    /// Sprawdzenie najnowszego wydania (limit [`crate::Limits::check_timeout`]).
    pub fn check(&self, obs: &dyn Observer) -> Result<CheckOutcome, UpdateError> {
        obs.phase(Phase::Checking);
        let url = github::latest_url(&self.config)?;
        let cancelled = || obs.is_cancelled();
        let limits = &self.config.limits;
        let req = Request {
            url: &url,
            headers: &[
                ("Accept", github::API_ACCEPT),
                ("X-GitHub-Api-Version", github::API_VERSION),
            ],
            max_bytes: limits.max_api_bytes,
            deadline: Instant::now() + limits.check_timeout,
            stall_timeout: limits.check_timeout,
            cancelled: &cancelled,
        };
        let release =
            match http::fetch_bytes(&*self.client, &req, self.config.allow_insecure_loopback) {
                Ok(body) => github::parse_latest(&body, &self.config)?,
                // Repozytorium bez wydań.
                Err(UpdateError::Http(HttpError::Status { code: 404, .. })) => None,
                Err(e) => return Err(e),
            };
        let state = self.read_state()?;
        let decision = match &release {
            None => Decision::UpToDate,
            Some(r) => self.decide_here(&state, &r.version),
        };
        Ok(CheckOutcome {
            release,
            active: state.active,
            decision,
        })
    }

    /// Sprawdzenie i – gdy reguły pozwalają – instalacja (PLAN.md §4.2).
    pub fn run_auto(&self, obs: &dyn Observer) -> Result<AutoOutcome, UpdateError> {
        let check = self.check(obs)?;
        match (check.release, check.decision) {
            (Some(release), Decision::Install) => Ok(AutoOutcome::Installed(self.install(
                &release,
                InstallMode::Auto,
                obs,
            )?)),
            (release, decision) => {
                // Przy okazji: pozostałości po przerwanych próbach.
                if let Ok(_lock) = self.lock_updates() {
                    self.sweep(true);
                }
                match (release, decision) {
                    (Some(release), Decision::Blocked(reason)) => {
                        Ok(AutoOutcome::Blocked { release, reason })
                    }
                    _ => Ok(AutoOutcome::UpToDate),
                }
            }
        }
    }

    /// Instalacja wydania (kroki w opisie modułu). Nowa wersja działa od następnego
    /// uruchomienia.
    pub fn install(
        &self,
        release: &ReleaseInfo,
        mode: InstallMode,
        obs: &dyn Observer,
    ) -> Result<Installed, UpdateError> {
        let v = &release.version;
        if release.archive.name != github::archive_name(v) {
            return Err(UpdateError::InvalidRelease(release.archive.name.clone()));
        }
        let _lock = self.lock_updates()?;
        self.sweep(false);
        let state = self.read_state()?;
        self.allowed_here(&state, v, mode)?;

        let target = self.store.version_dir(v);
        let downloaded = if self.store.is_installed(v) && state.retained_versions().contains(v) {
            // Wersja już na dysku (np. poprzednia po powrocie) – tylko ponowna weryfikacja.
            obs.phase(Phase::Verifying { version: v.clone() });
            self.verifier.verify(&target, v)?;
            false
        } else {
            if fs::symlink_metadata(&target).is_ok() {
                // Pozostałość (np. przerwane przełączenie) – nie ufamy jej.
                discard(&target)?;
            }
            let staged = self.download_and_stage(release, obs)?;
            obs.phase(Phase::Installing { version: v.clone() });
            let moved = rename_dir(&staged, &target);
            if let Some(staging) = staged.parent() {
                let _ = remove_tree(staging);
            }
            moved?;
            true
        };
        let previous = match self.activate(&state, v, mode, obs) {
            Ok(p) => p,
            Err(e) => {
                // Pobrana, ale nieaktywna wersja nie zostaje (odbudowa `current.json`
                // wybrałaby ją z pominięciem kroku 7). Usuwamy tylko, gdy stan na pewno
                // jej nie wskazuje (błąd zapisu mógł nastąpić po podmianie pliku).
                let referenced = self
                    .store
                    .read()
                    .map(|l| l.state.retained_versions().contains(v))
                    .unwrap_or(true);
                if downloaded && !referenced {
                    let _ = discard(&target);
                }
                return Err(e);
            }
        };
        self.record_user_floor(mode);
        self.sweep(true);
        Ok(Installed {
            version: v.clone(),
            previous,
            downloaded,
        })
    }

    /// Kroki 7–8: `before_activate`, potem atomowa zmiana `current.json` z ponownym
    /// sprawdzeniem reguł pod blokadą stanu. Zwraca dotychczasową aktywną wersję.
    fn activate(
        &self,
        state: &CurrentState,
        v: &AppVersion,
        mode: InstallMode,
        obs: &dyn Observer,
    ) -> Result<AppVersion, UpdateError> {
        if obs.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        obs.phase(Phase::Installing { version: v.clone() });
        if let Some(hook) = &self.before_activate {
            hook(&Activation {
                from: state.active.clone(),
                to: v.clone(),
            })
            .map_err(UpdateError::Hook)?;
        }
        self.store.update(|s| -> Result<AppVersion, UpdateError> {
            self.allowed_here(s, v, mode)?;
            let prev = s.active.clone();
            s.activate(v.clone());
            if mode == InstallMode::Manual {
                s.pinned = false;
            }
            Ok(prev)
        })?
    }

    /// Usuwa pozostałości (`*.tmp`, `*.trash-*`) i wersje spoza `retained_versions()`.
    /// Nie rusza niczego poza `versions\` ani nieznanych wpisów.
    pub fn cleanup(&self) -> Result<CleanupReport, UpdateError> {
        let _lock = self.lock_updates()?;
        Ok(self.sweep(true))
    }

    /// `current.json` z `pinned` według [`SharedPolicy`].
    fn read_state(&self) -> Result<CurrentState, UpdateError> {
        self.read_raw_state().map(|s| self.effective(s))
    }

    fn read_raw_state(&self) -> Result<CurrentState, UpdateError> {
        match self.store.read() {
            Ok(l) => Ok(l.state),
            // Launcher odbuduje plik przy starcie; tu tylko odczyt.
            Err(StoreError::Missing | StoreError::Corrupt(_)) => {
                CurrentState::rebuilt_from(&self.store.installed_versions())
                    .ok_or(UpdateError::NotManaged)
            }
            Err(e) => Err(e.into()),
        }
    }

    fn lock_updates(&self) -> Result<File, UpdateError> {
        if !self.store.dir().is_dir() {
            return Err(UpdateError::NotManaged);
        }
        let path = self.store.dir().join(UPDATE_LOCK_FILE);
        let file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
        {
            Ok(f) => f,
            // Plik założony przez innego użytkownika – blokada działa też na odczycie.
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => File::open(&path)?,
            Err(e) => return Err(e.into()),
        };
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(fs::TryLockError::WouldBlock) => Err(UpdateError::Busy),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    fn download_and_stage(
        &self,
        release: &ReleaseInfo,
        obs: &dyn Observer,
    ) -> Result<PathBuf, UpdateError> {
        let versions = self.store.versions_dir();
        fs::create_dir_all(&versions)?;
        let staging = versions.join(format!("{}{STAGING_SUFFIX}", release.version.dir_name()));
        remove_tree(&staging)?;
        fs::create_dir(&staging)?;
        let result = self.stage_into(&staging, release, obs);
        if result.is_err() {
            let _ = remove_tree(&staging);
        }
        result
    }

    fn stage_into(
        &self,
        staging: &Path,
        release: &ReleaseInfo,
        obs: &dyn Observer,
    ) -> Result<PathBuf, UpdateError> {
        let v = &release.version;
        let limits = &self.config.limits;
        let allow = self.config.allow_insecure_loopback;
        let deadline = Instant::now() + limits.download_timeout;
        let cancelled = || obs.is_cancelled();
        let total = release.archive.size;
        obs.phase(Phase::Downloading {
            version: v.clone(),
            received: 0,
            total,
        });

        // Manifest: skrót archiwum tej wersji.
        let manifest = http::fetch_bytes(
            &*self.client,
            &Request {
                url: &release.manifest.url,
                headers: &[("Accept", "application/octet-stream")],
                max_bytes: release.manifest.size.min(limits.max_manifest_bytes),
                deadline,
                stall_timeout: limits.stall_timeout,
                cancelled: &cancelled,
            },
            allow,
        )?;
        if manifest.len() as u64 != release.manifest.size {
            return Err(UpdateError::SizeMismatch {
                expected: release.manifest.size,
                actual: manifest.len() as u64,
            });
        }
        let sums = Sha256Sums::parse(&manifest)?;
        let expected = *sums.get(&release.archive.name).ok_or_else(|| {
            UpdateError::InvalidManifest(format!("brak wpisu {}", release.archive.name))
        })?;

        // Archiwum: zapis z liczeniem skrótu.
        let zip_path = staging.join(&release.archive.name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&zip_path)?;
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        http::fetch(
            &*self.client,
            &Request {
                url: &release.archive.url,
                headers: &[("Accept", "application/octet-stream")],
                max_bytes: total.min(limits.max_archive_bytes),
                deadline,
                stall_timeout: limits.stall_timeout,
                cancelled: &cancelled,
            },
            allow,
            &mut |chunk| {
                file.write_all(chunk)?;
                hasher.update(chunk);
                received += chunk.len() as u64;
                obs.phase(Phase::Downloading {
                    version: v.clone(),
                    received,
                    total,
                });
                Ok(())
            },
        )?;
        if received != total {
            return Err(UpdateError::SizeMismatch {
                expected: total,
                actual: received,
            });
        }
        file.sync_all()?;
        drop(file);
        let actual = hasher.finalize();
        if actual.as_slice() != expected.as_slice() {
            return Err(UpdateError::HashMismatch {
                expected: to_hex(&expected),
                actual: to_hex(actual.as_slice()),
            });
        }
        if obs.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }

        // Rozpakowanie i weryfikacja przed przeniesieniem do `versions\`.
        obs.phase(Phase::Verifying { version: v.clone() });
        let app = staging.join(STAGED_APP_DIR);
        fs::create_dir(&app)?;
        archive::extract_package(&zip_path, &app, limits)?;
        let _ = fs::remove_file(&zip_path);
        self.verifier.verify(&app, v)?;
        Ok(app)
    }

    /// Sprzątanie `versions\` (wołać pod `update.lock`). `include_versions` – także
    /// wersje spoza `retained_versions()` (tylko gdy `current.json` jest czytelny).
    fn sweep(&self, include_versions: bool) -> CleanupReport {
        let mut report = CleanupReport::default();
        let Ok(entries) = fs::read_dir(self.store.versions_dir()) else {
            return report;
        };
        let keep: Option<Vec<AppVersion>> = if include_versions {
            match self.store.read() {
                Ok(l) if !l.state.is_newer_format() => {
                    let mut k = l.state.retained_versions();
                    k.push(self.config.current_version.clone());
                    Some(k)
                }
                _ => None,
            }
        } else {
            None
        };
        for e in entries.flatten() {
            let Ok(name) = e.file_name().into_string() else {
                continue;
            };
            let path = e.path();
            let result = if is_staging_name(&name) || is_trash_name(&name) {
                remove_tree(&path)
            } else if let (Some(keep), Ok(v)) = (&keep, name.parse::<AppVersion>()) {
                if keep.contains(&v) {
                    continue;
                }
                discard(&path)
            } else {
                continue;
            };
            match result {
                Ok(()) => report.removed.push(name),
                Err(_) => report.kept.push(name),
            }
        }
        report
    }
}

fn is_staging_name(name: &str) -> bool {
    name.strip_suffix(STAGING_SUFFIX)
        .is_some_and(|v| v.parse::<AppVersion>().is_ok())
}

fn is_trash_name(name: &str) -> bool {
    name.split_once(TRASH_MARKER)
        .is_some_and(|(v, _)| v.parse::<AppVersion>().is_ok() || is_staging_name(v))
}

/// Przemianowanie na `*.trash-*` (wersja w użyciu nie da się przemianować – błąd, nic nie
/// jest usuwane), potem usunięcie.
fn discard(path: &Path) -> io::Result<()> {
    static N: AtomicU32 = AtomicU32::new(0);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let trash = path.with_file_name(format!(
        "{name}{TRASH_MARKER}{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::rename(path, &trash)?;
    remove_tree(&trash)
}

/// Usuwa plik albo katalog z zawartością. Dowiązanie/junction: tylko samo dowiązanie,
/// nigdy jego cel. Brak = sukces.
pub(crate) fn remove_tree(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if is_reparse_point(&meta) {
        return if is_directory_entry(&meta) {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        };
    }
    if meta.is_dir() {
        // `remove_dir_all` nie podąża za dowiązaniami wewnątrz.
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn is_directory_entry(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
        meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_dir()
    }
}

/// Przeniesienie katalogu bez zastępowania celu, z ponowieniami (antywirus sprawdza nowe
/// pliki i chwilowo blokuje katalog).
fn rename_dir(src: &Path, dst: &Path) -> io::Result<()> {
    let mut last = None;
    for attempt in 0..20u64 {
        match move_no_replace(src, dst) {
            Ok(()) => return Ok(()),
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(50 + attempt * 25));
            }
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("rename")))
}

#[cfg(windows)]
fn move_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (s, d) = (wide(src), wide(dst));
    // SAFETY: ścieżki zakończone zerem, żyją do końca wywołania.
    if unsafe { MoveFileExW(s.as_ptr(), d.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn move_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
    if dst.exists() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    fs::rename(src, dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    #[test]
    fn regula_decyzji() {
        let mut s = CurrentState::new(v("1.2.0"), Some(v("1.1.0")));
        let run = v("1.2.0");
        assert_eq!(decide(&s, &run, &v("1.3.0")), Decision::Install);
        assert_eq!(decide(&s, &run, &v("1.2.0")), Decision::UpToDate);
        assert_eq!(decide(&s, &run, &v("1.1.0")), Decision::UpToDate);
        assert_eq!(decide(&s, &run, &v("1.3.0-beta.1")), Decision::Install);
        // Działa nowsza wersja niż aktywna (np. inny użytkownik zmienił stan) – nie niżej.
        assert_eq!(decide(&s, &v("1.4.0"), &v("1.3.0")), Decision::UpToDate);
        s.failed_versions.push(v("1.3.0"));
        assert_eq!(
            decide(&s, &run, &v("1.3.0")),
            Decision::Blocked(BlockReason::FailedBefore)
        );
        s.pinned = true;
        assert_eq!(
            decide(&s, &run, &v("1.4.0")),
            Decision::Blocked(BlockReason::Pinned)
        );
        // Ręcznie: wolno mimo pinned i porzucenia, ale nie w dół.
        assert!(allowed(&s, &run, &v("1.3.0"), InstallMode::Manual).is_ok());
        assert!(matches!(
            allowed(&s, &run, &v("1.2.0"), InstallMode::Manual),
            Err(UpdateError::NotNewer { .. })
        ));
        assert!(matches!(
            allowed(&s, &run, &v("1.4.0"), InstallMode::Auto),
            Err(UpdateError::Blocked(BlockReason::Pinned))
        ));
    }

    #[test]
    fn nazwy_pozostalosci() {
        assert!(is_staging_name("1.3.0.tmp"));
        assert!(!is_staging_name("x.tmp"));
        assert!(!is_staging_name("1.3.0"));
        assert!(is_trash_name("1.1.0.trash-12-0"));
        assert!(is_trash_name("1.3.0.tmp.trash-1-2"));
        assert!(!is_trash_name("cokolwiek.trash-1"));
        // Launcher nie traktuje tych nazw jako wersji.
        assert!("1.3.0.tmp".parse::<AppVersion>().is_err());
        assert!("1.1.0.trash-12-0".parse::<AppVersion>().is_err());
    }

    #[test]
    fn usuwanie_junction_nie_rusza_celu() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("dane");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("teacherplay.db"), b"wazne").unwrap();
        let link = root.path().join("1.3.0.tmp");
        let st = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(st.status.success(), "{st:?}");
        remove_tree(&link).unwrap();
        assert!(!link.exists());
        assert_eq!(fs::read(target.join("teacherplay.db")).unwrap(), b"wazne");
        // Katalog z junction w środku: usuwany katalog, cel nietknięty.
        let dir = root.path().join("1.1.0");
        fs::create_dir(&dir).unwrap();
        let inner = dir.join("inner");
        let st = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&inner)
            .arg(&target)
            .output()
            .unwrap();
        assert!(st.status.success());
        discard(&dir).unwrap();
        assert!(!dir.exists());
        assert_eq!(fs::read(target.join("teacherplay.db")).unwrap(), b"wazne");
    }
}
