//! Zasady komputera w instalacji „dla wszystkich” (decyzja autora 10.12.2026): tryb
//! „pinned” (bez automatycznych aktualizacji) zmienia tylko administrator i dotyczy
//! wszystkich użytkowników.
//!
//! `current.json` leży w `%ProgramData%\TeacherPlay` i może go zmienić każdy
//! użytkownik, więc jego pole `pinned` jest w tym trybie pomijane. Ustawienie
//! komputera leży obok launchera, w katalogu zapisywalnym tylko dla administratorów
//! (Program Files): `<katalog launchera>\policy.json` = `{"pinned":true}`. Brak pliku =
//! aktualizacje automatyczne. Plik pisze program uruchomiony z uprawnieniami
//! administratora (Ustawienia → Aktualizacje), usuwa go deinstalator.
//! W instalacji „tylko dla mnie” nic się nie zmienia (`pinned` z `current.json`).

use std::fs::{self, OpenOptions};
use std::io;
use std::path::PathBuf;

use crate::fsutil;

/// Nazwa pliku zasad w katalogu launchera.
pub const POLICY_FILE: &str = "policy.json";
const MAX_BYTES: u64 = 4096;

/// Zasady komputera (katalog launchera).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachinePolicy {
    dir: PathBuf,
}

impl MachinePolicy {
    pub fn new(launcher_dir: impl Into<PathBuf>) -> Self {
        MachinePolicy {
            dir: launcher_dir.into(),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(POLICY_FILE)
    }

    /// `pinned` komputera; brak albo uszkodzony plik – `false`.
    pub fn pinned(&self) -> bool {
        let path = self.path();
        match fs::metadata(&path) {
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES => {}
            _ => return false,
        }
        let Ok(bytes) = fs::read(&path) else {
            return false;
        };
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        serde_json::from_slice::<serde_json::Value>(bytes)
            .ok()
            .and_then(|v| v.get("pinned")?.as_bool())
            .unwrap_or(false)
    }

    /// Czy ten proces może zmienić zasady (zapis w katalogu launchera – w Program Files
    /// tylko administrator z podniesionymi uprawnieniami). Sprawdzane próbą utworzenia
    /// i usunięcia pliku tymczasowego.
    pub fn can_change(&self) -> bool {
        let probe = fsutil::temp_path_for(&self.path());
        match OpenOptions::new().write(true).create_new(true).open(&probe) {
            Ok(f) => {
                drop(f);
                let _ = fs::remove_file(&probe);
                true
            }
            Err(_) => false,
        }
    }

    /// Zapis `pinned` (atomowo). Błąd dostępu – zwykły użytkownik.
    pub fn set_pinned(&self, pinned: bool) -> io::Result<()> {
        fsutil::atomic_write(
            &self.path(),
            serde_json::json!({ "pinned": pinned })
                .to_string()
                .as_bytes(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odczyt_i_zapis() {
        let t = tempfile::tempdir().unwrap();
        let p = MachinePolicy::new(t.path());
        assert!(!p.pinned());
        assert!(p.can_change());
        // Sprawdzenie zapisu nie zostawia plików.
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 0);
        p.set_pinned(true).unwrap();
        assert!(p.pinned());
        p.set_pinned(false).unwrap();
        assert!(!p.pinned());
        fs::write(p.path(), b"{\"pinned\":\"tak\"}").unwrap();
        assert!(!p.pinned());
        fs::write(p.path(), "\u{feff}{\"pinned\":true}").unwrap();
        assert!(p.pinned());
    }

    #[test]
    fn brak_katalogu_to_brak_prawa_zapisu() {
        let t = tempfile::tempdir().unwrap();
        let p = MachinePolicy::new(t.path().join("brak"));
        assert!(!p.can_change());
        assert!(!p.pinned());
    }
}
