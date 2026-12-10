//! Próg wersji jednego użytkownika w instalacji „dla wszystkich” (docs/review-faza7.md,
//! ocena luki „tp-update nie podnosi `min_version`”).
//!
//! `versions\` i `current.json` w `%ProgramData%\TeacherPlay` są zapisywalne dla
//! wszystkich użytkowników, a próg z `launcher.json` w Program Files podnosi tylko
//! instalator. Każdy użytkownik ma więc własny próg w miejscu, którego inni nie mogą
//! zapisać: `%LOCALAPPDATA%\TeacherPlay\version-floor.json`
//!
//! ```json
//! {"format":1,"floor":"1.3.0","rollback":"1.2.0"}
//! ```
//!
//! - `floor` – najwyższa wersja, którą ten użytkownik już uruchomił (potwierdzony start
//!   w launcherze) albo z której zaktualizował program (tp-update). Launcher nie
//!   uruchamia niższej ([`UserFloor::allows`]).
//! - `rollback` – wyjątek: wersja, do której użytkownik świadomie wrócił przyciskiem
//!   „Wróć…” (PLAN.md §4.3). Dopóki jest ustawiony, launcher pozwala na tę jedną wersję,
//!   a tp-update traktuje go jak `pinned` tego użytkownika (brak automatycznej
//!   instalacji). Znika, gdy użytkownik znów uruchomi wersję ≥ `floor` albo sam
//!   zainstaluje nowszą („Zainstaluj”).
//!
//! Skutek uboczny (świadomy): wersja, która kiedyś wystartowała poprawnie, a teraz nie
//! startuje, nie spowoduje automatycznego powrotu poniżej progu – launcher pokaże błąd.
//! Powrót tuż po aktualizacji (nowa wersja nigdy nie wystartowała) działa jak dawniej.
//!
//! Plik pisze tylko proces tego użytkownika (launcher, tp-update, program), pod blokadą
//! `version-floor.lock` i atomowo; uszkodzony albo nieczytelny plik = brak progu
//! użytkownika (zostaje próg z Program Files). Deinstalator usuwa
//! `%LOCALAPPDATA%\TeacherPlay` wszystkich profili.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::fsutil;
use crate::layout::PRODUCT_DIR;
use crate::version::AppVersion;

/// Nazwa pliku progu w `%LOCALAPPDATA%\TeacherPlay`.
pub const USER_FLOOR_FILE: &str = "version-floor.json";
const LOCK_SUFFIX: &str = ".lock";
const MAX_BYTES: u64 = 4096;

/// Zawartość pliku progu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserFloor {
    pub floor: Option<AppVersion>,
    pub rollback: Option<AppVersion>,
}

impl UserFloor {
    /// Czy ten użytkownik może uruchomić wersję `v` (bez progu z Program Files).
    pub fn allows(&self, v: &AppVersion) -> bool {
        self.floor.as_ref().is_none_or(|f| v >= f) || self.rollback.as_ref() == Some(v)
    }

    /// Użytkownik uruchomił `v` (albo z niej zaktualizował): próg rośnie do `v`; wersja
    /// ≥ progu kończy świadomy powrót. Uruchomienie wersji z wyjątku niczego nie zmienia.
    pub fn record_run(&mut self, v: &AppVersion) {
        if self.rollback.as_ref() == Some(v) {
            return;
        }
        if self.floor.as_ref().is_none_or(|f| v >= f) {
            self.floor = Some(v.clone());
            self.rollback = None;
        }
    }

    /// „Wróć…” do `target` (świadoma decyzja użytkownika).
    pub fn allow_rollback(&mut self, target: &AppVersion) {
        self.rollback = Some(target.clone());
    }

    /// Świadomy powrót trwa (tp-update nie instaluje wtedy automatycznie).
    pub fn rollback_active(&self) -> bool {
        self.rollback.is_some()
    }

    fn parse(bytes: &[u8]) -> Self {
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
            return Self::default();
        };
        let get = |k: &str| v.get(k)?.as_str()?.parse::<AppVersion>().ok();
        UserFloor {
            floor: get("floor"),
            rollback: get("rollback"),
        }
    }

    fn to_json(&self) -> String {
        let mut v = json!({ "format": 1 });
        if let Some(f) = &self.floor {
            v["floor"] = json!(f.to_string());
        }
        if let Some(r) = &self.rollback {
            v["rollback"] = json!(r.to_string());
        }
        v.to_string()
    }
}

