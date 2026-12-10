//! Ustawienia programu w tabeli `settings` (klucz → tekst).
//!
//! Klucze zapisuje warstwa wyżej (tp-app); nieznane klucze (np. z nowszej wersji) nie są
//! ruszane.

use rusqlite::OptionalExtension;

use crate::db::Store;
use crate::error::Result;

impl Store {
    /// Wartość ustawienia (`None` – brak wpisu).
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Zapisuje (albo zastępuje) ustawienie.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Usuwa ustawienie; zwraca, czy istniało.
    pub fn remove_setting(&self, key: &str) -> Result<bool> {
        Ok(self
            .conn()
            .execute("DELETE FROM settings WHERE key = ?1", [key])?
            > 0)
    }
}

#[cfg(test)]
mod tests {
    use crate::{DataDir, Store};

    #[test]
    fn zapis_odczyt_usuniecie() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(DataDir::new(dir.path())).unwrap();
        assert_eq!(store.setting("a.b").unwrap(), None);
        store.set_setting("a.b", "1").unwrap();
        store.set_setting("a.b", "2").unwrap();
        assert_eq!(store.setting("a.b").unwrap().as_deref(), Some("2"));
        assert!(store.remove_setting("a.b").unwrap());
        assert!(!store.remove_setting("a.b").unwrap());
        assert_eq!(store.setting("a.b").unwrap(), None);
    }
}
