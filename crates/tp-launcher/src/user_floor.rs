//! Próg wersji jednego użytkownika w instalacji „dla wszystkich” (docs/review-faza7.md,
//! ocena luki „tp-update nie podnosi `min_version`”; decyzja autora 10.12.2026 „zawsze
//! dozwolona jest jedna poprzednia wersja”).
//!
//! `versions\` i `current.json` w `%ProgramData%\TeacherPlay` są zapisywalne dla
//! wszystkich użytkowników, a próg z `launcher.json` w Program Files podnosi tylko
//! instalator. Każdy użytkownik ma więc własny próg w miejscu, którego inni nie mogą
//! zapisać: `%LOCALAPPDATA%\TeacherPlay\version-floor.json`
//!
//! ```json
//! {"format":2,"floor":"1.2.0","last":"1.3.0","rollback":"1.2.0"}
//! ```
//!
//! - `last` – wersja, którą ten użytkownik uruchomił ostatnio (potwierdzony start
//!   w launcherze) albo z której zaktualizował program (tp-update).
//! - `floor` – najniższa wersja, którą ten użytkownik może uruchomić
//!   ([`UserFloor::allows`]): **poprzednia zatwierdzona wersja**. Gdy użytkownik
//!   uruchamia wersję wyższą niż `last`, próg rośnie do `last` – wersji, z której nastąpiła
//!   aktualizacja albo aktywacja. Bezpośrednio poprzednia wersja zostaje więc dozwolona
//!   (crash-fallback launchera, „Wróć…”) także długo po udanym starcie nowej, a starsze
//!   są blokowane. Pierwszy zapis (brak `last`) ustawia próg na uruchomioną wersję.
//!   Próg nigdy nie spada: po powrocie do poprzedniej wersji niżej zejść się nie da (ani
//!   kolejnym „Wróć…”, ani podmianą `current.json`).
//! - `rollback` – wersja, do której użytkownik świadomie wrócił przyciskiem „Wróć…”
//!   (PLAN.md §4.3). Nie poszerza progu (cel musi być ≥ `floor`,
//!   [`UserFloor::allow_rollback`]); tp-update traktuje go jak `pinned` tego użytkownika
//!   (brak automatycznej instalacji). Znika, gdy użytkownik uruchomi wersję wyższą niż
//!   `rollback` albo sam zainstaluje nowszą („Zainstaluj”).
//!
//! Format 1 (bez `last`, `floor` = najwyższa uruchomiona wersja, `rollback` jako wyjątek
//! od progu) jest czytany tak: `last = floor`, `floor = min(floor, rollback)`.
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
/// Format pliku zapisywany przez tę wersję.
const FORMAT: u64 = 2;

/// Zawartość pliku progu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserFloor {
    /// Najniższa dozwolona wersja (poprzednia zatwierdzona).
    pub floor: Option<AppVersion>,
    /// Ostatnio uruchomiona wersja (albo ta, z której zaktualizowano).
    pub last: Option<AppVersion>,
    /// Świadomy powrót („Wróć…”) – `pinned` tego użytkownika.
    pub rollback: Option<AppVersion>,
}

impl UserFloor {
    /// Czy ten użytkownik może uruchomić wersję `v` (bez progu z Program Files).
    pub fn allows(&self, v: &AppVersion) -> bool {
        self.floor.as_ref().is_none_or(|f| v >= f)
    }

    /// Użytkownik uruchomił `v` (albo z niej zaktualizował). Wersja wyższa niż `last`
    /// podnosi próg do `last` (jedna poprzednia wersja zostaje dozwolona); pierwszy zapis
    /// ustawia próg na `v`. Wersja wyższa niż `rollback` kończy świadomy powrót. Wersja
    /// poniżej progu (nie powinna wystartować) niczego nie zmienia.
    pub fn record_run(&mut self, v: &AppVersion) {
        if !self.allows(v) {
            return;
        }
        match &self.last {
            Some(last) if v > last => {
                let floor = match &self.floor {
                    Some(f) if f > last => f.clone(),
                    _ => last.clone(),
                };
                self.floor = Some(floor);
            }
            None if self.floor.is_none() => self.floor = Some(v.clone()),
            _ => {}
        }
        self.last = Some(v.clone());
        if self.rollback.as_ref().is_some_and(|r| v > r) {
            self.rollback = None;
        }
    }

