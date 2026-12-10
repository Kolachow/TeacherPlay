//! Start programu z crash-fallbackiem (PLAN.md §4.3, ostatni punkt).
//!
//! Przebieg [`run`]:
//! 1. Pod blokadą: odczyt `current.json` (brak/uszkodzony → odbudowa ze skanu
//!    `versions\`), przeterminowanie starych prób, [`CurrentState::decide`], ewentualny
//!    powrót do poprzedniej wersji, zapis próby `pending`. Blokada jest zwalniana przed
//!    uruchomieniem programu.
//! 2. Uruchomienie `versions\<wersja>\teacherplay-app.exe` z argumentami launchera
//!    (np. plik do otwarcia) i zmiennymi `TEACHERPLAY_*` ([`crate::client`]).
//! 3. Czekanie najwyżej [`STARTUP_TIMEOUT`] na potwierdzenie (program zapisuje
//!    `confirmed` w `current.json`) albo na zakończenie procesu:
//!    - potwierdzenie → koniec, launcher wychodzi (program działa dalej);
//!    - wyjście z kodem ≠ 0 (albo błąd uruchomienia) → awaria, licznik +1 i od razu
//!      kolejna próba: po [`MAX_FAILURES`] awariach z rzędu powrót do `previous`;
//!    - wyjście z kodem 0 bez potwierdzenia → to nie awaria (np. przekazanie pliku
//!      działającej instancji), koniec;
//!    - brak odpowiedzi w limicie → awaria (`timed-out`), ale launcher nie uruchamia
//!      drugiej kopii obok wiszącej – ewentualny powrót nastąpi przy następnym starcie.
//!      Spóźnione potwierdzenie zeruje licznik (wolny komputer nie powoduje powrotu).
//!
//! Brak pętli: po powrocie `previous = None`, a stara wersja trafia do
//! `failed_versions`, więc nie ma odbicia z powrotem; w jednym uruchomieniu launchera
//! każda wersja ma najwyżej [`MAX_FAILURES`] prób, a łącznie najwyżej
//! [`LaunchOptions::max_spawns`] procesów.
//!
//! Tryb tylko do odczytu (plik w nowszym formacie, blokada zajęta, brak prawa zapisu):
//! launcher wybiera wersję bez zapisu i uruchamia ją raz, bez nadzoru.
//!
//! Tryb „dla wszystkich” (W1, docs/review-faza7.md): odmowa strażnika
//! ([`crate::guard::is_denial`]) to nie awaria – próba dostaje status `rejected`, wersja
//! nie trafia do `failed_versions`, a do końca tego uruchomienia jest traktowana jak
//! nieobecna (powrót z powodem `missing` do poprzedniej albo najnowszej dopuszczalnej).
//! Wersje niższe niż [`InstallLayout::min_version`] są pomijane tak samo, a także niższe niż
//! próg tego użytkownika ([`crate::user_floor`], [`LaunchOptions::user_floor`]). Próg
//! użytkownika to poprzednia zatwierdzona wersja: potwierdzony start wersji wyższej niż
//! ostatnio uruchomiona podnosi go do tej ostatniej, więc powrót po awarii do bezpośrednio
//! poprzedniej wersji działa także długo po udanym starcie nowej (decyzja autora
//! 10.12.2026), a starsze wersje są pomijane.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::client;
use crate::guard;
use crate::layout::InstallLayout;
use crate::layout::Scope;
use crate::state::{AttemptStatus, CurrentState, Decision, FallbackRecord, MAX_FAILURES};
use crate::store::{now_ms, RecoveryCause, StateStore, StoreError};
use crate::user_floor::{UserFloor, UserFloorFile};
use crate::version::AppVersion;

/// Czas na sygnał „started” (PLAN.md §4.3).
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug)]
pub struct LaunchOptions {
    pub startup_timeout: Duration,
    /// Co ile sprawdzać potwierdzenie i stan procesu.
    pub poll_interval: Duration,
    pub max_failures: u32,
    /// Twardy limit procesów w jednym uruchomieniu launchera.
    pub max_spawns: u32,
    pub lock_timeout: Duration,
    /// Próg wersji tego użytkownika (tylko instalacja „dla wszystkich”). `None` – bez
    /// progu użytkownika (domyślnie, np. testy); `TeacherPlay.exe` ustawia
    /// [`UserFloorFile::for_current_user`].
    pub user_floor: Option<UserFloorFile>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        LaunchOptions {
            startup_timeout: STARTUP_TIMEOUT,
            poll_interval: Duration::from_millis(100),
            max_failures: MAX_FAILURES,
            max_spawns: 2 * MAX_FAILURES,
            lock_timeout: Duration::from_secs(5),
            user_floor: None,
        }
    }
}

