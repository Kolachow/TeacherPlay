//! Błędy aktualizacji i ich rodzaje (dla komunikatów UI).

use std::fmt;
use std::io;

use tp_launcher::store::StoreError;
use tp_launcher::trust::TrustError;
use tp_launcher::AppVersion;

/// Błąd warstwy HTTP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// Adres inny niż `https://` (albo przekierowanie poza HTTPS).
    InsecureUrl(String),
    InvalidUrl(String),
    /// Odpowiedź spoza 2xx; `rate_limited` – limit zapytań GitHub (403/429).
    Status {
        code: u16,
        rate_limited: bool,
    },
    /// Odpowiedź dłuższa niż limit.
    TooLarge {
        limit: u64,
    },
    Timeout,
    Cancelled,
    /// Błąd TLS / certyfikatu serwera (kod WinHTTP).
    Tls(u32),
    /// Brak połączenia, DNS, zerwane połączenie (kod WinHTTP).
    Network(u32),
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HttpError::InsecureUrl(u) => write!(f, "adres bez HTTPS: {u}"),
            HttpError::InvalidUrl(u) => write!(f, "nieprawidłowy adres: {u}"),
            HttpError::Status { code, rate_limited } => {
                write!(f, "HTTP {code}")?;
                if *rate_limited {
                    write!(f, " (limit zapytań)")?;
                }
                Ok(())
            }
            HttpError::TooLarge { limit } => write!(f, "odpowiedź większa niż {limit} B"),
            HttpError::Timeout => write!(f, "przekroczony czas"),
            HttpError::Cancelled => write!(f, "przerwane"),
            HttpError::Tls(c) => write!(f, "błąd TLS (WinHTTP {c})"),
            HttpError::Network(c) => write!(f, "błąd sieci (WinHTTP {c})"),
        }
    }
}

/// Powód, dla którego dostępna wersja nie jest instalowana automatycznie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockReason {
    /// Użytkownik wrócił do poprzedniej wersji (`pinned`, PLAN.md §4.3).
    Pinned,
    /// Instalacja „dla wszystkich”: administrator wyłączył aktualizacje automatyczne
    /// (`tp_launcher::policy`), a ten użytkownik nie może tego zmienić – także ręczna
    /// instalacja jest zablokowana.
    PinnedByAdmin,
    /// Ta wersja nie wystartowała i launcher do niej nie wraca (`failed_versions`).
    FailedBefore,
    /// `current.json` w nowszym formacie – tylko do odczytu.
    StateReadOnly,
}

#[derive(Debug)]
pub enum UpdateError {
    Http(HttpError),
    /// Odpowiedź API GitHub / wydanie niezgodne z oczekiwanym formatem.
    InvalidRelease(String),
    /// `SHA256SUMS` nieprawidłowy albo bez wpisu dla archiwum.
    InvalidManifest(String),
    HashMismatch {
        expected: String,
        actual: String,
    },
    SizeMismatch {
        expected: u64,
        actual: u64,
    },
    TooLarge {
        what: &'static str,
        limit: u64,
    },
    /// Archiwum z niedozwoloną zawartością (ścieżki, dowiązania, DLL…).
    UnsafeArchive(String),
    /// Podpis Authenticode nie spełnia wymogu.
    Signature(TrustError),
    /// Wersja zapisana w podpisanym programie (zasób wersji) ≠ wersja wydania.
    VersionMismatch {
        expected: AppVersion,
        found: Option<String>,
    },
    /// Podpisu bieżącego programu/launchera (wzorca wydawcy) nie da się sprawdzić.
    ReferenceUnverifiable(String),
    /// Wersja nie jest nowsza od zainstalowanej (obniżenie / powtórzenie).
    NotNewer {
        candidate: AppVersion,
        current: AppVersion,
    },
    Blocked(BlockReason),
    /// Inny proces właśnie aktualizuje.
    Busy,
    Cancelled,
    /// Odmowa z `before_activate` (np. nieudany snapshot bazy).
    Hook(String),
    /// Program nie został uruchomiony przez launcher – brak `versions\`.
    NotManaged,
    State(StoreError),
    Io(io::Error),
}

