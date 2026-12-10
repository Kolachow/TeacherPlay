//! Aktualizacje w oknie programu (PLAN.md §4.2–4.3): baner, powrót do poprzedniej wersji
//! ze snapshotem bazy, tryb „pinned”.
//!
//! - [`banner`]: co pokazać (czysta logika, testy bez okna),
//! - [`view`]: rysowanie banera, wiersza w nagłówku „Lekcji” i okna potwierdzenia,
//! - [`UpdateUi`]: stan dla okna głównego – wątek `tp-update`, `current.json`
//!   (powrót, `pinned`, potwierdzenie automatycznego powrotu), ponowne uruchomienie.
//!
//! Dane przy powrocie do poprzedniej wersji: patrz `tp_store::snapshot`. Kopia bazy
//! powstaje przed przełączeniem wersji (hook `before_activate` – [`snapshot_hook`]) i przed
//! migracją przy pierwszym starcie nowej wersji; starsza wersja przywraca ją przy starcie
//! tylko wtedy, gdy nie umie otworzyć bazy (`SchemaTooNew`), a bieżącą bazę odkłada do
//! `snapshots\rolled-back-<czas>\`. Tak samo po ręcznym „Wróć…” i po automatycznym
//! powrocie launchera.

pub mod banner;
pub mod check;
pub mod view;

use std::collections::HashSet;
use std::process::Command;
use std::sync::Arc;

use tp_launcher::client::LaunchContext;
use tp_launcher::policy::MachinePolicy;
use tp_launcher::user_floor::UserFloorFile;
use tp_launcher::AppVersion;
use tp_store::snapshot::{snapshot_database, SnapshotReason};
use tp_store::{AppOpenOptions, DataDir, RestoreReport, Store};
use tp_update::{Activation, Phase, SharedPolicy, UpdateError, UpdateHandle, Updater};

pub use banner::{Banner, BannerId, InstallInfo};
pub use check::CheckStatus;
pub use view::BannerEvent;

/// Ustawienie w bazie: wersja, dla której zamknięto baner „Zaktualizowano” (każdy
/// użytkownik komputera ma własną bazę, więc widzi baner sam).
pub const SEEN_VERSION_KEY: &str = "update.seen_version";

/// Wywołanie zwrotne odświeżające okno (z wątku aktualizacji).
pub type Repaint = Arc<dyn Fn() + Send + Sync>;

/// Tworzy aktualizator dla programu uruchomionego przez launcher (wołane w wątku tła).
/// Produkcyjnie [`Updater::for_launch_context`]; testy podają serwer na 127.0.0.1.
pub type UpdaterFactory = Arc<dyn Fn(&LaunchContext) -> Result<Updater, UpdateError> + Send + Sync>;

/// Hook `before_activate`: kopia bazy do `snapshots\<stara wersja>\` przed przełączeniem
/// `current.json`. Błąd zapisu = aktualizacja wstrzymana (`ErrorKind::Hook`). Brak
/// katalogu danych albo bazy – nie ma czego chronić.
pub fn snapshot_hook(
    dirs: Option<DataDir>,
) -> impl Fn(&Activation) -> Result<(), String> + Send + Sync + 'static {
    move |a: &Activation| match &dirs {
        Some(d) => snapshot_database(d, &a.from.to_string(), SnapshotReason::BeforeUpdate)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// Błąd zmiany `current.json` z okna programu.
#[derive(Debug, PartialEq, Eq)]
pub enum StateChangeError {
    /// Program uruchomiony bez launchera.
    NotManaged,
    /// Instalacja „dla wszystkich”: ustawienie zmienia tylko administrator.
    NotAllowed,
    /// Stan zmienił się w międzyczasie (np. zainstalowano kolejną wersję).
    Changed,
    /// Blokada, zapis albo nowszy format `current.json` (tekst do komunikatu).
    Store(String),
}

/// Ustawienia aktualizacji pokazywane w oknie „Ustawienia”.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateSettings {
    /// Program uruchomiony przez launcher (aktualizacje działają).
    pub managed: bool,
    pub version: String,
    /// Aktualizacje automatyczne (`pinned = false`; „dla wszystkich” – zasada komputera).
    pub auto: bool,
    /// Przełącznik nieaktywny: instalacja „dla wszystkich”, a program nie działa
    /// z uprawnieniami administratora (podpowiedź `set-auto-update-admin`).
    pub auto_locked: bool,
    /// Wersja, do której można wrócić.
    pub roll_back_to: Option<String>,
    /// Zainstalowano nową wersję – „Uruchom ponownie teraz”.
    pub restart_ready: bool,
    /// Wynik albo postęp „Sprawdź aktualizacje teraz” (`None` – jeszcze nie sprawdzano).
    pub check: Option<CheckStatus>,
}

