//! Katalog stanu instalacji: `current.json`, blokada i `versions\`.
//!
//! ```text
//! <katalog stanu>\            per-user: katalog instalacji; dla wszystkich: %ProgramData%\TeacherPlay
//! ├─ current.json             stan (atomowy zapis, patrz `state`)
//! ├─ current.lock             blokada między procesami (pusty plik, nigdy nie jest usuwany)
//! ├─ current.json.corrupt     ostatni uszkodzony plik (zachowany do diagnozy)
//! └─ versions\<wersja>\teacherplay-app.exe
//! ```
//!
//! Każda zmiana stanu to odczyt–zmiana–zapis pod blokadą ([`StateStore::update`]), więc
//! launcher, program i tp-update mogą działać jednocześnie bez gubienia zmian. Odczyt bez
//! blokady ([`StateStore::read`]) jest bezpieczny, bo zapis jest atomowy.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::fsutil;
use crate::state::{CurrentState, ParseError, StateIssue};
use crate::version::AppVersion;

pub const STATE_FILE: &str = "current.json";
pub const LOCK_FILE: &str = "current.lock";
pub const CORRUPT_FILE: &str = "current.json.corrupt";
pub const VERSIONS_DIR: &str = "versions";
/// Plik programu w `versions\<wersja>\`.
pub const APP_EXE: &str = "teacherplay-app.exe";
/// Większy `current.json` jest uznawany za uszkodzony.
pub const MAX_STATE_BYTES: u64 = 256 * 1024;
/// Domyślny czas czekania na blokadę.
pub const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// Błąd odczytu/zapisu stanu.
#[derive(Debug)]
pub enum StoreError {
    /// Brak `current.json`.
    Missing,
    /// Plik uszkodzony.
    Corrupt(String),
    /// Plik zapisany przez nowszy program – nie wolno go nadpisać.
    NewerFormat(u32),
    /// Brak `current.json` i żadnej wersji w `versions\`.
    NoVersionInstalled,
    /// Inny proces trzyma blokadę dłużej niż limit.
    LockTimeout,
    Io(io::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Missing => write!(f, "brak pliku {STATE_FILE}"),
            StoreError::Corrupt(m) => write!(f, "uszkodzony {STATE_FILE}: {m}"),
            StoreError::NewerFormat(v) => {
                write!(
                    f,
                    "{STATE_FILE} w nowszym formacie ({v}) – tylko do odczytu"
                )
            }
            StoreError::NoVersionInstalled => write!(f, "brak zainstalowanej wersji programu"),
            StoreError::LockTimeout => write!(f, "{LOCK_FILE} jest zajęty przez inny proces"),
            StoreError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

/// Odczytany stan.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub state: CurrentState,
    pub issues: Vec<StateIssue>,
}

/// Dlaczego stan został odbudowany.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryCause {
    Missing,
    Corrupt,
}

/// Stan po [`StateStore::load_or_recover`].
#[derive(Clone, Debug)]
pub struct Recovered {
    pub state: CurrentState,
    pub issues: Vec<StateIssue>,
    /// `Some` = plik był odbudowany ze skanu `versions\` (i zapisany).
    pub cause: Option<RecoveryCause>,
}

/// Wyłączna blokada `current.lock` (zwalniana przy `drop`).
#[derive(Debug)]
pub struct StateLock {
    _file: File,
}

/// Dostęp do katalogu stanu.
#[derive(Clone, Debug)]
pub struct StateStore {
    dir: PathBuf,
    lock_timeout: Duration,
}