/// Wynik zakończenia procesu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    pub success: bool,
    pub code: Option<i32>,
}

/// Uruchomiony proces programu.
pub trait ChildProcess {
    /// `Some`, gdy proces już się zakończył (nie blokuje).
    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>>;
}

/// Sposób uruchamiania programu (w testach – atrapa).
pub trait Spawner {
    type Child: ChildProcess;
    fn spawn(
        &mut self,
        exe: &Path,
        args: &[OsString],
        env: &[(OsString, OsString)],
    ) -> io::Result<Self::Child>;
}

/// Prawdziwe procesy (`std::process::Command`). Program dziedziczy katalog roboczy
/// launchera (względne ścieżki w argumentach działają jak przy bezpośrednim starcie).
#[derive(Clone, Copy, Debug, Default)]
pub struct StdSpawner;

impl ChildProcess for std::process::Child {
    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>> {
        Ok(std::process::Child::try_wait(self)?.map(|s| ExitInfo {
            success: s.success(),
            code: s.code(),
        }))
    }
}

impl Spawner for StdSpawner {
    type Child = std::process::Child;
    fn spawn(
        &mut self,
        exe: &Path,
        args: &[OsString],
        env: &[(OsString, OsString)],
    ) -> io::Result<Self::Child> {
        let mut cmd = Command::new(exe);
        crate::shell::without_console(&mut cmd).args(args);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.spawn()
    }
}

/// Jak skończyło się uruchomienie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunOutcome {
    /// Program potwierdził start.
    Confirmed(AppVersion),
    /// Program działa, ale nie potwierdził startu w limicie (zapisane jako awaria).
    NotConfirmed(AppVersion),
    /// Program zakończył się kodem 0 bez potwierdzenia.
    ExitedCleanly(AppVersion),
    /// Tryb tylko do odczytu: uruchomiony bez nadzoru.
    Unmonitored(AppVersion),
}

#[derive(Clone, Debug, Default)]
pub struct RunReport {
    pub outcome: Option<RunOutcome>,
    /// Kolejno uruchamiane wersje.
    pub launched: Vec<AppVersion>,
    pub fallbacks: Vec<FallbackRecord>,
    pub recovered: Option<RecoveryCause>,
    pub read_only: bool,
    /// Wersje, których strażnik nie pozwolił uruchomić (tryb „dla wszystkich”).
    pub rejected: Vec<AppVersion>,
}

