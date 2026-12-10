//! `TeacherPlay.exe` – launcher (PLAN.md §4.1, §4.3). Uruchamia aktywną wersję programu
//! z `versions\`, pilnuje sygnału „started” i w razie awarii wraca do poprzedniej wersji.
//! Bez okna konsoli; okno pojawia się tylko, gdy nie da się uruchomić żadnej wersji.
#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::ffi::OsString;

use tp_i18n::{I18n, Language};
use tp_launcher::guard::VerifyingSpawner;
use tp_launcher::language;
use tp_launcher::launch::{self, LaunchError, LaunchOptions, StdSpawner};
use tp_launcher::trust::PublisherRequirement;
use tp_launcher::user_floor::UserFloorFile;
use tp_launcher::{InstallLayout, Scope};

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let result = InstallLayout::from_env_or_current_exe()
        .map_err(|e| LaunchError::Store(e.into()))
        .and_then(|layout| {
            let mut spawner = VerifyingSpawner::new(StdSpawner, requirement(&layout));
            // Próg wersji tego użytkownika (stosowany tylko „dla wszystkich”).
            let opts = LaunchOptions {
                user_floor: UserFloorFile::for_current_user(),
                ..LaunchOptions::default()
            };
            launch::run(&layout, &args, &mut spawner, &opts)
        });
    if let Err(e) = result {
        show_error(&e);
        std::process::exit(1);
    }
}

/// Tryb „dla wszystkich”: `versions\` jest zapisywalny dla każdego użytkownika, więc
/// uruchamiany jest tylko program podpisany przez wydawcę launchera (moduł `guard`).
/// Per-user: katalog należy do użytkownika – bez sprawdzania (szybszy start).
fn requirement(layout: &InstallLayout) -> PublisherRequirement {
    if layout.scope != Scope::AllUsers {
        return PublisherRequirement::None;
    }
    match std::env::current_exe() {
        Ok(me) => PublisherRequirement::of_launcher(&me),
        Err(e) => PublisherRequirement::Unverifiable(format!("{:?}", e.kind())),
    }
}

fn show_error(e: &LaunchError) {
    let i18n = I18n::new(ui_language());
    let text = match e {
        LaunchError::NoVersionInstalled => i18n.tr("launcher-error-no-version"),
        LaunchError::StartFailed {
            version, detail, ..
        } => i18n.tr_args(
            "launcher-error-start-failed",
            &[
                ("version", version.to_string().into()),
                ("detail", detail.clone().into()),
            ],
        ),
        LaunchError::Store(_) => i18n.tr("launcher-error-other"),
    };
    message_box(&i18n.tr("launcher-error-title"), &text);
}

/// Język okien błędów – jak w programie bez sesji (launcher nie czyta bazy):
/// HKCU → HKLM (`Software\TeacherPlay\Language`, tylko odczyt) → język Windows → angielski.
fn ui_language() -> Language {
    language::resolve_without_session(&language::SystemSource).language
}

fn message_box(title: &str, text: &str) {
    tp_launcher::shell::message_box(title, text);
}