/// Rodzaj błędu – do wyboru komunikatu w UI (klucz Fluent) i decyzji o ponowieniu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// Brak sieci, DNS, TLS, zerwane połączenie – ponowić przy następnym starcie.
    Network,
    Timeout,
    /// Limit zapytań GitHub.
    RateLimited,
    /// Odpowiedź serwera spoza 2xx.
    Server,
    /// Zły skrót, rozmiar, manifest, archiwum, format wydania.
    Integrity,
    /// Podpis, wydawca, wersja w podpisanym programie.
    Signature,
    /// Wersja nie jest nowsza.
    NotNewer,
    Blocked,
    Busy,
    Cancelled,
    /// Dysk, uprawnienia, `current.json`.
    Disk,
    /// Odmowa programu przed przełączeniem (`before_activate`).
    Hook,
    NotManaged,
    /// Błąd programu (panika w wątku aktualizacji).
    Internal,
}

impl UpdateError {
    pub fn kind(&self) -> ErrorKind {
        match self {
            UpdateError::Http(h) => match h {
                HttpError::Timeout => ErrorKind::Timeout,
                HttpError::Cancelled => ErrorKind::Cancelled,
                HttpError::Status {
                    rate_limited: true, ..
                } => ErrorKind::RateLimited,
                HttpError::Status { .. } => ErrorKind::Server,
                HttpError::TooLarge { .. } => ErrorKind::Integrity,
                HttpError::InsecureUrl(_)
                | HttpError::InvalidUrl(_)
                | HttpError::Tls(_)
                | HttpError::Network(_) => ErrorKind::Network,
            },
            UpdateError::InvalidRelease(_)
            | UpdateError::InvalidManifest(_)
            | UpdateError::HashMismatch { .. }
            | UpdateError::SizeMismatch { .. }
            | UpdateError::TooLarge { .. }
            | UpdateError::UnsafeArchive(_) => ErrorKind::Integrity,
            UpdateError::Signature(_)
            | UpdateError::VersionMismatch { .. }
            | UpdateError::ReferenceUnverifiable(_) => ErrorKind::Signature,
            UpdateError::NotNewer { .. } => ErrorKind::NotNewer,
            UpdateError::Blocked(_) => ErrorKind::Blocked,
            UpdateError::Busy => ErrorKind::Busy,
            UpdateError::Cancelled => ErrorKind::Cancelled,
            UpdateError::Hook(_) => ErrorKind::Hook,
            UpdateError::NotManaged => ErrorKind::NotManaged,
            UpdateError::State(_) | UpdateError::Io(_) => ErrorKind::Disk,
        }
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateError::Http(e) => write!(f, "{e}"),
            UpdateError::InvalidRelease(m) => write!(f, "nieprawidłowe wydanie: {m}"),
            UpdateError::InvalidManifest(m) => write!(f, "nieprawidłowy SHA256SUMS: {m}"),
            UpdateError::HashMismatch { expected, actual } => {
                write!(f, "zły skrót SHA-256: oczekiwano {expected}, jest {actual}")
            }
            UpdateError::SizeMismatch { expected, actual } => {
                write!(f, "zły rozmiar: oczekiwano {expected} B, jest {actual} B")
            }
            UpdateError::TooLarge { what, limit } => write!(f, "{what} większe niż {limit} B"),
            UpdateError::UnsafeArchive(m) => write!(f, "niedozwolone archiwum: {m}"),
            UpdateError::Signature(e) => write!(f, "podpis: {e}"),
            UpdateError::VersionMismatch { expected, found } => {
                write!(f, "wersja w programie {found:?} ≠ {expected}")
            }
            UpdateError::ReferenceUnverifiable(m) => {
                write!(f, "nie da się sprawdzić podpisu bieżącego programu: {m}")
            }
            UpdateError::NotNewer { candidate, current } => {
                write!(f, "wersja {candidate} nie jest nowsza niż {current}")
            }
            UpdateError::Blocked(r) => write!(f, "aktualizacja wstrzymana: {r:?}"),
            UpdateError::Busy => write!(f, "inna aktualizacja w toku"),
            UpdateError::Cancelled => write!(f, "przerwane"),
            UpdateError::Hook(m) => write!(f, "przerwane przed przełączeniem: {m}"),
            UpdateError::NotManaged => write!(f, "program nie działa z instalacji launchera"),
            UpdateError::State(e) => write!(f, "{e}"),
            UpdateError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<io::Error> for UpdateError {
    fn from(e: io::Error) -> Self {
        UpdateError::Io(e)
    }
}

impl From<HttpError> for UpdateError {
    fn from(e: HttpError) -> Self {
        match e {
            HttpError::Cancelled => UpdateError::Cancelled,
            other => UpdateError::Http(other),
        }
    }
}

impl From<StoreError> for UpdateError {
    fn from(e: StoreError) -> Self {
        UpdateError::State(e)
    }
}

impl From<TrustError> for UpdateError {
    fn from(e: TrustError) -> Self {
        UpdateError::Signature(e)
    }
}