#[derive(Debug)]
pub enum LaunchError {
    /// Nie ma żadnej zainstalowanej wersji.
    NoVersionInstalled,
    /// Wszystkie dozwolone próby się nie udały. `detail`: kod wyjścia `0x…` albo opis
    /// błędu systemu (Windows podaje go w języku systemu).
    StartFailed {
        version: AppVersion,
        detail: String,
        report: Box<RunReport>,
    },
    /// Nie da się odczytać stanu ani go odbudować.
    Store(StoreError),
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LaunchError::NoVersionInstalled => write!(f, "brak zainstalowanej wersji"),
            LaunchError::StartFailed {
                version, detail, ..
            } => write!(f, "wersja {version} nie uruchomiła się: {detail}"),
            LaunchError::Store(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LaunchError {}

struct Prepared {
    version: AppVersion,
    /// `None` = tryb tylko do odczytu.
    attempt_id: Option<String>,
}

enum Watch {
    Confirmed,
    Running,
    Exited(ExitInfo),
}

/// Uruchamia aktywną wersję programu (patrz opis modułu).
pub fn run<S: Spawner>(
    layout: &InstallLayout,
    args: &[OsString],
    spawner: &mut S,
    opts: &LaunchOptions,
) -> Result<RunReport, LaunchError> {
    let store = layout.store().with_lock_timeout(opts.lock_timeout);
    let mut report = RunReport::default();
    let mut crashes: HashMap<AppVersion, u32> = HashMap::new();
    let mut last_detail = String::new();
    let mut last_version = None;
    // Próg użytkownika tylko „dla wszystkich” – w per-user katalog należy do użytkownika.
    let user_file = opts
        .user_floor
        .as_ref()
        .filter(|_| layout.scope == Scope::AllUsers);
    let mut eligible = Eligible {
        floor: layout.min_version(),
        user: user_file.map(UserFloorFile::load),
        rejected: HashSet::new(),
    };

    for _ in 0..opts.max_spawns.max(1) {
        let prep = match prepare(&store, opts, &crashes, &eligible, &mut report) {
            Ok(Some(p)) => p,
            Ok(None) => break, // każda możliwa wersja wyczerpała próby
            // Po odmowach strażnika nie ma już czego uruchomić – błąd z ostatnią odmową.
            Err(LaunchError::NoVersionInstalled) if last_version.is_some() => break,
            Err(e) => return Err(e),
        };
        let version = prep.version.clone();
        last_version = Some(version.clone());
        report.launched.push(version.clone());
        let env = launch_env(layout, &store, &prep);
        let exe = store.app_exe(&version);

        let mut child = match spawner.spawn(&exe, args, &env) {
            Ok(c) => c,
            Err(e) if guard::is_denial(&e) => {
                // Odmowa strażnika: nie awaria (W1) – inna wersja, także bez zapisu.
                last_detail = e.to_string();
                eligible.rejected.insert(version.clone());
                report.rejected.push(version.clone());
                finish(&store, &prep, AttemptStatus::Rejected);
                continue;
            }
            Err(e) => {
                last_detail = e.to_string();
                *crashes.entry(version.clone()).or_default() += 1;
                finish(&store, &prep, AttemptStatus::Crashed);
                if prep.attempt_id.is_none() {
                    break;
                }
                continue;
            }
        };
        let Some(id) = prep.attempt_id.as_deref() else {
            report.read_only = true;
            report.outcome = Some(RunOutcome::Unmonitored(version));
            return Ok(report);
        };
        match watch(&store, &mut child, id, opts) {
            Watch::Confirmed => {
                if let Some(file) = user_file {
                    // Błąd zapisu – próg zostaje niższy (tylko mniejsza ochrona).
                    let _ = file.record_run(&version);
                }
                report.outcome = Some(RunOutcome::Confirmed(version));
                return Ok(report);
            }
            Watch::Running => {
                finish(&store, &prep, AttemptStatus::TimedOut);
                report.outcome = Some(RunOutcome::NotConfirmed(version));
                return Ok(report);
            }
            Watch::Exited(info) if info.success => {
                finish(&store, &prep, AttemptStatus::Exited);
                report.outcome = Some(RunOutcome::ExitedCleanly(version));
                return Ok(report);
            }
            Watch::Exited(info) => {
                // Bez słów – szczegół trafia do komunikatu w dowolnym języku.
                last_detail = match info.code {
                    Some(c) => format!("0x{:08X}", c as u32),
                    None => "?".into(),
                };
                *crashes.entry(version.clone()).or_default() += 1;
                finish(&store, &prep, AttemptStatus::Crashed);
            }
        }
    }
    match last_version {
        Some(version) => Err(LaunchError::StartFailed {
            version,
            detail: last_detail,
            report: Box::new(report),
        }),
        None => Err(LaunchError::NoVersionInstalled),
    }
}

/// Które zainstalowane wersje wolno uruchomić w tym uruchomieniu launchera.
struct Eligible {
    /// [`InstallLayout::min_version`].
    floor: Option<AppVersion>,
    /// Próg tego użytkownika (poprzednia zatwierdzona wersja).
    user: Option<UserFloor>,
    /// Odrzucone przez strażnika.
    rejected: HashSet<AppVersion>,
}

impl Eligible {
    fn allows(&self, v: &AppVersion) -> bool {
        !self.rejected.contains(v)
            && self.floor.as_ref().is_none_or(|f| v >= f)
            && self.user.as_ref().is_none_or(|u| u.allows(v))
    }
}

/// Wybór wersji i zapis próby pod blokadą; przy problemach z zapisem – tryb tylko do
/// odczytu. `None` = wybrana wersja wyczerpała próby w tym uruchomieniu.
fn prepare(
    store: &StateStore,
    opts: &LaunchOptions,
    crashes: &HashMap<AppVersion, u32>,
    eligible: &Eligible,
    report: &mut RunReport,
) -> Result<Option<Prepared>, LaunchError> {
    // Wersje niedopuszczone są dla reguły wyboru „nieobecne” (powrót z powodem
    // `missing`, bez dopisywania do `failed_versions`).
    let installed: Vec<AppVersion> = store
        .installed_versions()
        .into_iter()
        .filter(|v| eligible.allows(v))
        .collect();
    let exhausted = |v: &AppVersion| crashes.get(v).copied().unwrap_or(0) >= opts.max_failures;
    let timeout_ms = opts.startup_timeout.as_millis() as u64;

    let locked = store.lock().and_then(|lock| {
        let rec = store.load_or_recover(&lock)?;
        Ok((lock, rec))
    });
    match locked {
        Ok((lock, rec)) if !rec.state.is_newer_format() => {
            if rec.cause.is_some() {
                report.recovered = rec.cause;
            }
            let mut state = rec.state;
            let now = now_ms();
            state.expire_stale(now, timeout_ms);
            let version = match state.decide(&installed, opts.max_failures) {
                Decision::Launch(v) => v,
                Decision::Fallback { to, reason } => {
                    state.apply_fallback(to.clone(), reason, now);
                    report.fallbacks.extend(state.fallback.clone());
                    to
                }
                Decision::NothingInstalled => return Err(LaunchError::NoVersionInstalled),
            };
            if exhausted(&version) {
                let _ = store.write(&lock, &state);
                return Ok(None);
            }
            let id = new_launch_id();
            state.begin_attempt(id.clone(), version.clone(), now);
            match store.write(&lock, &state) {
                Ok(()) => Ok(Some(Prepared {
                    version,
                    attempt_id: Some(id),
                })),
                Err(_) => {
                    report.read_only = true;
                    Ok(Some(Prepared {
                        version,
                        attempt_id: None,
                    }))
                }
            }
        }
        Ok((_lock, rec)) => read_only(rec.state, &installed, opts, &exhausted, report),
        Err(StoreError::NoVersionInstalled) => Err(LaunchError::NoVersionInstalled),
        Err(_) => {
            // Blokada zajęta, brak prawa zapisu albo błąd odczytu: decyzja bez zapisu.
            let state = match store.read() {
                Ok(l) => l.state,
                Err(_) => match CurrentState::rebuilt_from(&installed) {
                    Some(s) => s,
                    None => return Err(LaunchError::NoVersionInstalled),
                },
            };
            read_only(state, &installed, opts, &exhausted, report)
        }
    }
}

fn read_only(
    state: CurrentState,
    installed: &[AppVersion],
    opts: &LaunchOptions,
    exhausted: &dyn Fn(&AppVersion) -> bool,
    report: &mut RunReport,
) -> Result<Option<Prepared>, LaunchError> {
    report.read_only = true;
    let version = match state.decide(installed, opts.max_failures) {
        Decision::Launch(v) | Decision::Fallback { to: v, .. } => v,
        Decision::NothingInstalled => return Err(LaunchError::NoVersionInstalled),
    };
    if exhausted(&version) {
        return Ok(None);
    }
    Ok(Some(Prepared {
        version,
        attempt_id: None,
    }))
}

fn watch<C: ChildProcess>(
    store: &StateStore,
    child: &mut C,
    id: &str,
    opts: &LaunchOptions,
) -> Watch {
    let confirmed = || {
        store
            .read()
            .map(|l| l.state.attempt_status(id) == Some(AttemptStatus::Confirmed))
            .unwrap_or(false)
    };
    let deadline = Instant::now() + opts.startup_timeout;
    loop {
        match child.try_wait() {
            Ok(Some(info)) => {
                // Potwierdził i szybko się zamknął (np. użytkownik zamknął okno) – to start.
                return if confirmed() {
                    Watch::Confirmed
                } else {
                    Watch::Exited(info)
                };
            }
            Ok(None) => {}
            // Nie da się sprawdzić procesu – zostaje tylko potwierdzenie.
            Err(_) => {}
        }
        if confirmed() {
            return Watch::Confirmed;
        }
        if Instant::now() >= deadline {
            return Watch::Running;
        }
        std::thread::sleep(opts.poll_interval);
    }
}

/// Zapis wyniku próby (tylko gdy wciąż `pending`). Błąd zapisu jest pomijany – próba
/// i tak zostanie przeterminowana przy następnym starcie.
fn finish(store: &StateStore, prep: &Prepared, status: AttemptStatus) {
    if let Some(id) = &prep.attempt_id {
        let now = now_ms();
        let _ = store.update(|s| s.finish_attempt(id, status, now));
    }
}

fn launch_env(
    layout: &InstallLayout,
    store: &StateStore,
    prep: &Prepared,
) -> Vec<(OsString, OsString)> {
    let mut env = vec![
        (
            client::ENV_STATE_DIR.into(),
            store.dir().as_os_str().to_owned(),
        ),
        (client::ENV_VERSION.into(), prep.version.to_string().into()),
        (
            client::ENV_LAUNCHER.into(),
            layout.launcher_exe().into_os_string(),
        ),
    ];
    if let Some(id) = &prep.attempt_id {
        env.push((client::ENV_LAUNCH_ID.into(), id.into()));
    }
    env
}

fn new_launch_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!(
        "{:x}-{:x}-{:x}-{}",
        std::process::id(),
        now_ms(),
        nanos,
        N.fetch_add(1, Ordering::Relaxed)
    )
}
