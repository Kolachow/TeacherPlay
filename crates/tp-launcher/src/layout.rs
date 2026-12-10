//! Układ instalacji (PLAN.md §4.1): gdzie jest launcher, a gdzie stan i wersje.
//!
//! - **Tylko dla mnie**: wszystko w jednym katalogu (`%LOCALAPPDATA%\Programs\TeacherPlay`):
//!   `TeacherPlay.exe`, `current.json`, `versions\`.
//! - **Dla wszystkich**: launcher w `%ProgramFiles%\TeacherPlay`, a `current.json`
//!   i `versions\` w `%ProgramData%\TeacherPlay` (instalator daje Users prawo zapisu tylko
//!   tam), więc aktualizacja nie wymaga UAC.
//!
//! Rozpoznanie ([`InstallLayout::detect`]), w kolejności:
//! 1. `launcher.json` obok launchera (`{"scope": "all-users", "min_version": "1.2.0"}`
//!    albo `"per-user"`) – pisze go instalator; katalog launchera jest chroniony tak samo
//!    jak sam launcher (`min_version` – [`InstallLayout::min_version`]);
//! 2. `current.json` albo `versions\` obok launchera → per-user;
//! 3. launcher w `Program Files` → dla wszystkich;
//! 4. inaczej per-user.
//!
//! Launcher nigdy nie tworzy, nie przenosi ani nie usuwa skrótów – nie zna ich ścieżek.

use std::fs;
use std::path::{Path, PathBuf};

use crate::store::{StateStore, STATE_FILE, VERSIONS_DIR};
use crate::version::AppVersion;

/// Nazwa pliku launchera (cel skrótu, nigdy nie zmienia ścieżki).
pub const LAUNCHER_EXE: &str = "TeacherPlay.exe";
/// Opcjonalny znacznik trybu instalacji obok launchera.
pub const LAUNCHER_CONFIG: &str = "launcher.json";
/// Nazwa katalogu produktu w `%ProgramData%`.
pub const PRODUCT_DIR: &str = "TeacherPlay";
/// Ręczne testy: katalog instalacji „per-user” zamiast katalogu launchera.
pub const ENV_INSTALL_DIR: &str = "TEACHERPLAY_INSTALL_DIR";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    PerUser,
    AllUsers,
}

/// Katalogi systemowe potrzebne do rozpoznania układu (w testach – katalogi tymczasowe).
#[derive(Clone, Debug, Default)]
pub struct KnownDirs {
    /// `%ProgramFiles%`, `%ProgramW6432%`, `%ProgramFiles(x86)%`.
    pub program_files: Vec<PathBuf>,
    /// `%ProgramData%`.
    pub program_data: Option<PathBuf>,
}