/// Instalacja „dla wszystkich” (decyzja autora 10.12.2026): `pinned` z `current.json`
/// (zapisywalnego dla wszystkich) jest pomijane. Aktualizacje automatyczne włącza
/// i wyłącza tylko administrator dla całego komputera (`tp_launcher::policy`), a „Wróć…”
/// zapisuje powrót w progu wersji tego użytkownika (`tp_launcher::user_floor`), który
/// tp-update traktuje jak `pinned` tego użytkownika. Wrócić można tylko do wersji
/// dozwolonej przez ten próg (jedna poprzednia zatwierdzona wersja).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedInstall {
    /// Zasady obok launchera; `None` – launcher nieznany (nic nie da się zmienić).
    pub policy: Option<MachinePolicy>,
    /// Próg wersji tego użytkownika (`%LOCALAPPDATA%`).
    pub user_floor: Option<UserFloorFile>,
}

impl SharedInstall {
    /// Dla programu uruchomionego przez launcher w instalacji „dla wszystkich”.
    pub fn detect(ctx: &LaunchContext) -> Option<Self> {
        ctx.is_shared_install().then(|| SharedInstall {
            policy: ctx
                .launcher_exe
                .as_deref()
                .and_then(std::path::Path::parent)
                .map(MachinePolicy::new),
            user_floor: UserFloorFile::for_current_user(),
        })
    }
}

/// Stan aktualizacji okna głównego.
pub struct UpdateUi {
    ctx: Option<LaunchContext>,
    shared: Option<SharedInstall>,
    /// „Dla wszystkich”: zasada komputera `pinned`.
    machine_pinned: bool,
    /// „Dla wszystkich”: ten proces może zmienić zasadę komputera.
    admin: bool,
    info: InstallInfo,
    restored_folder: Option<String>,
    last_seen: Option<String>,
    dirs: Option<DataDir>,
    repaint: Option<Repaint>,
    handle: Option<UpdateHandle>,
    /// Bieżący wątek to „Zainstaluj” na prośbę użytkownika.
    manual: bool,
    /// Wynik bieżącego wątku pokazać przy „Sprawdź aktualizacje teraz”.
    on_demand: bool,
    factory: UpdaterFactory,
    dismissed: HashSet<BannerId>,
    notice: Option<&'static str>,
    /// Czeka na potwierdzenie powrotu do tej wersji.
    confirm: Option<AppVersion>,
    /// Polecenie uruchomienia launchera po zamknięciu okna.
    restart: Option<Command>,
}

impl UpdateUi {
    /// Program uruchomiony przez launcher (zmienne środowiskowe albo `versions\<w>\`).
    pub fn detect() -> Self {
        let ctx = LaunchContext::detect();
        let shared = ctx.as_ref().and_then(SharedInstall::detect);
        Self::with_shared(ctx, shared)
    }

    /// Instalacja „tylko dla mnie” (albo program bez launchera).
    pub fn new(ctx: Option<LaunchContext>) -> Self {
        Self::with_shared(ctx, None)
    }

    /// `shared` – instalacja „dla wszystkich” ([`SharedInstall`]).
    pub fn with_shared(ctx: Option<LaunchContext>, shared: Option<SharedInstall>) -> Self {
        let policy = shared.as_ref().and_then(|s| s.policy.as_ref());
        let machine_pinned = policy.is_some_and(MachinePolicy::pinned);
        let admin = policy.is_some_and(MachinePolicy::can_change);
        let mut ui = UpdateUi {
            ctx,
            shared,
            machine_pinned,
            admin,
            info: InstallInfo::unmanaged(),
            restored_folder: None,
            last_seen: None,
            dirs: None,
            repaint: None,
            handle: None,
            manual: false,
            on_demand: false,
            factory: Arc::new(Updater::for_launch_context),
            dismissed: HashSet::new(),
            notice: None,
            confirm: None,
            restart: None,
        };
        ui.refresh_info();
        ui
    }

    /// Inne źródło aktualizatora (testy: serwer wydań na 127.0.0.1).
    pub fn with_updater_factory(mut self, factory: UpdaterFactory) -> Self {
        self.factory = factory;
        self
    }

