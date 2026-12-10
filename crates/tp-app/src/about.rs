//! „O programie” w Ustawieniach (PLAN.md §13): logo, nazwa i wersja, autor, licencja
//! i odnośniki (pełny tekst licencji, licencje bibliotek, repozytorium).
//!
//! Pliki licencji leżą w katalogu instalacji, obok launchera (instalator:
//! `{app}\LICENSE.txt`, `{app}\THIRD-PARTY-NOTICES.txt`). Katalog wynika z kontekstu
//! launchera ([`LaunchContext::launcher_exe`] – zmienna od launchera albo położenie
//! `versions\<wersja>\` przy instalacji „tylko dla mnie”), a nie ze ścieżki na sztywno.
//! Bez launchera (`cargo run`) albo bez pliku – strona pliku w repozytorium GitHub.
//! Otwieranie: `ShellExecuteW` („open”) w osobnym wątku – domyślny edytor tekstu albo
//! przeglądarka; błąd jest pomijany (bez okien systemowych).

use std::path::{Path, PathBuf};

use eframe::egui::ImageSource;
use tp_launcher::client::LaunchContext;

/// Autor programu (PLAN.md §13).
pub const AUTHOR: &str = "Mariusz Kolasiński";
/// Licencja programu (SPDX).
pub const LICENSE_ID: &str = "GPL-3.0-or-later";
/// Nazwa programu (nie jest tłumaczona).
pub const APP_NAME: &str = "TeacherPlay";
/// Repozytorium (PLAN.md §1).
pub const REPO_URL: &str = "https://github.com/Kolachow/TeacherPlay";

/// Wersja programu (z `Cargo.toml`).
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Odnośnik w sekcji „O programie”.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AboutLink {
    /// Pełny tekst licencji.
    License,
    /// Licencje użytych bibliotek (`THIRD-PARTY-NOTICES.txt`).
    Notices,
    /// Repozytorium GitHub.
    Repository,
}

impl AboutLink {
    pub const ALL: [AboutLink; 3] = [
        AboutLink::License,
        AboutLink::Notices,
        AboutLink::Repository,
    ];

    /// Klucz Fluent tekstu odnośnika.
    pub fn name_key(self) -> &'static str {
        match self {
            AboutLink::License => "about-license-text",
            AboutLink::Notices => "about-notices",
            AboutLink::Repository => "about-repository",
        }
    }

    /// Plik w katalogu instalacji (tak nazywa go instalator).
    fn file_name(self) -> Option<&'static str> {
        match self {
            AboutLink::License => Some("LICENSE.txt"),
            AboutLink::Notices => Some("THIRD-PARTY-NOTICES.txt"),
            AboutLink::Repository => None,
        }
    }

    /// Strona w repozytorium, gdy pliku nie ma.
    pub fn web_url(self) -> String {
        match self {
            AboutLink::License => format!("{REPO_URL}/blob/main/LICENSE"),
            AboutLink::Notices => format!("{REPO_URL}/blob/main/THIRD-PARTY-NOTICES.txt"),
            AboutLink::Repository => REPO_URL.to_owned(),
        }
    }
}

/// Co otworzyć.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    File(PathBuf),
    Url(String),
}

/// Katalog instalacji: katalog launchera (`TeacherPlay.exe`), jeśli znany.
pub fn install_dir(ctx: Option<&LaunchContext>) -> Option<PathBuf> {
    ctx?.launcher_exe
        .as_deref()?
        .parent()
        .map(Path::to_path_buf)
}

/// Plik z katalogu instalacji, a gdy go nie ma – strona w repozytorium.
pub fn resolve(link: AboutLink, install_dir: Option<&Path>) -> Target {
    link.file_name()
        .zip(install_dir)
        .map(|(name, dir)| dir.join(name))
        .filter(|p| p.is_file())
        .map_or_else(|| Target::Url(link.web_url()), Target::File)
}

/// Otwiera odnośnik w domyślnym programie (w tle; błąd pomijany).
pub fn open(link: AboutLink, ctx: Option<&LaunchContext>) {
    let target = resolve(link, install_dir(ctx).as_deref());
    let _ = std::thread::Builder::new()
        .name("tp-open-link".into())
        .spawn(move || shell_open(&target));
}

#[cfg(windows)]
fn shell_open(target: &Target) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide: Vec<u16> = match target {
        Target::File(p) => p.as_os_str().encode_wide().chain([0]).collect(),
        Target::Url(u) => u.encode_utf16().chain([0]).collect(),
    };
    let verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    // SAFETY: napisy zakończone zerem żyją do końca wywołania; COM zainicjowany w tym
    // wątku (zalecane dla ShellExecute) i zwolniony po wywołaniu.
    unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if com >= 0 {
            CoUninitialize();
        }
    }
}

#[cfg(not(windows))]
fn shell_open(_target: &Target) {}

/// Logo (SVG z `assets/brand`): kolorowe na jasnym tle, jasne na ciemnym.
pub fn logo(dark: bool) -> ImageSource<'static> {
    if dark {
        ImageSource::Bytes {
            uri: "bytes://brand/logo-light.svg".into(),
            bytes: include_bytes!("../../../assets/brand/logo-light.svg")
                .as_slice()
                .into(),
        }
    } else {
        ImageSource::Bytes {
            uri: "bytes://brand/logo-color.svg".into(),
            bytes: include_bytes!("../../../assets/brand/logo-color.svg")
                .as_slice()
                .into(),
        }
    }
}

/// Proporcje logo (viewBox 790,13 × 195).
pub const LOGO_ASPECT: f32 = 790.13 / 195.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plik_z_katalogu_instalacji_albo_strona_repozytorium() {
        let dir = tempfile::tempdir().unwrap();
        // Brak katalogu instalacji (`cargo run`) – strony GitHub.
        assert_eq!(
            resolve(AboutLink::License, None),
            Target::Url(format!("{REPO_URL}/blob/main/LICENSE"))
        );
        // Katalog bez plików – też strony.
        assert_eq!(
            resolve(AboutLink::Notices, Some(dir.path())),
            Target::Url(format!("{REPO_URL}/blob/main/THIRD-PARTY-NOTICES.txt"))
        );
        std::fs::write(dir.path().join("LICENSE.txt"), "GPL").unwrap();
        std::fs::write(dir.path().join("THIRD-PARTY-NOTICES.txt"), "x").unwrap();
        assert_eq!(
            resolve(AboutLink::License, Some(dir.path())),
            Target::File(dir.path().join("LICENSE.txt"))
        );
        assert_eq!(
            resolve(AboutLink::Notices, Some(dir.path())),
            Target::File(dir.path().join("THIRD-PARTY-NOTICES.txt"))
        );
        assert_eq!(
            resolve(AboutLink::Repository, Some(dir.path())),
            Target::Url(REPO_URL.into())
        );
    }

    #[test]
    fn katalog_instalacji_z_kontekstu_launchera() {
        assert_eq!(install_dir(None), None);
        let ctx = LaunchContext {
            state_dir: PathBuf::from(r"C:\ProgramData\TeacherPlay"),
            version: "1.1.0".parse().unwrap(),
            launch_id: None,
            launcher_exe: Some(PathBuf::from(
                r"C:\Program Files\TeacherPlay\TeacherPlay.exe",
            )),
        };
        assert_eq!(
            install_dir(Some(&ctx)),
            Some(PathBuf::from(r"C:\Program Files\TeacherPlay"))
        );
        let unknown = LaunchContext {
            launcher_exe: None,
            ..ctx
        };
        assert_eq!(install_dir(Some(&unknown)), None);
    }

    #[test]
    fn wersja_z_cargo() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }
}
