//! Ustawienia aktualizacji: repozytorium, adresy, limity rozmiaru i czasu.

use std::time::Duration;

use tp_launcher::AppVersion;

/// Repozytorium wydań (PLAN.md §1).
pub const DEFAULT_OWNER: &str = "Kolachow";
pub const DEFAULT_REPO: &str = "TeacherPlay";
pub const GITHUB_API: &str = "https://api.github.com";
pub const GITHUB_WEB: &str = "https://github.com";

/// Twarde limity (ochrona przed złośliwą albo zepsutą odpowiedzią).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Sprawdzenie wydania (PLAN.md §4.2: 5 s).
    pub check_timeout: Duration,
    /// Całe pobieranie `SHA256SUMS` i archiwum.
    pub download_timeout: Duration,
    /// Najdłuższa przerwa bez danych (zawieszone połączenie). WinHTTP odmierza ją
    /// z dokładnością ok. 4 s (w górę).
    pub stall_timeout: Duration,
    /// Odpowiedź API GitHub.
    pub max_api_bytes: u64,
    /// `SHA256SUMS`.
    pub max_manifest_bytes: u64,
    /// Archiwum `teacherplay-app-<wersja>.zip` (program ≤ 15 MB wg §3.5).
    pub max_archive_bytes: u64,
    /// Jeden plik po rozpakowaniu.
    pub max_file_bytes: u64,
    /// Wszystkie pliki po rozpakowaniu.
    pub max_unpacked_bytes: u64,
    /// Wpisy w archiwum.
    pub max_entries: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            check_timeout: Duration::from_secs(5),
            download_timeout: Duration::from_secs(15 * 60),
            stall_timeout: Duration::from_secs(30),
            max_api_bytes: 1024 * 1024,
            max_manifest_bytes: 64 * 1024,
            max_archive_bytes: 64 * 1024 * 1024,
            max_file_bytes: 96 * 1024 * 1024,
            max_unpacked_bytes: 128 * 1024 * 1024,
            max_entries: tp_launcher::package::MAX_PACKAGE_FILES,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateConfig {
    pub owner: String,
    pub repo: String,
    /// Adres API (`https://api.github.com`; w testach serwer lokalny).
    pub api_base: String,
    /// Adres plików wydań (`https://github.com`).
    pub download_base: String,
    /// Wersja działającego programu.
    pub current_version: AppVersion,
    /// Nagłówek `User-Agent` (GitHub go wymaga). Bez danych użytkownika.
    pub user_agent: String,
    pub limits: Limits,
    /// Tylko testy: zezwala na `http://` do 127.0.0.1/localhost.
    pub allow_insecure_loopback: bool,
}

impl UpdateConfig {
    /// Ustawienia produkcyjne: GitHub `Kolachow/TeacherPlay`, tylko HTTPS.
    pub fn github(current_version: AppVersion) -> Self {
        UpdateConfig {
            owner: DEFAULT_OWNER.into(),
            repo: DEFAULT_REPO.into(),
            api_base: GITHUB_API.into(),
            download_base: GITHUB_WEB.into(),
            user_agent: format!("TeacherPlay-Updater/{current_version}"),
            current_version,
            limits: Limits::default(),
            allow_insecure_loopback: false,
        }
    }
}