    /// Przygotowanie aktualizatora w wątku tła: źródło, kopia bazy, zasady instalacji.
    fn prepare(
        &self,
        ctx: LaunchContext,
    ) -> impl FnOnce() -> Result<Updater, UpdateError> + Send + 'static {
        let factory = Arc::clone(&self.factory);
        let configure = self.configure();
        move || factory(&ctx).map(configure)
    }

    /// Stan z `current.json`; „dla wszystkich” `pinned` = zasada komputera albo świadomy
    /// powrót tego użytkownika.
    fn refresh_info(&mut self) {
        let Some(ctx) = &self.ctx else {
            self.info = InstallInfo::unmanaged();
            return;
        };
        let mut info = read_info(ctx);
        if let Some(sh) = &self.shared {
            let floor = sh.user_floor.as_ref().map(UserFloorFile::load);
            info.pinned =
                self.machine_pinned || floor.as_ref().is_some_and(|f| f.rollback_active());
            // „Wróć…” tylko do wersji, którą ten użytkownik może uruchomić (jedna poprzednia
            // zatwierdzona wersja, `tp_launcher::user_floor`) – `previous` z `current.json`
            // mógł wpisać inny użytkownik.
            if let (Some(f), Some(p)) = (&floor, &info.previous) {
                if !f.allows(p) {
                    info.previous_installed = false;
                }
            }
        }
        self.info = info;
    }

    /// Ustawienia aktualizatora dla instalacji „dla wszystkich”.
    fn shared_policy(&self) -> Option<SharedPolicy> {
        self.shared.as_ref().map(|sh| SharedPolicy {
            machine_pinned: self.machine_pinned,
            admin: self.admin,
            user_floor: sh.user_floor.clone(),
        })
    }

    /// Przygotowanie aktualizatora: kopia bazy przed przełączeniem i zasady instalacji.
    fn configure(&self) -> impl FnOnce(Updater) -> Updater + Send + 'static {
        let hook = snapshot_hook(self.dirs.clone());
        let policy = self.shared_policy();
        move |u| {
            let u = u.with_before_activate(hook);
            match policy {
                Some(p) => u.with_shared_policy(p),
                None => u,
            }
        }
    }

    /// Kontekst launchera (`None` – program bez launchera).
    pub fn launch_context(&self) -> Option<&LaunchContext> {
        self.ctx.as_ref()
    }

    pub fn info(&self) -> &InstallInfo {
        &self.info
    }

    /// Wersja uruchomionego programu (bez launchera – wersja z `Cargo.toml`).
    pub fn app_version(&self) -> String {
        self.info
            .running
            .as_ref()
            .map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), ToString::to_string)
    }

    /// Jak otworzyć bazę przy starcie ([`Store::open_for_app`]).
    pub fn open_options(&self) -> AppOpenOptions {
        AppOpenOptions {
            app_version: self.app_version(),
            pre_migration_label: self.info.pre_migration_label(),
        }
    }

    /// Przy starcie przywrócono kopię bazy – informacja w banerze.
    pub fn set_restored(&mut self, report: Option<&RestoreReport>) {
        self.restored_folder = report.map(|r| {
            r.preserved
                .as_ref()
                .and_then(|p| p.file_name())
                .map_or_else(
                    || r.restored.label.clone(),
                    |n| n.to_string_lossy().into_owned(),
                )
        });
    }

    /// Odczyt „baner po aktualizacji już zamknięty” z bazy.
    pub fn load_seen(&mut self, store: Option<&Store>) {
        self.last_seen = store.and_then(|s| s.setting(SEEN_VERSION_KEY).ok().flatten());
    }

    /// Automatyczna aktualizacja w tle (PLAN.md §4.2 p. 1); bez launchera nic nie robi.
    pub fn start(&mut self, dirs: Option<DataDir>, repaint: Repaint) {
        self.dirs = dirs;
        self.repaint = Some(repaint);
        self.start_auto();
    }

    fn notify(&self) -> Option<tp_update::Notify> {
        self.repaint.clone().map(|r| {
            let f: tp_update::Notify = Box::new(move || r());
            f
        })
    }

    fn start_auto(&mut self) {
        let Some(ctx) = self.ctx.clone() else {
            return;
        };
        self.manual = false;
        self.on_demand = false;
        self.handle = UpdateHandle::spawn_auto_with(self.prepare(ctx), self.notify()).ok();
    }

    /// „Sprawdź aktualizacje teraz”: natychmiastowe sprawdzenie (dalej jak automatyczne –
    /// pobranie w tle i „Uruchom ponownie”; przy `pinned` tylko informacja). Gdy
    /// sprawdzanie albo pobieranie już trwa (także automatyczne), nie startuje drugiego,
    /// tylko pokazuje jego wynik. Po zainstalowaniu nowej wersji nie sprawdza ponownie
    /// (wynik: „uruchom ponownie”). `true` – rozpoczęto nowe sprawdzenie.
    pub fn check_now(&mut self) -> bool {
        let Some(ctx) = self.ctx.clone() else {
            return false;
        };
        self.on_demand = true;
        if self.busy() || matches!(self.phase(), Some(Phase::Installed { .. })) {
            return false;
        }
        self.manual = false;
        for id in [BannerId::Available, BannerId::Error, BannerId::Installed] {
            self.dismissed.remove(&id);
        }
        self.handle = UpdateHandle::spawn_auto_with(self.prepare(ctx), self.notify()).ok();
        if self.handle.is_none() {
            self.on_demand = false;
        }
        self.handle.is_some()
    }

    /// Stan „Sprawdź aktualizacje teraz” (po kliknięciu przycisku).
    pub fn check_status(&self) -> Option<CheckStatus> {
        if !self.on_demand {
            return None;
        }
        CheckStatus::from_phase(&self.phase()?, &self.app_version())
    }

    /// Etap wątku aktualizacji.
    pub fn phase(&self) -> Option<Phase> {
        self.handle.as_ref().map(UpdateHandle::phase)
    }

    fn busy(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }

    /// Wiersze banera w tej klatce.
    pub fn banners(&self) -> Vec<Banner> {
        let phase = self.phase();
        banner::banners(&banner::BannerInput {
            info: &self.info,
            restored_folder: self.restored_folder.as_deref(),
            last_seen: self.last_seen.as_deref(),
            phase: phase.as_ref(),
            manual: self.manual,
            dismissed: &self.dismissed,
            notice: self.notice,
        })
    }

    /// „×” na banerze. „Zaktualizowano” – zapamiętane w bazie (nie wraca po restarcie);
    /// automatyczny powrót – potwierdzony w `current.json` (`acknowledge_fallback`);
    /// pozostałe – ukryte do końca działania programu („Dostępna jest nowa wersja” wraca
    /// przy następnym starcie, PLAN.md §4.3).
    pub fn dismiss(&mut self, id: BannerId, store: Option<&Store>) {
        self.dismissed.insert(id);
        match id {
            BannerId::Updated => {
                let version = self.app_version();
                if let Some(store) = store {
                    let _ = store.set_setting(SEEN_VERSION_KEY, &version);
                }
                self.last_seen = Some(version);
            }
            BannerId::Fallback => {
                self.info.fallback = None;
                if let Some(ctx) = &self.ctx {
                    // W tle: blokada `current.json` może chwilę czekać.
                    let store = ctx.store();
                    let _ = std::thread::Builder::new()
                        .name("tp-ack".into())
                        .spawn(move || store.update(|s| s.acknowledge_fallback()));
                }
            }
            BannerId::Notice => self.notice = None,
            _ => {}
        }
    }

    /// „Zainstaluj” (wersja z banera „Dostępna jest nowa wersja”): świadoma instalacja,
    /// zdejmuje `pinned`.
    pub fn install(&mut self) {
        let (Some(ctx), Some(Phase::Available { release, .. })) = (self.ctx.clone(), self.phase())
        else {
            return;
        };
        if self.busy() {
            return;
        }
        self.dismissed.remove(&BannerId::Error);
        self.dismissed.remove(&BannerId::Installed);
        self.manual = true;
        self.on_demand = false;
        self.handle =
            UpdateHandle::spawn_install_with(self.prepare(ctx), release, self.notify()).ok();
    }

    /// „Wróć do poprzedniej wersji” – najpierw okno potwierdzenia. `false`, gdy powrót
    /// nie jest możliwy.
    pub fn request_roll_back(&mut self) -> bool {
        self.confirm = self.roll_back_target().cloned();
        self.confirm.is_some()
    }

    fn roll_back_target(&self) -> Option<&AppVersion> {
        // Po zainstalowaniu kolejnej wersji `current.json` wskazuje już ją – powrót
        // z banera dotyczyłby innej pary wersji.
        if matches!(self.phase(), Some(Phase::Installed { .. })) {
            return None;
        }
        self.info.roll_back_target()
    }

    /// Wersja czekająca na potwierdzenie powrotu.
    pub fn pending_confirm(&self) -> Option<&AppVersion> {
        self.confirm.as_ref()
    }

    pub fn cancel_roll_back(&mut self) {
        self.confirm = None;
    }

    /// Potwierdzony powrót: `active = previous`, `pinned = true` (dane przywraca starsza
    /// wersja przy starcie). Potem okno główne zamyka program i uruchamia launcher.
    pub fn roll_back(&mut self) -> Result<AppVersion, StateChangeError> {
        let target = self.confirm.take().ok_or(StateChangeError::Changed)?;
        let ctx = self.ctx.clone().ok_or(StateChangeError::NotManaged)?;
        let running = ctx.version.clone();
        if let Some(h) = &self.handle {
            h.cancel();
        }
        // „Dla wszystkich”: najpierw powrót w progu tego użytkownika (jego `pinned`). Cel
        // poniżej progu (starszy niż poprzednia zatwierdzona wersja) – odmowa, nic się nie
        // zmienia.
        if let Some(file) = self.shared.as_ref().and_then(|s| s.user_floor.as_ref()) {
            let mut allowed = false;
            file.update(|f| allowed = f.allow_rollback(&target))
                .map_err(|e| StateChangeError::Store(e.to_string()))?;
            if !allowed {
                self.refresh_info();
                return Err(StateChangeError::Changed);
            }
        }
        let result = ctx.store().update(|s| {
            if s.active != running || s.previous.as_ref() != Some(&target) {
                return Err(StateChangeError::Changed);
            }
            s.roll_back_to_previous()
                .map_err(|_| StateChangeError::Changed)
        });
        self.refresh_info();
        match result {
            Ok(Ok(())) => Ok(target),
            Ok(Err(e)) => Err(e),
            Err(e) => Err(StateChangeError::Store(e.to_string())),
        }
    }

    /// Ustawienia → „Instaluj aktualizacje automatycznie” (`pinned = !on`). Włączenie
    /// od razu sprawdza nowszą wersję.
    pub fn set_auto_update(&mut self, on: bool) -> Result<(), StateChangeError> {
        let ctx = self.ctx.clone().ok_or(StateChangeError::NotManaged)?;
        if let Some(sh) = &self.shared {
            // „Dla wszystkich”: zasada komputera, tylko administrator.
            let policy = sh
                .policy
                .clone()
                .filter(|_| self.admin)
                .ok_or(StateChangeError::NotAllowed)?;
            policy
                .set_pinned(!on)
                .map_err(|e| StateChangeError::Store(e.to_string()))?;
            self.machine_pinned = policy.pinned();
        } else {
            ctx.store()
                .update(|s| s.pinned = !on)
                .map_err(|e| StateChangeError::Store(e.to_string()))?;
        }
        self.refresh_info();
        if on && !self.busy() {
            self.dismissed.remove(&BannerId::Available);
            self.start_auto();
        }
        Ok(())
    }

    /// Przygotowuje ponowne uruchomienie przez launcher. `false` – launcher nieznany
    /// (wtedy baner prosi o ręczne uruchomienie).
    pub fn prepare_restart(&mut self) -> bool {
        self.restart = self.ctx.as_ref().and_then(|c| c.restart_command(&[]));
        if self.restart.is_none() {
            self.notice = Some("upd-restart-manual");
            self.dismissed.remove(&BannerId::Notice);
        }
        self.restart.is_some()
    }

    /// Uruchamia launcher (przy zamykaniu okna, po zapisie sesji i zamknięciu bazy).
    pub fn launch_restart(&mut self) {
        if let Some(mut cmd) = self.restart.take() {
            let _ = cmd.spawn();
        }
    }

    pub fn settings(&self) -> UpdateSettings {
        UpdateSettings {
            managed: self.info.is_managed(),
            version: self.app_version(),
            auto: if self.shared.is_some() {
                !self.machine_pinned
            } else {
                !self.info.pinned
            },
            auto_locked: self.shared.is_some() && !self.admin,
            roll_back_to: self.roll_back_target().map(ToString::to_string),
            restart_ready: matches!(self.phase(), Some(Phase::Installed { .. })),
            check: self.check_status(),
        }
    }
}

