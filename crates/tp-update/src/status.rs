//! Stan aktualizacji dla UI: etapy, postęp, błędy i wątek tła ([`UpdateHandle`]).
//!
//! UI woła [`UpdateHandle::phase`] co klatkę (tanie – klon pod mutexem) albo odświeża
//! okno z wywołania zwrotnego `notify` (np. `ctx.request_repaint()`; postęp pobierania
//! najwyżej co 100 ms).

use std::io;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tp_launcher::client::LaunchContext;
use tp_launcher::AppVersion;

use crate::error::{BlockReason, ErrorKind, UpdateError};
use crate::github::ReleaseInfo;
use crate::install::{AutoOutcome, InstallMode, Updater};

/// Obserwator przebiegu (etapy, przerwanie). Metody wołane z wątku aktualizacji.
pub trait Observer: Sync {
    fn phase(&self, phase: Phase) {
        let _ = phase;
    }
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// Obserwator, który niczego nie robi.
pub struct NoObserver;
impl Observer for NoObserver {}

/// Błąd w postaci dla UI: rodzaj (wybór komunikatu) i szczegół techniczny (log).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: ErrorKind,
    pub message: String,
}

impl From<&UpdateError> for Failure {
    fn from(e: &UpdateError) -> Self {
        Failure {
            kind: e.kind(),
            message: e.to_string(),
        }
    }
}

/// Etap aktualizacji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Checking,
    /// Brak nowszej wersji (albo brak wydań).
    UpToDate,
    /// Nowsza wersja jest, ale nie instalujemy jej automatycznie (np. `pinned` – UI
    /// pokazuje „Dostępna jest nowa wersja X [Zainstaluj]” i woła
    /// [`UpdateHandle::spawn_install`] z tym `release`).
    Available {
        release: ReleaseInfo,
        reason: BlockReason,
    },
    Downloading {
        version: AppVersion,
        received: u64,
        total: u64,
    },
    Verifying {
        version: AppVersion,
    },
    Installing {
        version: AppVersion,
    },
    /// Zainstalowana i aktywna od następnego uruchomienia („Uruchom ponownie teraz” –
    /// `LaunchContext::restart_command`).
    Installed {
        version: AppVersion,
        previous: AppVersion,
    },
    Failed(Failure),
    Cancelled,
}

impl Phase {
    /// Etap końcowy (wątek zakończył pracę).
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Phase::UpToDate
                | Phase::Available { .. }
                | Phase::Installed { .. }
                | Phase::Failed(_)
                | Phase::Cancelled
        )
    }
}

/// Wywołanie zwrotne po zmianie etapu (z wątku aktualizacji).
pub type Notify = Box<dyn Fn() + Send + Sync>;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

struct Shared {
    phase: Mutex<Phase>,
    cancel: AtomicBool,
    finished: AtomicBool,
    notify: Option<Notify>,
    last_notify: Mutex<Option<Instant>>,
}

impl Shared {
    fn set(&self, phase: Phase, force_notify: bool) {
        let progress = matches!(phase, Phase::Downloading { .. });
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = phase;
        if let Some(n) = &self.notify {
            let now = Instant::now();
            let mut last = self.last_notify.lock().unwrap_or_else(|e| e.into_inner());
            let due = last.is_none_or(|t| now.duration_since(t) >= PROGRESS_INTERVAL);
            if force_notify || !progress || due {
                *last = Some(now);
                drop(last);
                n();
            }
        }
    }
}

