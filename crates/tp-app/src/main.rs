//! TeacherPlay: uruchomienie okna. Pierwszy argument (opcjonalny) to plik dźwiękowy do
//! otwarcia: `cargo run -p tp-app -- "D:\nagrania\lekcja.mp3"`.
//!
//! Aplikacja okienkowa (podsystem PE 2), jak launcher: bez tego Windows otwierał przy
//! każdym starcie ze skrótu osobne okno konsoli (Faza 9). stdout/stderr nikt nie widzi,
//! więc błędy startu idą do `logs\app.log` i do okna komunikatu ([`report_start_error`]).
#![cfg_attr(not(test), windows_subsystem = "windows")]
use eframe::egui;
use tp_app::app::TeacherPlayApp;
use tp_launcher::client::StartPlan;

fn main() -> eframe::Result<()> {
    // Przed czymkolwiek innym: biblioteki DLL ładowane w trakcie działania (LoadLibrary
    // bez pełnej ścieżki) tylko z System32, nie z katalogu wersji ani katalogu bieżącego.
    // W trybie „dla wszystkich” `versions\` jest zapisywalny dla użytkowników (PLAN.md
    // §4.1); dla prostoty i jednakowego działania sterowników GPU/audio – zawsze.
    // Importy statyczne ogranicza `/DEPENDENTLOADFLAG:0x800` (build.rs).
    let _ = tp_launcher::client::harden_dll_search();
    let logs = logs_dir();
    log_panics(logs.clone());
    // Start z pominięciem launchera (np. przypięcie do paska sprzed poprawki K1):
    // przez launcher (sprawdzenie wersji i podpisu) albo wcale.
    let launch = match StartPlan::detect() {
        StartPlan::Run(ctx) => ctx,
        StartPlan::ViaLauncher(launcher) => {
            relaunch(&launcher);
            return Ok(());
        }
        StartPlan::Refuse => {
            refuse_start();
            std::process::exit(1);
        }
    };
    // Pasek zadań: okno = ta sama aplikacja co skróty instalatora, przypięcie wskazuje
    // launcher (tp_launcher::shell). Tylko w instalacji ze znanym launcherem.
    let launcher = launch.as_ref().and_then(|c| c.launcher_exe.clone());
    if launcher.is_some() {
        tp_launcher::shell::set_process_app_id();
    }
    let initial_file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    // Renderer wgpu na DirectX 12 (§13, uwaga 8: glow/WGL przywieszał się przy zmianie
    // rozmiaru okna na sterowniku Intel Arc), tylko na karcie sprzętowej. Gdy karta nie ma
    // DirectX 12 (stara karta, maszyna wirtualna, pulpit zdalny) – glow (OpenGL na karcie),
    // a DirectX 12 na procesorze (WARP) dopiero, gdy i glow nie ruszy (W1,
    // `tp_app::renderer::ATTEMPTS`). eframe sam tego nie robi; pętla zdarzeń winit jest
    // wspólna dla wszystkich prób (`run_and_return`), a okno nieudanej próby jest jeszcze
    // niewidoczne i znika z nią – bez nowych procesów. Wszystko w tym samym procesie przed
    // potwierdzeniem startu, więc launcher widzi jeden zwykły start (PLAN.md §4.3).
    let created = std::rc::Rc::new(std::cell::Cell::new(false));
    let attempts = tp_app::renderer::ATTEMPTS;
    let mut result = Ok(());
    for (n, attempt) in attempts.into_iter().enumerate() {
        result = run_window(
            attempt,
            launcher.clone(),
            initial_file.clone(),
            logs.clone(),
            &created,
        );
        let Err(e) = &result else { break };
        // Błąd po powstaniu programu nie jest sprawą renderera – bez kolejnej próby.
        if created.get() {
            break;
        }
        if let Some(next) = attempts.get(n + 1) {
            tp_app::fonts::write_log(
                logs.as_deref(),
                &[format!(
                    "renderer {} failed: {e}; fallback: {}",
                    attempt.label(),
                    next.label()
                )],
            );
        }
    }
    if let Err(e) = &result {
        report_start_error(logs.as_deref(), e);
    }
    result
}