/// Stan instalacji z `current.json` (błąd odczytu – tylko uruchomiona wersja).
fn read_info(ctx: &LaunchContext) -> InstallInfo {
    let store = ctx.store();
    match store.read() {
        Ok(loaded) => {
            let previous_installed = loaded
                .state
                .previous
                .as_ref()
                .is_some_and(|p| store.is_installed(p));
            InstallInfo::from_state(&loaded.state, &ctx.version, previous_installed)
        }
        Err(_) => InstallInfo {
            running: Some(ctx.version.clone()),
            ..InstallInfo::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_launcher::CurrentState;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    /// Katalog stanu jak u launchera: `current.json` + `versions\<w>\teacherplay-app.exe`.
    fn install_dir(active: &str, previous: Option<&str>) -> (tempfile::TempDir, LaunchContext) {
        let dir = tempfile::tempdir().unwrap();
        let store = tp_launcher::StateStore::new(dir.path());
        for ver in std::iter::once(active).chain(previous) {
            let exe = store.app_exe(&v(ver));
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            std::fs::write(&exe, b"MZ").unwrap();
        }
        let state = CurrentState::new(v(active), previous.map(v));
        store.update(|s| *s = state).unwrap();
        let ctx = LaunchContext {
            state_dir: dir.path().to_path_buf(),
            version: v(active),
            launch_id: None,
            launcher_exe: None,
        };
        (dir, ctx)
    }

    #[test]
    fn powrot_ustawia_poprzednia_wersje_i_pinned() {
        let (_dir, ctx) = install_dir("1.3.0", Some("1.2.0"));
        let mut ui = UpdateUi::new(Some(ctx.clone()));
        assert_eq!(
            ui.open_options().pre_migration_label.as_deref(),
            Some("1.2.0")
        );
        assert_eq!(ui.settings().roll_back_to.as_deref(), Some("1.2.0"));
        assert!(ui.request_roll_back());
        assert_eq!(ui.pending_confirm(), Some(&v("1.2.0")));
        assert_eq!(ui.roll_back(), Ok(v("1.2.0")));
        let s = ctx.store().read().unwrap().state;
        assert_eq!(s.active, v("1.2.0"));
        assert_eq!(s.previous, Some(v("1.3.0")));
        assert!(s.pinned);
        // Po powrocie nie ma dokąd „wracać” z tej (nowszej) wersji.
        assert!(!ui.request_roll_back());
        assert!(!ui.settings().auto);
    }

    #[test]
    fn powrot_odrzucony_gdy_stan_sie_zmienil() {
        let (_dir, ctx) = install_dir("1.3.0", Some("1.2.0"));
        let mut ui = UpdateUi::new(Some(ctx.clone()));
        assert!(ui.request_roll_back());
        // W międzyczasie aktywna stała się inna wersja (np. kolejna aktualizacja).
        ctx.store().update(|s| s.activate(v("1.4.0"))).unwrap();
        assert_eq!(ui.roll_back(), Err(StateChangeError::Changed));
        let s = ctx.store().read().unwrap().state;
        assert_eq!(s.active, v("1.4.0"));
        assert!(!s.pinned);
    }

    #[test]
    fn przelacznik_aktualizacji_automatycznych() {
        let (_dir, ctx) = install_dir("1.2.0", None);
        let mut ui = UpdateUi::new(Some(ctx.clone()));
        assert!(ui.settings().auto);
        // Bez `repaint`/katalogu danych `start_auto` uruchomiłby wątek z siecią – test
        // tylko wyłącza (pinned), co nie startuje sprawdzania.
        ui.set_auto_update(false).unwrap();
        assert!(ctx.store().read().unwrap().state.pinned);
        assert!(!ui.settings().auto);
    }

    /// „Dla wszystkich” w katalogu tymczasowym: `policy` – katalog launchera (zapisywalny
    /// = administrator; nieistniejący = zwykły użytkownik), próg użytkownika obok.
    fn shared(root: &std::path::Path, admin: bool) -> SharedInstall {
        let launcher_dir = root.join("Program Files").join("TeacherPlay");
        if admin {
            std::fs::create_dir_all(&launcher_dir).unwrap();
        }
        SharedInstall {
            policy: Some(MachinePolicy::new(launcher_dir)),
            user_floor: Some(UserFloorFile::new(
                root.join("Local").join("version-floor.json"),
            )),
        }
    }

    #[test]
    fn dla_wszystkich_pinned_z_current_json_jest_pomijane() {
        let (_dir, ctx) = install_dir("1.2.0", None);
        // Inny użytkownik wyłączył aktualizacje w pliku zapisywalnym dla wszystkich.
        ctx.store().update(|s| s.pinned = true).unwrap();
        let root = tempfile::tempdir().unwrap();
        let ui = UpdateUi::with_shared(Some(ctx), Some(shared(root.path(), false)));
        assert!(!ui.info().pinned);
        assert!(ui.settings().auto);
        assert!(ui.settings().auto_locked);
        let p = ui.shared_policy().unwrap();
        assert!(!p.machine_pinned && !p.admin);
    }

    #[test]
    fn dla_wszystkich_przelacznik_tylko_dla_administratora() {
        let (_dir, ctx) = install_dir("1.2.0", None);
        let root = tempfile::tempdir().unwrap();
        // Zwykły użytkownik: odmowa, nic nie zostaje zapisane.
        let sh = shared(root.path(), false);
        let mut ui = UpdateUi::with_shared(Some(ctx.clone()), Some(sh.clone()));
        assert_eq!(ui.set_auto_update(false), Err(StateChangeError::NotAllowed));
        assert!(!sh.policy.as_ref().unwrap().path().exists());
        assert!(!ctx.store().read().unwrap().state.pinned);
        // Administrator: zasada komputera w katalogu launchera, `current.json` bez zmian.
        let sh = shared(root.path(), true);
        let mut ui = UpdateUi::with_shared(Some(ctx.clone()), Some(sh.clone()));
        assert!(!ui.settings().auto_locked);
        ui.set_auto_update(false).unwrap();
        assert!(sh.policy.as_ref().unwrap().pinned());
        assert!(!ctx.store().read().unwrap().state.pinned);
        assert!(!ui.settings().auto && ui.info().pinned);
        // Zwykły użytkownik widzi zasadę administratora i nie może jej zmienić.
        let user = SharedInstall {
            policy: sh.policy.clone(),
            ..shared(root.path(), false)
        };
        let ui = UpdateUi::with_shared(Some(ctx), Some(user));
        assert!(!ui.settings().auto && ui.info().pinned);
        let p = ui.shared_policy().unwrap();
        // W katalogu tymczasowym każdy może pisać – „administrator” wynika z prawa zapisu.
        assert!(p.machine_pinned);
    }

    #[test]
    fn dla_wszystkich_powrot_do_poprzedniej_zapisany_w_progu_uzytkownika() {
        let (_dir, ctx) = install_dir("1.3.0", Some("1.2.0"));
        let root = tempfile::tempdir().unwrap();
        let sh = shared(root.path(), false);
        let floor = sh.user_floor.clone().unwrap();
        // Aktualizacja 1.2.0 → 1.3.0 i udany start 1.3.0: poprzednia = 1.2.0.
        floor.record_run(&v("1.2.0")).unwrap();
        floor.record_run(&v("1.3.0")).unwrap();
        let mut ui = UpdateUi::with_shared(Some(ctx.clone()), Some(sh));
        assert!(ui.request_roll_back());
        assert_eq!(ui.roll_back(), Ok(v("1.2.0")));
        let f = floor.load();
        assert_eq!(f.rollback, Some(v("1.2.0")));
        assert!(f.allows(&v("1.2.0")));
        assert_eq!(ctx.store().read().unwrap().state.active, v("1.2.0"));
        // Świadomy powrót działa jak `pinned` tego użytkownika.
        assert!(ui.info().pinned);
    }

    #[test]
    fn dla_wszystkich_wroc_nie_schodzi_ponizej_poprzedniej_wersji() {
        // `current.json` (zapisywalny dla wszystkich) wskazuje 1.1.0 jako poprzednią, a ten
        // użytkownik zatwierdził 1.2.0 → 1.3.0: próg 1.2.0.
        let (_dir, ctx) = install_dir("1.3.0", Some("1.1.0"));
        let root = tempfile::tempdir().unwrap();
        let sh = shared(root.path(), false);
        let floor = sh.user_floor.clone().unwrap();
        floor.record_run(&v("1.2.0")).unwrap();
        floor.record_run(&v("1.3.0")).unwrap();
        let before = std::fs::read(floor.path()).unwrap();
        let mut ui = UpdateUi::with_shared(Some(ctx.clone()), Some(sh));
        // Przycisk „Wróć…” się nie pokazuje.
        assert!(!ui.request_roll_back());
        assert_eq!(ui.settings().roll_back_to, None);
        // Wymuszone potwierdzenie (np. stan zmieniony po otwarciu okna) – odmowa.
        ui.confirm = Some(v("1.1.0"));
        assert_eq!(ui.roll_back(), Err(StateChangeError::Changed));
        assert_eq!(std::fs::read(floor.path()).unwrap(), before);
        let s = ctx.store().read().unwrap().state;
        assert_eq!((s.active, s.previous), (v("1.3.0"), Some(v("1.1.0"))));
    }

    #[test]
    fn bez_launchera() {
        let mut ui = UpdateUi::new(None);
        assert!(!ui.settings().managed);
        assert_eq!(ui.app_version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(ui.set_auto_update(true), Err(StateChangeError::NotManaged));
        assert!(!ui.request_roll_back());
        // Bez launchera ponowne uruchomienie – prośba w banerze.
        assert!(!ui.prepare_restart());
        assert_eq!(
            ui.banners(),
            vec![Banner::Notice {
                key: "upd-restart-manual"
            }]
        );
        ui.dismiss(BannerId::Notice, None);
        assert!(ui.banners().is_empty());
    }

    #[test]
    fn zamkniety_baner_po_aktualizacji_zapamietany_w_bazie() {
        let (_dir, ctx) = install_dir("1.3.0", Some("1.2.0"));
        let data = tempfile::tempdir().unwrap();
        let store = Store::open(DataDir::new(data.path())).unwrap();
        let mut ui = UpdateUi::new(Some(ctx.clone()));
        ui.load_seen(Some(&store));
        assert!(matches!(ui.banners()[..], [Banner::Updated { .. }]));
        ui.dismiss(BannerId::Updated, Some(&store));
        assert_eq!(
            store.setting(SEEN_VERSION_KEY).unwrap().as_deref(),
            Some("1.3.0")
        );
        // Kolejne uruchomienie tej wersji: bez banera.
        let mut next = UpdateUi::new(Some(ctx));
        next.load_seen(Some(&store));
        assert!(next.banners().is_empty());
    }

    #[test]
    fn potwierdzenie_automatycznego_powrotu() {
        let (_dir, ctx) = install_dir("1.3.0", Some("1.2.0"));
        ctx.store()
            .update(|s| {
                s.apply_fallback(v("1.2.0"), tp_launcher::state::FallbackReason::Crashed, 1)
            })
            .unwrap();
        let ctx = LaunchContext {
            version: v("1.2.0"),
            ..ctx
        };
        let mut ui = UpdateUi::new(Some(ctx.clone()));
        assert!(matches!(ui.banners()[..], [Banner::Fallback { .. }]));
        ui.dismiss(BannerId::Fallback, None);
        assert!(ui.banners().is_empty());
        // Zapis w tle – czekamy chwilę na potwierdzenie w `current.json`.
        let acknowledged = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            ctx.store()
                .read()
                .ok()
                .and_then(|l| l.state.fallback)
                .is_some_and(|f| f.acknowledged)
        });
        assert!(acknowledged);
    }

    #[test]
    fn hook_robi_kopie_bazy_starej_wersji() {
        let data = tempfile::tempdir().unwrap();
        let dirs = DataDir::new(data.path());
        let hook = snapshot_hook(Some(dirs.clone()));
        let act = Activation {
            from: v("1.2.0"),
            to: v("1.3.0"),
        };
        // Bez bazy – nic do zrobienia, aktualizacja nie jest blokowana.
        assert_eq!(hook(&act), Ok(()));
        let store = Store::open(dirs.clone()).unwrap();
        store.set_setting("k", "v").unwrap();
        assert_eq!(hook(&act), Ok(()));
        assert!(dirs
            .snapshots_dir()
            .join("1.2.0")
            .join("teacherplay.db")
            .is_file());
        assert_eq!(snapshot_hook(None)(&act), Ok(()));
    }

    #[test]
    fn informacja_o_przywroconej_kopii() {
        let mut ui = UpdateUi::new(None);
        let report = RestoreReport {
            restored: tp_store::SnapshotInfo {
                dir: "x".into(),
                label: "1.2.0".into(),
                schema: 2,
                created_at_ms: 0,
                reason: None,
            },
            preserved: Some(std::path::PathBuf::from(r"C:\d\snapshots\rolled-back-1")),
            replaced_schema: 3,
        };
        ui.set_restored(Some(&report));
        assert_eq!(
            ui.banners(),
            vec![Banner::Restored {
                folder: "rolled-back-1".into()
            }]
        );
    }
}
