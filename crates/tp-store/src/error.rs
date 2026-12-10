//! Błędy warstwy danych.

use std::path::PathBuf;

/// Błąd tp-store.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("błąd bazy danych: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("błąd wejścia/wyjścia ({path}): {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Baza pochodzi z nowszej wersji programu (np. po powrocie do poprzedniej wersji).
    /// Program nie może jej bezpiecznie otworzyć; trzeba przywrócić kopię z `snapshots\`.
    #[error("schemat bazy {found} jest nowszy niż obsługiwany {supported}")]
    SchemaTooNew { found: u32, supported: u32 },

    /// Baza jest otwarta przez inny proces (np. druga kopia programu) – przywrócenie kopii
    /// nie jest możliwe; nic nie zostało zmienione.
    #[error("baza danych jest używana przez inny proces")]
    DatabaseInUse,

    /// Plik wideo – obsługiwane są tylko pliki dźwiękowe.
    #[error("obsługiwane są tylko pliki dźwiękowe")]
    VideoNotSupported,

    /// Nieznane rozszerzenie pliku.
    #[error("nieobsługiwany format pliku: {0:?}")]
    UnsupportedFormat(String),

    /// Nagranie jest użyte w playliście i nie może zostać usunięte z biblioteki.
    #[error("nagranie jest użyte w playliście")]
    MediaInUse,

    /// Nie ma nagrania o podanym identyfikatorze.
    #[error("nie znaleziono nagrania")]
    MediaNotFound,

    /// Nie ma wiersza, którego dotyczy komenda (playlista, pozycja albo znacznik).
    #[error("nie znaleziono: {what} {id}")]
    NotFound { what: &'static str, id: i64 },

    /// Komenda zmienia dane innej playlisty niż ta, w której historii jest zapisywana.
    #[error("komenda dotyczy innej playlisty")]
    WrongPlaylist,

    /// Stan bazy nie zgadza się z zapisem historii (dane zmienione poza komendami) –
    /// cofnięcie/ponowienie nie zostało wykonane, stan jest bez zmian.
    #[error("historia nie pasuje do danych: {0}")]
    HistoryMismatch(String),

    /// Nazwa playlisty jest pusta albo za długa.
    #[error("nieprawidłowa nazwa playlisty")]
    InvalidName,

    /// Plik `.tpplaylist` jest uszkodzony albo ma nieprawidłową zawartość.
    #[error("nieprawidłowy plik playlisty: {0}")]
    InvalidPlaylistFile(String),

    /// Plik `.tpplaylist` pochodzi z nowszej wersji programu.
    #[error("format playlisty {found} jest nowszy niż obsługiwany {supported}")]
    PlaylistFileTooNew { found: u32, supported: u32 },

    /// Plik `.tpplaylist` przekracza limit rozmiaru lub liczby elementów (ochrona przed
    /// złośliwymi plikami).
    #[error("plik playlisty przekracza limit: {0}")]
    PlaylistFileTooLarge(&'static str),

    /// Nieprawidłowa część linii szczegółowej (pusty zakres, przerwa ponad limit).
    #[error("nieprawidłowa część linii szczegółowej: {0}")]
    InvalidDetailItem(&'static str),

    /// Przekroczony limit linii szczegółowej (liczba części albo zapisanych list).
    #[error("przekroczony limit: {0}")]
    DetailLimit(&'static str),

    /// Wartość w bazie nie pasuje do oczekiwanego typu (uszkodzona lub ręcznie zmieniona baza).
    #[error("nieprawidłowe dane w bazie: {0}")]
    InvalidData(String),
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Wynik operacji tp-store.
pub type Result<T, E = Error> = std::result::Result<T, E>;
