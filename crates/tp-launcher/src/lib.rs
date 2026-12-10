//! tp-launcher: mały `TeacherPlay.exe` (cel skrótu) i wspólny format `current.json`.
//!
//! Moduły:
//! - [`version`] – [`AppVersion`] (SemVer, bezpieczna nazwa katalogu),
//! - [`state`] – format `current.json` ([`CurrentState`]) i reguły: wybór wersji,
//!   crash-fallback, potwierdzenie startu, `activate` (tp-update),
//!   `roll_back_to_previous` (rollback),
//! - [`store`] – katalog stanu: blokada, atomowy zapis, odbudowa, skan `versions\`,
//! - [`layout`] – układ instalacji per-user / dla wszystkich,
//! - [`language`] – język UI: HKCU → HKLM (`Software\TeacherPlay\Language`, tylko
//!   odczyt) → język Windows → angielski; wspólny z programem (`tp_app::initial_language`),
//! - [`launch`] – uruchomienie programu z nadzorem startu ([`launch::run`]),
//! - [`client`] – strona programu: [`client::LaunchContext`], potwierdzenie „started”,
//! - [`fsutil`] – atomowy zapis i podmiana plików (`MoveFileEx`),
//! - [`trust`] – podpis Authenticode (`WinVerifyTrust`), wymóg wydawcy launchera,
//! - [`package`] – dozwolona zawartość `versions\<wersja>\` (bez DLL i podkatalogów),
//! - [`guard`] – sprawdzenie programu przed startem w trybie „dla wszystkich”,
//! - [`pe_version`] – `ProductVersion` z zasobu `VERSIONINFO` (launcher i tp-update),
//! - [`user_floor`] – próg wersji użytkownika w instalacji „dla wszystkich”
//!   (`%LOCALAPPDATA%`, wyjątek dla świadomego powrotu),
//! - [`policy`] – zasady komputera w instalacji „dla wszystkich” (`pinned` tylko od
//!   administratora, `policy.json` obok launchera),
//! - [`shell`]– AppUserModelID i `RelaunchCommand` okna programu (przypięcie do paska
//!   zadań wskazuje launcher), okno błędu.
//!
//! Launcher nie zna ścieżek skrótów ani `%APPDATA%\TeacherPlay` – nie może ich zmienić.

pub mod client;
pub mod fsutil;
pub mod guard;
pub mod language;
pub mod launch;
pub mod layout;
pub mod package;
pub mod pe_version;
pub mod policy;
pub mod shell;
pub mod state;
pub mod store;
pub mod trust;
pub mod user_floor;
pub mod version;

pub use layout::{InstallLayout, Scope};
pub use state::CurrentState;
pub use store::StateStore;
pub use version::AppVersion;