impl Observer for Shared {
    fn phase(&self, phase: Phase) {
        self.set(phase, false);
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Aktualizacja w wątku tła `tp-update`. Upuszczenie uchwytu nie przerywa pracy
/// (zamknięcie programu w trakcie jest bezpieczne – patrz opis crate'a).
pub struct UpdateHandle {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl UpdateHandle {
    /// Program uruchomiony przez launcher: przygotowanie (WinHTTP, wydawca z podpisu
    /// launchera) i automatyczna aktualizacja – wszystko w tle (PLAN.md §4.2 p. 1).
    pub fn start_for_context(ctx: LaunchContext, notify: Option<Notify>) -> io::Result<Self> {
        Self::spawn(notify, move |obs| match Updater::for_launch_context(&ctx) {
            Ok(u) => auto_phase(u.run_auto(obs)),
            Err(e) => Phase::Failed(Failure::from(&e)),
        })
    }

    /// Jak [`UpdateHandle::start_for_context`], ale `configure` może uzupełnić aktualizator
    /// (np. [`Updater::with_before_activate`] – snapshot bazy). Przygotowanie (WinHTTP,
    /// podpis launchera) też w wątku tła, więc nie opóźnia pierwszej klatki.
    pub fn start_for_context_with(
        ctx: LaunchContext,
        configure: impl FnOnce(Updater) -> Updater + Send + 'static,
        notify: Option<Notify>,
    ) -> io::Result<Self> {
        Self::spawn(notify, move |obs| match Updater::for_launch_context(&ctx) {
            Ok(u) => auto_phase(configure(u).run_auto(obs)),
            Err(e) => Phase::Failed(Failure::from(&e)),
        })
    }

    /// „Zainstaluj” dla programu uruchomionego przez launcher (jak
    /// [`UpdateHandle::spawn_install`], przygotowanie aktualizatora w wątku tła).
    pub fn install_for_context_with(
        ctx: LaunchContext,
        release: ReleaseInfo,
        configure: impl FnOnce(Updater) -> Updater + Send + 'static,
        notify: Option<Notify>,
    ) -> io::Result<Self> {
        Self::spawn(notify, move |obs| match Updater::for_launch_context(&ctx) {
            Ok(u) => match configure(u).install(&release, InstallMode::Manual, obs) {
                Ok(i) => Phase::Installed {
                    version: i.version,
                    previous: i.previous,
                },
                Err(e) => error_phase(&e),
            },
            Err(e) => Phase::Failed(Failure::from(&e)),
        })
    }

    /// Automatyczna aktualizacja z aktualizatorem przygotowanym w wątku tła (`prepare`,
    /// np. [`Updater::for_launch_context`] – odczyt podpisu i WinHTTP nie opóźniają klatki).
    /// Tak samo działa „Sprawdź aktualizacje teraz” w Ustawieniach.
    pub fn spawn_auto_with(
        prepare: impl FnOnce() -> Result<Updater, UpdateError> + Send + 'static,
        notify: Option<Notify>,
    ) -> io::Result<Self> {
        Self::spawn(notify, move |obs| match prepare() {
            Ok(u) => auto_phase(u.run_auto(obs)),
            Err(e) => Phase::Failed(Failure::from(&e)),
        })
    }

    /// „Zainstaluj” z aktualizatorem przygotowanym w wątku tła (jak
    /// [`UpdateHandle::spawn_install`]).
    pub fn spawn_install_with(
        prepare: impl FnOnce() -> Result<Updater, UpdateError> + Send + 'static,
        release: ReleaseInfo,
        notify: Option<Notify>,
    ) -> io::Result<Self> {
        Self::spawn(notify, move |obs| match prepare() {
            Ok(u) => match u.install(&release, InstallMode::Manual, obs) {
                Ok(i) => Phase::Installed {
                    version: i.version,
                    previous: i.previous,
                },
                Err(e) => error_phase(&e),
            },
            Err(e) => Phase::Failed(Failure::from(&e)),
        })
    }

    /// Automatyczna aktualizacja: sprawdzenie i – gdy wolno – instalacja.
    pub fn spawn_auto(updater: Updater, notify: Option<Notify>) -> io::Result<Self> {
        Self::spawn(notify, move |obs| auto_phase(updater.run_auto(obs)))
    }

    /// Świadoma instalacja wskazanego wydania („Zainstaluj” przy `pinned`): zdejmuje
    /// `pinned`, pozwala zainstalować wersję porzuconą wcześniej przez crash-fallback.
    pub fn spawn_install(
        updater: Updater,
        release: ReleaseInfo,
        notify: Option<Notify>,
    ) -> io::Result<Self> {
        Self::spawn(notify, move |obs| {
            match updater.install(&release, InstallMode::Manual, obs) {
                Ok(i) => Phase::Installed {
                    version: i.version,
                    previous: i.previous,
                },
                Err(e) => error_phase(&e),
            }
        })
    }

    fn spawn(
        notify: Option<Notify>,
        job: impl FnOnce(&dyn Observer) -> Phase + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            phase: Mutex::new(Phase::Idle),
            cancel: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            notify,
            last_notify: Mutex::new(None),
        });
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("tp-update".into())
            .spawn(move || {
                let obs: &Shared = &worker;
                let last =
                    std::panic::catch_unwind(AssertUnwindSafe(|| job(obs))).unwrap_or_else(|_| {
                        Phase::Failed(Failure {
                            kind: ErrorKind::Internal,
                            message: "panic".into(),
                        })
                    });
                *worker.phase.lock().unwrap_or_else(|e| e.into_inner()) = last.clone();
                worker.finished.store(true, Ordering::Release);
                worker.set(last, true);
            })?;
        Ok(UpdateHandle {
            shared,
            thread: Some(thread),
        })
    }

    /// Bieżący etap.
    pub fn phase(&self) -> Phase {
        self.shared
            .phase
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Prośba o przerwanie (pobieranie kończy się najpóźniej po limicie przerwy bez
    /// danych). Po przełączeniu wersji nie ma już czego przerywać.
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// Czeka na koniec (testy, zamknięcie programu) i zwraca etap końcowy.
    pub fn wait(mut self) -> Phase {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.phase()
    }
}

fn auto_phase(r: Result<AutoOutcome, UpdateError>) -> Phase {
    match r {
        Ok(AutoOutcome::UpToDate) => Phase::UpToDate,
        Ok(AutoOutcome::Blocked { release, reason }) => Phase::Available { release, reason },
        Ok(AutoOutcome::Installed(i)) => Phase::Installed {
            version: i.version,
            previous: i.previous,
        },
        Err(e) => error_phase(&e),
    }
}

fn error_phase(e: &UpdateError) -> Phase {
    match e {
        UpdateError::Cancelled => Phase::Cancelled,
        other => Phase::Failed(Failure::from(other)),
    }
}