impl StateStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        StateStore {
            dir: dir.into(),
            lock_timeout: DEFAULT_LOCK_TIMEOUT,
        }
    }

    pub fn with_lock_timeout(mut self, timeout: Duration) -> Self {
        self.lock_timeout = timeout;
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn state_path(&self) -> PathBuf {
        self.dir.join(STATE_FILE)
    }

    pub fn versions_dir(&self) -> PathBuf {
        self.dir.join(VERSIONS_DIR)
    }

    pub fn version_dir(&self, v: &AppVersion) -> PathBuf {
        self.versions_dir().join(v.dir_name())
    }

    pub fn app_exe(&self, v: &AppVersion) -> PathBuf {
        self.version_dir(v).join(APP_EXE)
    }

    /// Wersja jest zainstalowana, gdy istnieje plik `versions\<wersja>\teacherplay-app.exe`.
    pub fn is_installed(&self, v: &AppVersion) -> bool {
        self.app_exe(v).is_file()
    }

    /// Zainstalowane wersje (katalogi o poprawnej nazwie z plikiem programu), od najnowszej.
    /// Katalogi `<wersja>.tmp` i inne nazwy są pomijane.
    pub fn installed_versions(&self) -> Vec<AppVersion> {
        let Ok(entries) = fs::read_dir(self.versions_dir()) else {
            return Vec::new();
        };
        let mut out: Vec<AppVersion> = entries
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter_map(|e| e.file_name().to_str()?.parse::<AppVersion>().ok())
            .filter(|v| self.is_installed(v))
            .collect();
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }

    /// Odczyt bez blokady. Plik w nowszym formacie jest zwracany (`state.format`), ale
    /// [`Self::write`] go nie nadpisze.
    pub fn read(&self) -> Result<Loaded, StoreError> {
        let file = match File::open(self.state_path()) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(StoreError::Missing),
            Err(e) => return Err(e.into()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_STATE_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_STATE_BYTES {
            return Err(StoreError::Corrupt("plik jest za duży".into()));
        }
        match CurrentState::from_json(&bytes) {
            Ok((state, issues)) => Ok(Loaded { state, issues }),
            Err(ParseError::Corrupt(m)) => Err(StoreError::Corrupt(m)),
        }
    }

    /// Blokada międzyprocesowa (czeka najwyżej `lock_timeout`).
    pub fn lock(&self) -> Result<StateLock, StoreError> {
        let path = self.dir.join(LOCK_FILE);
        let file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
        {
            Ok(f) => f,
            // Plik założył inny użytkownik bez prawa zapisu dla nas – blokada działa też
            // na uchwycie tylko do odczytu.
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => File::open(&path)?,
            Err(e) => return Err(e.into()),
        };
        let deadline = Instant::now() + self.lock_timeout;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(StateLock { _file: file }),
                Err(fs::TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return Err(StoreError::LockTimeout);
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(fs::TryLockError::Error(e)) => return Err(e.into()),
            }
        }
    }

    /// Zapis atomowy pod blokadą. Odmawia nadpisania pliku w nowszym formacie.
    pub fn write(&self, _lock: &StateLock, state: &CurrentState) -> Result<(), StoreError> {
        if state.is_newer_format() {
            return Err(StoreError::NewerFormat(state.format));
        }
        fsutil::remove_stale_temps(&self.state_path());
        let mut out = state.clone();
        out.updated_at_ms = now_ms();
        fsutil::atomic_write(&self.state_path(), &out.to_json())?;
        Ok(())
    }

    /// Odczyt pod blokadą; brak albo uszkodzony plik → odbudowa ze skanu `versions\`
    /// i zapis (uszkodzony plik zostaje jako `current.json.corrupt`). Plik w nowszym
    /// formacie jest zwracany bez zmian (do odczytu).
    pub fn load_or_recover(&self, lock: &StateLock) -> Result<Recovered, StoreError> {
        let cause = match self.read() {
            Ok(l) => {
                return Ok(Recovered {
                    state: l.state,
                    issues: l.issues,
                    cause: None,
                })
            }
            Err(StoreError::Missing) => RecoveryCause::Missing,
            Err(StoreError::Corrupt(_)) => RecoveryCause::Corrupt,
            Err(e) => return Err(e),
        };
        let state = CurrentState::rebuilt_from(&self.installed_versions())
            .ok_or(StoreError::NoVersionInstalled)?;
        if cause == RecoveryCause::Corrupt {
            // Zachowanie do diagnozy (zastępuje wcześniejszą kopię); nieudane – trudno.
            let _ = fsutil::replace_file(&self.state_path(), &self.dir.join(CORRUPT_FILE));
        }
        self.write(lock, &state)?;
        Ok(Recovered {
            state,
            issues: Vec::new(),
            cause: Some(cause),
        })
    }

    /// Odczyt–zmiana–zapis pod blokadą (z odbudową jak w [`Self::load_or_recover`]).
    /// Zapisuje tylko, gdy `f` coś zmieniło. Dla tp-update (`activate`), programu
    /// (`confirm`, `acknowledge_fallback`, `roll_back_to_previous`) i launchera.
    pub fn update<R>(&self, f: impl FnOnce(&mut CurrentState) -> R) -> Result<R, StoreError> {
        let lock = self.lock()?;
        let rec = self.load_or_recover(&lock)?;
        if rec.state.is_newer_format() {
            return Err(StoreError::NewerFormat(rec.state.format));
        }
        let mut state = rec.state.clone();
        let r = f(&mut state);
        if state != rec.state {
            self.write(&lock, &state)?;
        }
        Ok(r)
    }
}

