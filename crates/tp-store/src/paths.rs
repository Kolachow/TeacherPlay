//! Układ katalogu danych użytkownika (PLAN.md §3.3).
//!
//! ```text
//! <root>\
//! ├─ teacherplay.db            # SQLite (WAL)
//! ├─ library\<sha256>.<ext>    # skopiowane pliki audio
//! ├─ cache\<sha256>.peaks      # cache widma/RMS (można odtworzyć)
//! ├─ snapshots\<wersja>\       # kopia bazy przed migracją
//! └─ logs\
//! ```

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// Nazwa katalogu programu w `%APPDATA%`.
pub const APP_DIR_NAME: &str = "TeacherPlay";
/// Nazwa pliku bazy.
pub const DB_FILE_NAME: &str = "teacherplay.db";

/// Katalog danych programu. Testy podają własny katalog tymczasowy przez [`DataDir::new`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    /// Katalog danych w podanym miejscu.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Domyślne miejsce: `%APPDATA%\TeacherPlay`. `None`, gdy zmienna `APPDATA` nie istnieje.
    pub fn default_location() -> Option<Self> {
        let appdata = std::env::var_os("APPDATA")?;
        Some(Self::new(PathBuf::from(appdata).join(APP_DIR_NAME)))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn db_path(&self) -> PathBuf {
        self.root.join(DB_FILE_NAME)
    }

    pub fn library_dir(&self) -> PathBuf {
        self.root.join("library")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub fn snapshots_dir(&self) -> PathBuf {
        self.root.join("snapshots")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// Tworzy wszystkie podkatalogi (bez błędu, jeśli już istnieją).
    pub fn ensure(&self) -> Result<()> {
        for dir in [
            self.root.clone(),
            self.library_dir(),
            self.cache_dir(),
            self.snapshots_dir(),
            self.logs_dir(),
        ] {
            std::fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uklad_katalogow() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        data.ensure().unwrap();
        assert!(data.library_dir().is_dir());
        assert!(data.cache_dir().is_dir());
        assert!(data.snapshots_dir().is_dir());
        assert!(data.logs_dir().is_dir());
        assert_eq!(data.db_path(), dir.path().join("teacherplay.db"));
        // Drugie wywołanie nie zgłasza błędu.
        data.ensure().unwrap();
    }

    #[test]
    fn domyslne_miejsce_konczy_sie_nazwa_programu() {
        if let Some(d) = DataDir::default_location() {
            assert!(d.root().ends_with(APP_DIR_NAME));
        }
    }
}
