//! TeacherPlay: uruchomienie okna. Pierwszy argument (opcjonalny) to plik dźwiękowy do
//! otwarcia: `cargo run -p tp-app -- "D:\nagrania\lekcja.mp3"`.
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
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TeacherPlay")
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size(tp_app::layout_view::MIN_WINDOW)
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "TeacherPlay",
        options,
        Box::new(move |cc| {
            if let Some(launcher) = &launcher {
                set_window_relaunch(cc, launcher);
            }
            let app = TeacherPlayApp::new(&cc.egui_ctx, initial_file);
            confirm_started();
            Ok(Box::new(app))
        }),
    )
}

/// Uruchamia zaufany launcher z tymi samymi argumentami (bez okna programu). Znacznik
/// [`tp_launcher::client::ENV_RELAUNCHED`] chroni przed pętlą.
fn relaunch(launcher: &std::path::Path) {
    let spawned = std::process::Command::new(launcher)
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