    /// „Wróć…” do `target` (świadoma decyzja użytkownika). `false` – `target` jest poniżej
    /// progu (starsza niż poprzednia zatwierdzona wersja), nic nie zmieniono.
    pub fn allow_rollback(&mut self, target: &AppVersion) -> bool {
        if !self.allows(target) {
            return false;
        }
        self.rollback = Some(target.clone());
        true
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
        let format = v.get("format").and_then(Value::as_u64).unwrap_or(1);
        let (mut floor, mut last, rollback) = (get("floor"), get("last"), get("rollback"));
        if format < FORMAT {
            // Format 1: `floor` = najwyższa uruchomiona, `rollback` = wyjątek od progu.
            last = floor.clone();
            if let (Some(f), Some(r)) = (&floor, &rollback) {
                if r < f {
                    floor = Some(r.clone());
                }
            }
        }
        // `last` nigdy poniżej progu.
        if let (Some(f), Some(l)) = (&floor, &last) {
            if l < f {
                last = Some(f.clone());
            }
        }
        UserFloor {
            floor,
            last,
            rollback,
        }
    }

    fn to_json(&self) -> String {
        let mut v = json!({ "format": FORMAT });
        if let Some(f) = &self.floor {
            v["floor"] = json!(f.to_string());
        }
        if let Some(l) = &self.last {
            v["last"] = json!(l.to_string());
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

    fn state(floor: Option<&str>, last: Option<&str>, rollback: Option<&str>) -> UserFloor {
        UserFloor {
            floor: floor.map(v),
            last: last.map(v),
            rollback: rollback.map(v),
        }
    }

    #[test]
    fn pierwszy_start_ustawia_prog_i_nizsze_nic_nie_zmieniaja() {
        let mut f = UserFloor::default();
        assert!(f.allows(&v("0.0.1")));
        f.record_run(&v("1.3.0"));
        assert_eq!(f, state(Some("1.3.0"), Some("1.3.0"), None));
        // Wersja poniżej progu (nie powinna wystartować) – bez zmian.
        f.record_run(&v("1.2.0"));
        assert_eq!(f, state(Some("1.3.0"), Some("1.3.0"), None));
        assert!(!f.allows(&v("1.2.0")));
        assert!(f.allows(&v("1.3.0")) && f.allows(&v("1.4.0")));
    }

    #[test]
    fn jedna_poprzednia_wersja_zawsze_dozwolona() {
        let mut f = UserFloor::default();
        f.record_run(&v("1.0.0")); // A
        f.record_run(&v("1.1.0")); // aktualizacja A→B, udany start B
        assert_eq!(f, state(Some("1.0.0"), Some("1.1.0"), None));
        // Kolejne starty B nie podnoszą progu – A nadal dozwolona.
        f.record_run(&v("1.1.0"));
        assert!(f.allows(&v("1.0.0")));
        // Powrót po awarii do A i jej start – próg bez zmian.
        f.record_run(&v("1.0.0"));
        assert_eq!(f, state(Some("1.0.0"), Some("1.0.0"), None));
        // Aktualizacja do C z A: poprzednia = A.
        f.record_run(&v("1.2.0"));
        assert_eq!(f, state(Some("1.0.0"), Some("1.2.0"), None));
        // Aktualizacja C→D: A zablokowana, C dozwolona, próg nigdy nie spada.
        f.record_run(&v("1.3.0"));
        assert_eq!(f, state(Some("1.2.0"), Some("1.3.0"), None));
        assert!(!f.allows(&v("1.0.0")) && !f.allows(&v("1.1.0")));
        assert!(f.allows(&v("1.2.0")));
    }

    #[test]
    fn swiadomy_powrot_tylko_do_wersji_dozwolonej() {
        let mut f = state(Some("1.2.0"), Some("1.3.0"), None);
        assert!(!f.allow_rollback(&v("1.1.0")));
        assert_eq!(f, state(Some("1.2.0"), Some("1.3.0"), None));
        assert!(f.allow_rollback(&v("1.2.0")) && f.rollback_active());
        // Start wersji z powrotu: próg bez zmian, powrót trwa.
        f.record_run(&v("1.2.0"));
        assert_eq!(f, state(Some("1.2.0"), Some("1.2.0"), Some("1.2.0")));
        // Niżej zejść się nie da.
        assert!(!f.allow_rollback(&v("1.1.0")) && !f.allows(&v("1.1.0")));
        // Start wersji wyższej kończy powrót; poprzednią nadal jest 1.2.0.
        f.record_run(&v("1.3.0"));
        assert_eq!(f, state(Some("1.2.0"), Some("1.3.0"), None));
        // Po powrocie aktualizacja z 1.2.0 do 1.4.0: próg = 1.2.0 (nie 1.3.0).
        f.record_run(&v("1.2.0"));
        f.record_run(&v("1.4.0"));
        assert_eq!(f, state(Some("1.2.0"), Some("1.4.0"), None));
    }

    #[test]
    fn plik_zapis_odczyt_i_uszkodzenie() {
        let t = tempfile::tempdir().unwrap();
        let file = UserFloorFile::new(t.path().join("TeacherPlay").join(USER_FLOOR_FILE));
        assert_eq!(file.load(), UserFloor::default());
        file.record_run(&v("1.2.0")).unwrap();
        file.record_run(&v("1.3.0")).unwrap();
        file.update(|s| assert!(s.allow_rollback(&v("1.2.0"))))
            .unwrap();
        let text: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
        assert_eq!(
            text,
            json!({"format": 2, "floor": "1.2.0", "last": "1.3.0", "rollback": "1.2.0"})
        );
        assert_eq!(
            file.load(),
            state(Some("1.2.0"), Some("1.3.0"), Some("1.2.0"))
        );
        fs::write(file.path(), b"{\"floor\":\"x\"").unwrap();
        assert_eq!(file.load(), UserFloor::default());
        fs::write(file.path(), vec![b' '; 5000]).unwrap();
        assert_eq!(file.load(), UserFloor::default());
        // BOM dopuszczalny.
        fs::write(file.path(), "\u{feff}{\"format\":2,\"floor\":\"2.0.0\"}").unwrap();
        assert_eq!(file.load().floor, Some(v("2.0.0")));
        // `last` poniżej progu (plik zmieniony ręcznie) – podniesione do progu.
        fs::write(
            file.path(),
            r#"{"format":2,"floor":"2.0.0","last":"1.0.0"}"#,
        )
        .unwrap();
        assert_eq!(file.load(), state(Some("2.0.0"), Some("2.0.0"), None));
    }

    #[test]
    fn format_1_jest_czytany_bez_utraty_powrotu() {
        let t = tempfile::tempdir().unwrap();
        let file = UserFloorFile::new(t.path().join(USER_FLOOR_FILE));
        fs::write(file.path(), r#"{"format":1,"floor":"1.3.0"}"#).unwrap();
        assert_eq!(file.load(), state(Some("1.3.0"), Some("1.3.0"), None));
        // Dawny wyjątek „Wróć…” zostaje dozwolony.
        fs::write(
            file.path(),
            r#"{"format":1,"floor":"1.3.0","rollback":"1.2.0"}"#,
        )
        .unwrap();
        assert_eq!(
            file.load(),
            state(Some("1.2.0"), Some("1.3.0"), Some("1.2.0"))
        );
        // Bez pola `format` – jak format 1.
        fs::write(file.path(), r#"{"floor":"1.3.0"}"#).unwrap();
        assert_eq!(file.load().last, Some(v("1.3.0")));
    }
}