/// Czas w ms od epoki Unix (pola `*_at_ms`).
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    fn install(store: &StateStore, ver: &str) {
        let d = store.versions_dir().join(ver);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(APP_EXE), b"MZ").unwrap();
    }

    fn setup() -> (tempfile::TempDir, StateStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = StateStore::new(dir.path()).with_lock_timeout(Duration::from_millis(300));
        (dir, store)
    }

    /// D4 (docs/review-faza7.md): instalator blokuje current.lock przez
    /// `LockFile(h, 0, 0, MAXDWORD, MAXDWORD)` (installer/include/state.iss). Ta blokada
    /// musi wykluczać się z [`StateStore::lock`] w obie strony.
    #[cfg(windows)]
    #[test]
    fn blokada_instalatora_wyklucza_launcher() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{LockFile, UnlockFile};
        let (_d, store) = setup();
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(store.dir.join(LOCK_FILE))
            .unwrap();
        let h = f.as_raw_handle();
        // SAFETY: ważny uchwyt pliku `f`.
        assert_ne!(unsafe { LockFile(h, 0, 0, u32::MAX, u32::MAX) }, 0);
        assert!(matches!(store.lock(), Err(StoreError::LockTimeout)));
        // SAFETY: jw.
        assert_ne!(unsafe { UnlockFile(h, 0, 0, u32::MAX, u32::MAX) }, 0);
        let held = store.lock().unwrap();
        // SAFETY: jw.
        assert_eq!(unsafe { LockFile(h, 0, 0, u32::MAX, u32::MAX) }, 0);
        drop(held);
    }

    #[test]
    fn skan_wersji_pomija_smieci() {
        let (_d, store) = setup();
        install(&store, "1.0.0");
        install(&store, "1.2.0");
        install(&store, "1.10.0");
        fs::create_dir_all(store.versions_dir().join("1.3.0")).unwrap(); // bez exe
        fs::create_dir_all(store.versions_dir().join("1.4.0.tmp")).unwrap();
        fs::create_dir_all(store.versions_dir().join("..")).ok();
        fs::write(store.versions_dir().join("2.0.0"), b"plik, nie katalog").unwrap();
        assert_eq!(
            store.installed_versions(),
            vec![v("1.10.0"), v("1.2.0"), v("1.0.0")]
        );
    }

    #[test]
    fn brak_pliku_odbudowa() {
        let (_d, store) = setup();
        install(&store, "1.0.0");
        install(&store, "1.1.0");
        assert!(matches!(store.read(), Err(StoreError::Missing)));
        let lock = store.lock().unwrap();
        let rec = store.load_or_recover(&lock).unwrap();
        assert_eq!(rec.cause, Some(RecoveryCause::Missing));
        assert_eq!(rec.state.active, v("1.1.0"));
        assert_eq!(rec.state.previous, Some(v("1.0.0")));
        drop(lock);
        let back = store.read().unwrap().state;
        assert_eq!(back.active, v("1.1.0"));
        assert!(back.updated_at_ms > 0);
    }

    #[test]
    fn uszkodzony_plik_zachowany_i_odbudowany() {
        let (_d, store) = setup();
        install(&store, "1.0.0");
        fs::write(store.state_path(), b"{\"active\": \"1.0").unwrap();
        let lock = store.lock().unwrap();
        let rec = store.load_or_recover(&lock).unwrap();
        assert_eq!(rec.cause, Some(RecoveryCause::Corrupt));
        assert_eq!(
            fs::read(store.dir().join(CORRUPT_FILE)).unwrap(),
            b"{\"active\": \"1.0"
        );
        assert_eq!(store.read().unwrap().state.active, v("1.0.0"));
    }

    #[test]
    fn bez_wersji_plik_nie_jest_ruszany() {
        let (_d, store) = setup();
        fs::write(store.state_path(), b"zepsute").unwrap();
        let lock = store.lock().unwrap();
        assert!(matches!(
            store.load_or_recover(&lock),
            Err(StoreError::NoVersionInstalled)
        ));
        assert_eq!(fs::read(store.state_path()).unwrap(), b"zepsute");
        assert!(!store.dir().join(CORRUPT_FILE).exists());
    }

    #[test]
    fn za_duzy_plik_jest_uszkodzony() {
        let (_d, store) = setup();
        let mut big = br#"{"active":"1.0.0","x":""#.to_vec();
        big.extend(std::iter::repeat_n(b'a', MAX_STATE_BYTES as usize));
        big.extend(b"\"}");
        fs::write(store.state_path(), big).unwrap();
        assert!(matches!(store.read(), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn nowszy_format_tylko_do_odczytu() {
        let (_d, store) = setup();
        install(&store, "1.0.0");
        let text = br#"{"format":9,"active":"1.0.0"}"#;
        fs::write(store.state_path(), text).unwrap();
        assert_eq!(store.read().unwrap().state.format, 9);
        assert!(matches!(
            store.update(|s| s.pinned = true),
            Err(StoreError::NewerFormat(9))
        ));
        assert_eq!(fs::read(store.state_path()).unwrap(), text);
    }

    #[test]
    fn update_bez_zmian_nie_zapisuje() {
        let (_d, store) = setup();
        install(&store, "1.0.0");
        store.update(|_| ()).unwrap(); // odbudowa zapisuje
        let before = fs::read(store.state_path()).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        store.update(|s| s.is_failed(&v("1.0.0"))).unwrap();
        assert_eq!(fs::read(store.state_path()).unwrap(), before);
    }

    #[test]
    fn blokada_wyklucza_drugi_proces() {
        let (_d, store) = setup();
        install(&store, "1.0.0");
        let held = store.lock().unwrap();
        assert!(matches!(store.lock(), Err(StoreError::LockTimeout)));
        assert!(matches!(store.update(|_| ()), Err(StoreError::LockTimeout)));
        drop(held);
        assert!(store.lock().is_ok());
    }

    #[test]
    fn rownolegle_zmiany_nie_gina() {
        let (_d, store) = setup();
        install(&store, "1.0.0");
        let store = Arc::new(store.with_lock_timeout(Duration::from_secs(20)));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let store = Arc::clone(&store);
                std::thread::spawn(move || {
                    for _ in 0..10 {
                        store
                            .update(|s| {
                                let n = s.extra.get("n").and_then(|v| v.as_u64()).unwrap_or(0);
                                s.extra.insert("n".into(), (n + 1).into());
                            })
                            .unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(store.read().unwrap().state.extra["n"], 80);
        // Żadnych plików tymczasowych.
        let names: Vec<_> = fs::read_dir(store.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(
            names.iter().all(|n| !n.contains(fsutil::TMP_MARKER)),
            "{names:?}"
        );
    }
}
