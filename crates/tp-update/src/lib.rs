//! tp-update: automatyczna aktualizacja z GitHub Releases (PLAN.md §4.2).
//!
//! # Użycie (program uruchomiony przez launcher)
//! ```ignore
//! if let Some(ctx) = tp_launcher::client::LaunchContext::detect() {
//!     let handle = tp_update::UpdateHandle::start_for_context(ctx, Some(Box::new(move || egui_ctx.request_repaint())))?;
//!     // co klatkę: handle.phase() → Phase::{Checking, Downloading{..}, Installed{..}, Available{..}, Failed(..)}
//! }
//! ```
//! Ręcznie: [`Updater::check`], [`Updater::install`] (`InstallMode::Manual` – „Zainstaluj”
//! przy `pinned`), [`Updater::cleanup`], [`Updater::with_before_activate`] (snapshot bazy).
//!
//! # Model zagrożeń
//! - **Sieć/serwer**: tylko HTTPS (TLS Windows, [`winhttp`]), przekierowania tylko na
//!   HTTPS. Autentyczność nie zależy od transportu: archiwum musi mieć skrót SHA-256
//!   z `SHA256SUMS` wydania i rozmiar z API, a `teacherplay-app.exe` w środku – ważny
//!   podpis Authenticode z zaufanym łańcuchem, wystawiony dla tego samego podmiotu co
//!   podpis launchera/bieżącego programu ([`verify`]). Zasób wersji w podpisanym programie
//!   musi być równy wersji wydania, więc starego podpisanego programu nie da się podać jako
//!   nowej wersji.
//! - **Obniżenie / powtórzenie**: instalowana jest tylko wersja nowsza niż aktywna
//!   i działająca ([`install::decide`]), nie wersje testowe i szkice, nie wersje porzucone
//!   przez crash-fallback, nic przy `pinned`. Manifest i archiwum mają wersję w nazwie.
//! - **Złośliwe archiwum**: płaska paczka, nazwy z listy dozwolonych, bez katalogów,
//!   dowiązań, DLL; limity liczone na zapisanych bajtach ([`archive`]).
//! - **Wyczerpanie zasobów**: limity rozmiaru i czasu ([`Limits`]).
//! - **Przerwanie** (prąd, zamknięcie): `current.json` zmienia się jednym atomowym zapisem
//!   na końcu, po pełnej weryfikacji; pozostałości są sprzątane ([`install`]).
//! - **Inni użytkownicy** (instalacja „dla wszystkich”, `versions\` zapisywalny dla
//!   Users): launcher przed startem sprawdza podpis i zawartość katalogu
//!   (`tp_launcher::guard`), program ogranicza ładowanie DLL do System32
//!   (`tp_launcher::client::harden_dll_search`).
//! - Aktualizacja nie zna ścieżek `%APPDATA%\TeacherPlay` ani skrótów i pisze tylko
//!   w `versions\` i `update.lock` katalogu stanu.
//!
//! # Wydanie na GitHubie (wymagania dla skryptu publikacji, Faza 6)
//! - znacznik `vX.Y.Z` (SemVer, bez `+build`), wydanie nie jest szkicem ani „pre-release”;
//! - plik `teacherplay-app-X.Y.Z.zip`: płaski, `teacherplay-app.exe` (+ opcjonalnie
//!   `LICENSE`, `*.txt`, `*.md`; build-release.ps1 dołącza `LICENSE`,
//!   `THIRD-PARTY-NOTICES.txt` i `LICENSE-graphics.txt`), kompresja Deflate albo bez, ≤ 64 MiB;
//! - plik `SHA256SUMS`: linie `<sha256 hex>  <nazwa pliku>` (m.in. dla archiwum), ≤ 64 KiB;
//! - `teacherplay-app.exe` podpisany Authenticode (SHA-256 + znacznik czasu RFC 3161)
//!   tym samym certyfikatem/podmiotem co launcher, z zasobem `VERSIONINFO`, w którym
//!   `ProductVersion` = `X.Y.Z` (dopuszczalne `X.Y.Z.0`).

pub mod archive;
pub mod config;
pub mod error;
pub mod github;
pub mod http;
pub mod install;
pub mod manifest;
/// Wersja z zasobu `VERSIONINFO` (przeniesione do tp-launcher – launcher też ją sprawdza).
pub use tp_launcher::pe_version;
pub mod status;
pub mod verify;
#[cfg(windows)]
pub mod winhttp;

pub use config::{Limits, UpdateConfig};
pub use error::{BlockReason, ErrorKind, HttpError, UpdateError};
pub use github::{Asset, ReleaseInfo};
pub use install::{
    decide, Activation, AutoOutcome, CheckOutcome, CleanupReport, Decision, InstallMode, Installed,
    SharedPolicy, Updater,
};
pub use status::{Failure, NoObserver, Notify, Observer, Phase, UpdateHandle};
pub use verify::{AuthenticodeVerifier, ExpectedPublisher, PackageVerifier, VersionBinding};

/// Weryfikacja podpisu Authenticode (ta sama, której używa launcher).
pub use tp_launcher::trust as signature;