/// Plik progu jednego użytkownika.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserFloorFile {
    path: PathBuf,
}

impl UserFloorFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        UserFloorFile { path: path.into() }
    }

    /// `%LOCALAPPDATA%\TeacherPlay\version-floor.json` bieżącego użytkownika.
    pub fn for_current_user() -> Option<Self> {
        let local = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?;
        Some(Self::new(
            PathBuf::from(local).join(PRODUCT_DIR).join(USER_FLOOR_FILE),
        ))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Odczyt; brak, uszkodzony albo za duży plik – próg pusty.
    pub fn load(&self) -> UserFloor {
        match fs::metadata(&self.path) {
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES => {}
            _ => return UserFloor::default(),
        }
        fs::read(&self.path)
            .map(|b| UserFloor::parse(&b))
            .unwrap_or_default()
    }

    /// Zmiana pod blokadą i atomowy zapis (tylko gdy treść się zmieniła).
    pub fn update(&self, f: impl FnOnce(&mut UserFloor)) -> io::Result<UserFloor> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut lock_name = self.path.as_os_str().to_owned();
        lock_name.push(LOCK_SUFFIX);
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(PathBuf::from(lock_name))?;
        lock.lock()?;
        let before = self.load();
        let mut after = before.clone();
        f(&mut after);
        if after != before {
            fsutil::atomic_write(&self.path, after.to_json().as_bytes())?;
        }
        Ok(after)
    }

    /// [`UserFloor::record_run`] z zapisem.
    pub fn record_run(&self, v: &AppVersion) -> io::Result<UserFloor> {
        self.update(|s| s.record_run(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    #[test]
    fn prog_rosnie_i_nigdy_nie_spada() {
        let mut f = UserFloor::default();
        assert!(f.allows(&v("0.0.1")));
        f.record_run(&v("1.3.0"));
        assert_eq!(f.floor, Some(v("1.3.0")));
        f.record_run(&v("1.2.0"));
        assert_eq!(f.floor, Some(v("1.3.0")));
        assert!(!f.allows(&v("1.2.0")));
        assert!(f.allows(&v("1.3.0")) && f.allows(&v("1.4.0")));
    }

    #[test]
    fn swiadomy_powrot_to_wyjatek_do_kolejnego_startu_nowszej() {
        let mut f = UserFloor::default();
        f.record_run(&v("1.3.0"));
        f.allow_rollback(&v("1.2.0"));
        assert!(f.allows(&v("1.2.0")) && f.rollback_active());
        assert!(!f.allows(&v("1.1.0")));
        // Start wersji z wyjątku nie zmienia niczego.
        f.record_run(&v("1.2.0"));
        assert_eq!(f.rollback, Some(v("1.2.0")));
        // Start wersji ≥ progu kończy powrót.
        f.record_run(&v("1.3.0"));
        assert!(!f.rollback_active() && !f.allows(&v("1.2.0")));
    }

    #[test]
    fn plik_zapis_odczyt_i_uszkodzenie() {
        let t = tempfile::tempdir().unwrap();
        let file = UserFloorFile::new(t.path().join("TeacherPlay").join(USER_FLOOR_FILE));
        assert_eq!(file.load(), UserFloor::default());
        file.record_run(&v("1.3.0")).unwrap();
        file.update(|s| s.allow_rollback(&v("1.2.0"))).unwrap();
        let text: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
        assert_eq!(
            text,
            json!({"format": 1, "floor": "1.3.0", "rollback": "1.2.0"})
        );
        assert_eq!(
            file.load(),
            UserFloor {
                floor: Some(v("1.3.0")),
                rollback: Some(v("1.2.0"))
            }
        );
        fs::write(file.path(), b"{\"floor\":\"x\"").unwrap();
        assert_eq!(file.load(), UserFloor::default());
        fs::write(file.path(), vec![b' '; 5000]).unwrap();
        assert_eq!(file.load(), UserFloor::default());
        // BOM dopuszczalny.
        fs::write(file.path(), "\u{feff}{\"floor\":\"2.0.0\"}").unwrap();
        assert_eq!(file.load().floor, Some(v("2.0.0")));
    }
}