/// Jedno okno programu w próbie `attempt`. `created` = program już powstał (błąd po
/// tym momencie nie jest powodem do kolejnej próby z innym rendererem). Użyty renderer
/// i karta trafiają do `logs\app.log` przy każdym starcie.
fn run_window(
    attempt: tp_app::renderer::Attempt,
    launcher: Option<std::path::PathBuf>,
    initial_file: Option<std::path::PathBuf>,
    logs: Option<std::path::PathBuf>,
    created: &std::rc::Rc<std::cell::Cell<bool>>,
) -> eframe::Result<()> {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TeacherPlay")
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size(tp_app::layout_view::MIN_WINDOW)
            .with_icon(app_icon()),
        renderer: attempt.renderer(),
        ..Default::default()
    };
    if let Some(policy) = attempt.policy() {
        options.wgpu_options = tp_app::renderer::wgpu_options(policy);
    }
    let created = created.clone();
    eframe::run_native(
        "TeacherPlay",
        options,
        Box::new(move |cc| {
            created.set(true);
            let used = match (&cc.wgpu_render_state, &cc.gl) {
                (Some(rs), _) => tp_app::renderer::describe_wgpu(attempt, &rs.adapter.get_info()),
                (None, Some(gl)) => tp_app::renderer::describe_glow(gl),
                (None, None) => format!("renderer: {}", attempt.label()),
            };
            tp_app::fonts::write_log(logs.as_deref(), &[used]);
            if let Some(launcher) = &launcher {
                set_window_relaunch(cc, launcher);
            }
            let app = TeacherPlayApp::new(&cc.egui_ctx, initial_file);
            confirm_started();
            Ok(Box::new(app))
        }),
    )
}

/// `logs\` katalogu danych (ten sam wybór co w `TeacherPlayApp::new`).
fn logs_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(tp_app::app::DATA_DIR_ENV)
        .map(tp_store::DataDir::new)
        .or_else(tp_store::DataDir::default_location)
        .map(|d| d.logs_dir())
}

/// Panika trafia także do `logs\app.log`: bez konsoli komunikat ze stderr przepada.
fn log_panics(logs: Option<std::path::PathBuf>) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tp_app::fonts::write_log(logs.as_deref(), &[format!("panic: {info}")]);
        default(info);
    }));
}

/// Okno nie powstało (np. brak obsługi grafiki): wpis w logu, a przy starcie bez
/// launchera także okno komunikatu. Przy starcie przez launcher okno pokazuje launcher
/// (`launcher-error-start-failed`), gdy żadna wersja nie potwierdzi startu – bez dwóch
/// okien z tym samym błędem.
fn report_start_error(logs: Option<&std::path::Path>, e: &eframe::Error) {
    tp_app::fonts::write_log(logs, &[format!("start: {e}")]);
    if tp_launcher::client::LaunchContext::detect().is_some() {
        return;
    }
    let lang = tp_launcher::language::resolve_without_session(&tp_launcher::language::SystemSource);
    let i18n = tp_i18n::I18n::new(lang.language);
    tp_launcher::shell::message_box(
        &i18n.tr("launcher-error-title"),
        &i18n.tr_args(
            "launcher-error-start-failed",
            &[
                ("version", env!("CARGO_PKG_VERSION").into()),
                ("detail", e.to_string().into()),
            ],
        ),
    );
}

/// Uruchamia zaufany launcher z tymi samymi argumentami (bez okna programu). Znacznik
/// [`tp_launcher::client::ENV_RELAUNCHED`] chroni przed pętlą.
fn relaunch(launcher: &std::path::Path) {
    let mut cmd = std::process::Command::new(launcher);
    let spawned = tp_launcher::shell::without_console(&mut cmd)
        .args(std::env::args_os().skip(1))
        .env(tp_launcher::client::ENV_RELAUNCHED, "1")
        .spawn();
    if spawned.is_err() {
        refuse_start();
    }
}

/// Komunikat, gdy programu nie wolno albo nie da się uruchomić z pominięciem launchera
/// (te same teksty co okno błędu launchera, język jak w launcherze).
fn refuse_start() {
    let lang = tp_launcher::language::resolve_without_session(&tp_launcher::language::SystemSource);
    let i18n = tp_i18n::I18n::new(lang.language);
    tp_launcher::shell::message_box(
        &i18n.tr("launcher-error-title"),
        &i18n.tr("launcher-error-other"),
    );
}

/// `RelaunchCommand` i AppUserModelID na oknie (K1). Błąd jest pomijany – przypięcie
/// działałoby wtedy jak przed poprawką, a start przez nie i tak przechodzi przez
/// [`StartPlan`].
fn set_window_relaunch(cc: &eframe::CreationContext<'_>, launcher: &std::path::Path) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = cc.window_handle() {
        if let RawWindowHandle::Win32(h) = handle.as_raw() {
            // SAFETY: uchwyt okna eframe tego procesu, istnieje przez cały czas działania.
            let _ = unsafe {
                tp_launcher::shell::set_window_relaunch(h.hwnd.get() as *mut _, launcher)
            };
        }
    }
}

/// Sygnał „started” dla launchera (PLAN.md §4.3): okno i dane są gotowe. W osobnym
/// wątku, żeby blokada `current.json` nie opóźniła pierwszej klatki. Bez launchera
/// (np. `cargo run`) nic nie robi.
fn confirm_started() {
    if let Some(ctx) = tp_launcher::client::LaunchContext::detect() {
        let _ = std::thread::Builder::new()
            .name("tp-started".into())
            .spawn(move || {
                let _ = ctx.confirm_started();
            });
    }
}

/// Ikona okna (pełny znak 256 px, PNG z `assets/brand`).
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/brand/app-icon-256.png"))
        .unwrap_or_default()
}