impl KnownDirs {
    pub fn from_env() -> Self {
        let get = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        KnownDirs {
            program_files: ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(get)
                .collect(),
            program_data: get("ProgramData"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallLayout {
    /// Katalog `TeacherPlay.exe`.
    pub launcher_dir: PathBuf,
    /// Katalog `current.json` i `versions\`.
    pub state_dir: PathBuf,
    pub scope: Scope,
}

impl InstallLayout {
    /// Wszystko w jednym katalogu (per-user; też testy).
    pub fn single_dir(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        InstallLayout {
            launcher_dir: dir.clone(),
            state_dir: dir,
            scope: Scope::PerUser,
        }
    }

    /// Rozpoznanie układu dla launchera w `launcher_dir` (patrz opis modułu).
    pub fn detect(launcher_dir: &Path, known: &KnownDirs) -> Self {
        let per_user = || Self::single_dir(launcher_dir);
        let all_users = || match &known.program_data {
            Some(pd) => InstallLayout {
                launcher_dir: launcher_dir.to_path_buf(),
                state_dir: pd.join(PRODUCT_DIR),
                scope: Scope::AllUsers,
            },
            None => per_user(),
        };
        match read_scope_marker(launcher_dir) {
            Some(Scope::AllUsers) => return all_users(),
            Some(Scope::PerUser) => return per_user(),
            None => {}
        }
        if launcher_dir.join(STATE_FILE).is_file() || launcher_dir.join(VERSIONS_DIR).is_dir() {
            return per_user();
        }
        if known
            .program_files
            .iter()
            .any(|pf| is_within(launcher_dir, pf))
        {
            return all_users();
        }
        per_user()
    }

    /// Układ dla działającego launchera: `TEACHERPLAY_INSTALL_DIR` (ręczne testy) albo
    /// rozpoznanie z położenia `TeacherPlay.exe`.
    pub fn from_env_or_current_exe() -> std::io::Result<Self> {
        if let Some(dir) = std::env::var_os(ENV_INSTALL_DIR).filter(|v| !v.is_empty()) {
            return Ok(Self::single_dir(PathBuf::from(dir)));
        }
        let exe = std::env::current_exe()?;
        let dir = exe
            .parent()
            .ok_or_else(|| std::io::Error::other("launcher bez katalogu"))?;
        Ok(Self::detect(dir, &KnownDirs::from_env()))
    }

    /// Najniższa wersja, którą launcher może uruchomić (W1, docs/review-faza7.md): pole
    /// `min_version` w `launcher.json` obok launchera. Tylko w trybie „dla wszystkich” –
    /// plik leży wtedy w `Program Files` (zapis tylko dla administratorów; pisze go
    /// instalator), a `versions\` jest zapisywalny dla wszystkich. Chroni przed
    /// podłożeniem starego, prawdziwie podpisanego wydania (np. ze znanym błędem).
    pub fn min_version(&self) -> Option<AppVersion> {
        if self.scope != Scope::AllUsers {
            return None;
        }
        let v = read_config(&self.launcher_dir)?;
        v.get("min_version")?.as_str()?.parse().ok()
    }

    pub fn launcher_exe(&self) -> PathBuf {
        self.launcher_dir.join(LAUNCHER_EXE)
    }

    pub fn store(&self) -> StateStore {
        StateStore::new(&self.state_dir)
    }
}

fn read_config(dir: &Path) -> Option<serde_json::Value> {
    let bytes = fs::read(dir.join(LAUNCHER_CONFIG)).ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    serde_json::from_slice(bytes).ok()
}

fn read_scope_marker(dir: &Path) -> Option<Scope> {
    let v = read_config(dir)?;
    match v.get("scope")?.as_str()? {
        "all-users" => Some(Scope::AllUsers),
        "per-user" => Some(Scope::PerUser),
        _ => None,
    }
}

/// Czy `path` leży w `parent` (porównanie bez wielkości liter, jak w NTFS).
pub(crate) fn is_within(path: &Path, parent: &Path) -> bool {
    let norm = |p: &Path| -> String {
        let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
        let s = s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s);
        s.trim_end_matches('\\').to_owned()
    };
    let (p, root) = (norm(path), norm(parent));
    !root.is_empty() && (p == root || p.starts_with(&format!("{root}\\")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(root: &Path) -> KnownDirs {
        KnownDirs {
            program_files: vec![root.join("Program Files")],
            program_data: Some(root.join("ProgramData")),
        }
    }

    #[test]
    fn per_user_w_localappdata() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Local").join("Programs").join("TeacherPlay");
        fs::create_dir_all(&dir).unwrap();
        let l = InstallLayout::detect(&dir, &known(t.path()));
        assert_eq!(l, InstallLayout::single_dir(&dir));
        assert_eq!(l.launcher_exe(), dir.join("TeacherPlay.exe"));
    }

    #[test]
    fn dla_wszystkich_w_program_files() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("PROGRAM FILES").join("TeacherPlay");
        fs::create_dir_all(&dir).unwrap();
        let l = InstallLayout::detect(&dir, &known(t.path()));
        assert_eq!(l.scope, Scope::AllUsers);
        assert_eq!(
            l.state_dir,
            t.path().join("ProgramData").join("TeacherPlay")
        );
        assert_eq!(l.launcher_dir, dir);
        // „Program Files Extra” to nie jest Program Files.
        let other = t.path().join("Program Files Extra").join("TeacherPlay");
        fs::create_dir_all(&other).unwrap();
        assert_eq!(
            InstallLayout::detect(&other, &known(t.path())).scope,
            Scope::PerUser
        );
    }

    #[test]
    fn znacznik_ma_pierwszenstwo() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("D-Apps").join("TeacherPlay");
        fs::create_dir_all(dir.join("versions")).unwrap();
        fs::write(
            dir.join(LAUNCHER_CONFIG),
            "\u{feff}{\"scope\":\"all-users\"}",
        )
        .unwrap();
        let l = InstallLayout::detect(&dir, &known(t.path()));
        assert_eq!(l.scope, Scope::AllUsers);
        fs::write(dir.join(LAUNCHER_CONFIG), r#"{"scope":"per-user"}"#).unwrap();
        let pf = t.path().join("Program Files").join("TeacherPlay");
        fs::create_dir_all(&pf).unwrap();
        fs::write(pf.join(LAUNCHER_CONFIG), r#"{"scope":"per-user"}"#).unwrap();
        assert_eq!(
            InstallLayout::detect(&pf, &known(t.path())).scope,
            Scope::PerUser
        );
        // Zły znacznik jest ignorowany.
        fs::write(pf.join(LAUNCHER_CONFIG), r#"{"scope":"x"}"#).unwrap();
        assert_eq!(
            InstallLayout::detect(&pf, &known(t.path())).scope,
            Scope::AllUsers
        );
    }

    #[test]
    fn stan_obok_launchera_wygrywa_z_program_files() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Program Files").join("TeacherPlay");
        fs::create_dir_all(dir.join("versions")).unwrap();
        assert_eq!(
            InstallLayout::detect(&dir, &known(t.path())).scope,
            Scope::PerUser
        );
        // Brak %ProgramData% – zostaje katalog launchera.
        let bare = t.path().join("Program Files").join("TP2");
        fs::create_dir_all(&bare).unwrap();
        let k = KnownDirs {
            program_files: vec![t.path().join("Program Files")],
            program_data: None,
        };
        assert_eq!(
            InstallLayout::detect(&bare, &k),
            InstallLayout::single_dir(&bare)
        );
    }

    #[test]
    fn minimalna_wersja_tylko_dla_wszystkich() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Program Files").join("TeacherPlay");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(LAUNCHER_CONFIG),
            r#"{"scope":"all-users","min_version":"1.2.0"}"#,
        )
        .unwrap();
        let l = InstallLayout::detect(&dir, &known(t.path()));
        assert_eq!(l.min_version(), Some("1.2.0".parse().unwrap()));
        // Per-user: katalog należy do użytkownika – pole bez znaczenia.
        fs::write(
            dir.join(LAUNCHER_CONFIG),
            r#"{"scope":"per-user","min_version":"1.2.0"}"#,
        )
        .unwrap();
        assert_eq!(
            InstallLayout::detect(&dir, &known(t.path())).min_version(),
            None
        );
        // Brak albo zła wartość – bez progu.
        fs::write(
            dir.join(LAUNCHER_CONFIG),
            r#"{"scope":"all-users","min_version":"x"}"#,
        )
        .unwrap();
        assert_eq!(
            InstallLayout::detect(&dir, &known(t.path())).min_version(),
            None
        );
    }

    #[test]
    fn zawieranie_sciezek() {
        assert!(is_within(
            Path::new(r"C:\Program Files\TP"),
            Path::new(r"c:\program files\")
        ));
        assert!(is_within(
            Path::new(r"\\?\C:\Program Files\TP"),
            Path::new(r"C:\Program Files")
        ));
        assert!(!is_within(
            Path::new(r"C:\Program Files2\TP"),
            Path::new(r"C:\Program Files")
        ));
        assert!(!is_within(Path::new(r"C:\x"), Path::new("")));
    }
}
