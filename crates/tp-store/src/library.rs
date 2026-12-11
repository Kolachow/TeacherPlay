//! Biblioteka nagrań: pliki audio kopiowane do `library\<sha256>.<ext>`, deduplikacja po
//! hashu SHA-256 treści, wpis w tabeli `media`.

use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension, Row, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};

use crate::db::{now_ms, Store};
use crate::error::{Error, Result};

/// Rozszerzenia plików wideo – zgodne z `tp_audio::AudioFormat` (komunikat „tylko dźwięk”).
const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "avi", "mkv", "webm", "wmv", "mpg", "mpeg", "flv", "3gp", "3g2", "ts",
    "mts", "m2ts", "asf", "ogv", "vob",
];

/// Format nagrania rozpoznany po rozszerzeniu (te same warianty co `tp_audio::AudioFormat`;
/// tp-store nie zależy od tp-audio).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioKind {
    Mp3,
    Wav,
    Ogg,
    Flac,
    M4a,
    Aac,
    Wma,
}

impl AudioKind {
    /// Rozpoznaje format po rozszerzeniu (bez kropki, bez rozróżniania wielkości liter).
    pub fn from_extension(ext: &str) -> Result<Self> {
        let ext = ext.trim_start_matches('.').to_ascii_lowercase();
        Ok(match ext.as_str() {
            "mp3" => Self::Mp3,
            "wav" | "wave" => Self::Wav,
            "ogg" | "oga" => Self::Ogg,
            "flac" => Self::Flac,
            "m4a" => Self::M4a,
            "aac" => Self::Aac,
            "wma" => Self::Wma,
            e if VIDEO_EXTENSIONS.contains(&e) => return Err(Error::VideoNotSupported),
            _ => return Err(Error::UnsupportedFormat(ext)),
        })
    }

    /// Rozpoznaje format po rozszerzeniu ścieżki.
    pub fn from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::from_extension(&ext)
    }

    /// Kanoniczne rozszerzenie pliku w bibliotece (kolumna `media.ext`).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
            Self::M4a => "m4a",
            Self::Aac => "aac",
            Self::Wma => "wma",
        }
    }
}

/// Identyfikator wiersza tabeli `media`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct MediaId(pub i64);

/// Parametry nagrania znane dopiero po analizie pliku (tp-audio).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Wiersz tabeli `media`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaRecord {
    pub id: MediaId,
    /// SHA-256 treści pliku, 64 małe znaki szesnastkowe.
    pub sha256: String,
    pub kind: AudioKind,
    /// Nazwa pliku przy pierwszym imporcie (z rozszerzeniem), do wyświetlania.
    pub original_name: String,
    pub size_bytes: u64,
    /// `None`, dopóki program nie wywoła [`Store::set_media_info`].
    pub info: Option<MediaInfo>,
    /// Czas dodania, ms uniksowe.
    pub added_at: i64,
}

impl MediaRecord {
    /// Nazwa pliku w bibliotece: `<sha256>.<ext>`.
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.sha256, self.kind.extension())
    }
}

/// Wynik importu pliku.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportOutcome {
    pub media: MediaRecord,
    /// `true`, gdy nagranie o tej treści już było w bibliotece (nic nie skopiowano do bazy).
    pub already_present: bool,
}

const MEDIA_COLUMNS: &str =
    "id, sha256, ext, original_name, size_bytes, duration_ms, sample_rate, channels, added_at";

fn media_from_row(row: &Row<'_>) -> rusqlite::Result<MediaRecord> {
    let ext: String = row.get(2)?;
    let kind = AudioKind::from_extension(&ext).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let size: i64 = row.get(4)?;
    let duration: Option<i64> = row.get(5)?;
    let rate: Option<i64> = row.get(6)?;
    let channels: Option<i64> = row.get(7)?;
    let info = match (duration, rate, channels) {
        (Some(d), Some(r), Some(c)) => Some(MediaInfo {
            duration_ms: u64::try_from(d).unwrap_or(0),
            sample_rate: u32::try_from(r).unwrap_or(0),
            channels: u16::try_from(c).unwrap_or(0),
        }),
        _ => None,
    };
    Ok(MediaRecord {
        id: MediaId(row.get(0)?),
        sha256: row.get(1)?,
        kind,
        original_name: row.get(3)?,
        size_bytes: u64::try_from(size).unwrap_or(0),
        info,
        added_at: row.get(8)?,
    })
}

/// SHA-256 treści pliku (64 małe znaki szesnastkowe), czytane strumieniowo.
pub fn hash_file(path: &Path) -> Result<String> {
    let file = File::open(path).map_err(|e| Error::io(path, e))?;
    let mut hasher = Sha256::new();
    copy_hashing(&mut BufReader::new(file), &mut std::io::sink(), &mut hasher)
        .map_err(|e| Error::io(path, e))?;
    Ok(to_hex(&hasher.finalize()))
}

/// Kopiuje `src` do `dst`, licząc jednocześnie hash. Zwraca liczbę bajtów.
fn copy_hashing(
    src: &mut impl Read,
    dst: &mut impl Write,
    hasher: &mut Sha256,
) -> std::io::Result<u64> {
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buf[..n]);
        dst.write_all(&buf[..n])?;
        total += n as u64;
    }
    Ok(total)
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Plik tymczasowy w katalogu biblioteki, usuwany przy porzuceniu (o ile nie został
/// przeniesiony pod docelową nazwę).
struct TempFile {
    path: PathBuf,
    keep: bool,
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl Store {
    /// Importuje plik dźwiękowy do biblioteki.
    ///
    /// Plik jest kopiowany do katalogu biblioteki z jednoczesnym liczeniem SHA-256 (jedno
    /// przejście), a potem przenoszony pod nazwę `<sha256>.<ext>`. Jeśli nagranie o tej treści
    /// już jest w bazie, zwracany jest istniejący wpis (`already_present`); brakujący plik w
    /// bibliotece zostaje przy okazji odtworzony. Pliki wideo dają [`Error::VideoNotSupported`].
    pub fn import_file(&self, src: &Path) -> Result<ImportOutcome> {
        let kind = AudioKind::from_path(src)?;
        let original_name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        let lib = self.dirs().library_dir();
        std::fs::create_dir_all(&lib).map_err(|e| Error::io(&lib, e))?;
        let mut tmp = TempFile {
            path: lib.join(format!(
                ".import-{}-{}.tmp",
                std::process::id(),
                unique_suffix()
            )),
            keep: false,
        };

        let mut input = BufReader::new(File::open(src).map_err(|e| Error::io(src, e))?);
        let mut out = File::create(&tmp.path).map_err(|e| Error::io(&tmp.path, e))?;
        let mut hasher = Sha256::new();
        let size =
            copy_hashing(&mut input, &mut out, &mut hasher).map_err(|e| Error::io(src, e))?;
        out.sync_all().map_err(|e| Error::io(&tmp.path, e))?;
        drop(out);
        let sha = to_hex(&hasher.finalize());

        let size_i64 =
            i64::try_from(size).map_err(|_| Error::InvalidData("plik za duży".into()))?;
        if let Some(mut existing) = self.media_by_hash(&sha)? {
            let path = self.media_path(&existing);
            if !path.exists() {
                std::fs::rename(&tmp.path, &path).map_err(|e| Error::io(&path, e))?;
                tmp.keep = true;
                // Wpis bez pliku (np. z importu `.tpplaylist`) ma rozmiar 0 albo nieznany –
                // teraz znamy rzeczywisty (przegląd Fazy 7, D6).
                self.conn().execute(
                    "UPDATE media SET size_bytes = ?1 WHERE id = ?2",
                    params![size_i64, existing.id.0],
                )?;
                existing.size_bytes = size;
            }
            return Ok(ImportOutcome {
                media: existing,
                already_present: true,
            });
        }

        let target = lib.join(format!("{sha}.{}", kind.extension()));
        // Plik o tej nazwie bez wpisu w bazie (np. po przerwanym imporcie) ma tę samą treść
        // (nazwa = hash), więc rename go po prostu zastępuje.
        std::fs::rename(&tmp.path, &target).map_err(|e| Error::io(&target, e))?;
        tmp.keep = true;

        let added_at = now_ms();
        let inserted = self.conn().execute(
            "INSERT INTO media (sha256, ext, original_name, size_bytes, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sha, kind.extension(), original_name, size_i64, added_at],
        );
        if let Err(e) = inserted {
            let _ = std::fs::remove_file(&target);
            return Err(e.into());
        }
        let id = MediaId(self.conn().last_insert_rowid());
        Ok(ImportOutcome {
            media: MediaRecord {
                id,
                sha256: sha,
                kind,
                original_name,
                size_bytes: size,
                info: None,
                added_at,
            },
            already_present: false,
        })
    }

    /// Nagranie o podanym identyfikatorze.
    pub fn media(&self, id: MediaId) -> Result<Option<MediaRecord>> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {MEDIA_COLUMNS} FROM media WHERE id = ?1"),
                [id.0],
                media_from_row,
            )
            .optional()?)
    }

    /// Nagranie o podanym hashu SHA-256 (64 znaki szesnastkowe, wielkość liter bez znaczenia).
    pub fn media_by_hash(&self, sha256: &str) -> Result<Option<MediaRecord>> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {MEDIA_COLUMNS} FROM media WHERE sha256 = ?1"),
                [sha256.to_ascii_lowercase()],
                media_from_row,
            )
            .optional()?)
    }

    /// Wszystkie nagrania w kolejności dodania.
    pub fn list_media(&self) -> Result<Vec<MediaRecord>> {
        let mut st = self.conn().prepare(&format!(
            "SELECT {MEDIA_COLUMNS} FROM media ORDER BY added_at, id"
        ))?;
        let rows = st.query_map([], media_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Zapisuje parametry nagrania po analizie (długość, częstotliwość, kanały).
    pub fn set_media_info(&self, id: MediaId, info: MediaInfo) -> Result<()> {
        let duration = i64::try_from(info.duration_ms)
            .map_err(|_| Error::InvalidData("duration_ms".into()))?;
        let n = self.conn().execute(
            "UPDATE media SET duration_ms = ?1, sample_rate = ?2, channels = ?3 WHERE id = ?4",
            params![duration, info.sample_rate, info.channels, id.0],
        )?;
        if n == 0 {
            return Err(Error::MediaNotFound);
        }
        Ok(())
    }

    /// Usuwa nagranie z biblioteki razem z plikiem i cache widma; historia cofania zostaje
    /// (kroki wstawiające pozycję z tym nagraniem nie dadzą się potem cofnąć). Patrz
    /// [`Store::remove_media_with`].
    pub fn remove_media(&self, id: MediaId) -> Result<()> {
        self.remove_media_with(id, MediaHistory::Keep)
    }

    /// Usuwa nagranie z biblioteki razem z plikiem i cache widma.
    ///
    /// Nagranie użyte w jakiejkolwiek playliście daje [`Error::MediaInUse`] (nic nie jest
    /// usuwane). Kolejność chroni dane przy każdym błędzie (przegląd Fazy 7, D5):
    /// 1. plik nagrania jest przenoszony pod nazwę `<plik>.trash-…` – gdy się nie da (np.
    ///    antywirus trzyma plik), nic się nie zmienia, także historia cofania;
    /// 2. jedna transakcja usuwa wpis `media` i (przy [`MediaHistory::ClearAll`]) historie;
    ///    błąd = plik wraca na miejsce;
    /// 3. dopiero po zatwierdzeniu pliki są kasowane. Błąd kasowania jest pomijany – plik
    ///    `*.trash-*` sprząta następne usuwanie albo otwarcie bazy (`recover_library_trash`).
    pub fn remove_media_with(&self, id: MediaId, history: MediaHistory) -> Result<()> {
        recover_library_trash(self);
        let rec = self.media(id)?.ok_or(Error::MediaNotFound)?;
        let used: bool = self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM playlist_item WHERE media_id = ?1)",
            [id.0],
            |r| r.get(0),
        )?;
        if used {
            return Err(Error::MediaInUse);
        }

        let path = self.media_path(&rec);
        let trash = trash_path(&path);
        let moved = match std::fs::rename(&path, &trash) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(Error::io(&path, e)),
        };

        let committed = (|| -> Result<()> {
            let tx = Transaction::new_unchecked(self.conn(), TransactionBehavior::Immediate)?;
            if history == MediaHistory::ClearAll {
                tx.execute("DELETE FROM undo_log", [])?;
            }
            tx.execute("DELETE FROM media WHERE id = ?1", [id.0])?;
            tx.commit()?;
            Ok(())
        })();
        if let Err(e) = committed {
            if moved {
                // Wpis został, więc plik wraca; gdyby i to się nie udało, sprzątanie przy
                // następnym otwarciu przywróci go (wpis istnieje).
                let _ = std::fs::rename(&trash, &path);
            }
            return Err(e);
        }

        if moved {
            let _ = std::fs::remove_file(&trash);
        }
        let _ = std::fs::remove_file(self.peaks_path(&rec));
        Ok(())
    }

    /// Ścieżka pliku nagrania w bibliotece.
    pub fn media_path(&self, media: &MediaRecord) -> PathBuf {
        self.dirs().library_dir().join(media.file_name())
    }

    /// Ścieżka cache widma/RMS (`cache\<sha256>.peaks`, format z `tp_audio::PeakCache`).
    pub fn peaks_path(&self, media: &MediaRecord) -> PathBuf {
        self.dirs()
            .cache_dir()
            .join(format!("{}.peaks", media.sha256))
    }

    /// Nagrania, których pliku brakuje w bibliotece (np. ręcznie usunięte).
    pub fn missing_media(&self) -> Result<Vec<MediaRecord>> {
        Ok(self
            .list_media()?
            .into_iter()
            .filter(|m| !self.media_path(m).is_file())
            .collect())
    }
}

/// Co zrobić z historią cofania przy usuwaniu nagrania ([`Store::remove_media_with`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaHistory {
    /// Historia zostaje (cofnięcie kroku z tym nagraniem się nie uda, nic nie zmieniając).
    Keep,
    /// Historia cofania wszystkich playlist jest czyszczona w tej samej transakcji, w której
    /// znika wpis nagrania.
    ClearAll,
}

/// Znacznik pliku nagrania odłożonego do skasowania (`<sha256>.<ext>.trash-<pid>-<n>`).
const TRASH_MARK: &str = ".trash-";

fn trash_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        "{TRASH_MARK}{}-{}",
        std::process::id(),
        unique_suffix()
    ));
    path.with_file_name(name)
}

/// Sprząta pliki `*.trash-*` w bibliotece pozostawione przez przerwane usuwanie: plik,
/// którego wpis nadal jest w bazie (a pod właściwą nazwą pliku nie ma), wraca na miejsce;
/// pozostałe są kasowane. Błędy są pomijane – to tylko sprzątanie.
///
/// Pliki odłożone przez inny, nadal działający proces (PID w nazwie) są pomijane: to
/// usuwanie trwające w drugiej instancji programu, które samo je dokończy (P2-D2).
/// Plik bez czytelnego PID albo z PID własnego procesu jest traktowany jak pozostałość.
pub(crate) fn recover_library_trash(store: &Store) {
    let Ok(entries) = std::fs::read_dir(store.dirs().library_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some((original, mark)) = name.split_once(TRASH_MARK) else {
            continue;
        };
        if trash_owner_pid(mark).is_some_and(|pid| pid != std::process::id() && process_alive(pid))
        {
            continue;
        }
        let trash = entry.path();
        let target = trash.with_file_name(original);
        let sha = original.split('.').next().unwrap_or_default();
        let owned = store
            .media_by_hash(sha)
            .ok()
            .flatten()
            .is_some_and(|m| m.file_name() == original);
        if owned && !target.exists() {
            let _ = std::fs::rename(&trash, &target);
        } else {
            let _ = std::fs::remove_file(&trash);
        }
    }
}

/// PID procesu, który odłożył plik: część `<pid>-<n>` po znaczniku [`TRASH_MARK`].
fn trash_owner_pid(mark: &str) -> Option<u32> {
    mark.split_once('-')?.0.parse().ok()
}

/// Czy proces o danym PID nadal działa. Gdy nie da się tego ustalić (np. brak dostępu do
/// procesu innego użytkownika), przyjmuje „działa” – pominięty plik sprzątnie późniejsze
/// otwarcie bazy, a przywrócenie pliku w trakcie cudzego usuwania zostawiłoby sierotę.
#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: zwykłe wywołania Win32; uchwyt zamykany przed wyjściem.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            // Nieistniejący PID → ERROR_INVALID_PARAMETER; inne błędy (odmowa dostępu) –
            // proces istnieje.
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        !ok || code == STILL_ACTIVE as u32
    }
}

#[cfg(not(windows))]
fn process_alive(_pid: u32) -> bool {
    false
}

/// Krótki unikalny przyrostek nazwy pliku tymczasowego w obrębie procesu.
fn unique_suffix() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::DataDir;

    struct Fixture {
        src: PathBuf,
        store: Store,
        // Ostatnie pole: pola są zwalniane w kolejności deklaracji, więc sklep (otwarta
        // baza SQLite) musi się zamknąć przed usunięciem katalogu tymczasowego (Windows).
        _dir: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("zrodla");
        std::fs::create_dir_all(&src).unwrap();
        let store = Store::open(DataDir::new(dir.path().join("dane"))).unwrap();
        Fixture {
            _dir: dir,
            src,
            store,
        }
    }

    fn write(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, data).unwrap();
        p
    }

    #[test]
    fn hash_znanej_tresci() {
        let dir = tempfile::tempdir().unwrap();
        let p = write(dir.path(), "a.bin", b"abc");
        assert_eq!(
            hash_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let empty = write(dir.path(), "e.bin", b"");
        assert_eq!(
            hash_file(&empty).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn import_kopiuje_plik_pod_hashem() {
        let f = fixture();
        let data: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let src = write(&f.src, "Lekcja 1.MP3", &data);
        let out = f.store.import_file(&src).unwrap();
        assert!(!out.already_present);
        let m = &out.media;
        assert_eq!(m.kind, AudioKind::Mp3);
        assert_eq!(m.original_name, "Lekcja 1.MP3");
        assert_eq!(m.size_bytes, data.len() as u64);
        assert_eq!(m.sha256, hash_file(&src).unwrap());
        assert!(m.info.is_none());
        let path = f.store.media_path(m);
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            format!("{}.mp3", m.sha256)
        );
        assert_eq!(std::fs::read(&path).unwrap(), data);
        // Źródło nietknięte, brak plików tymczasowych.
        assert!(src.exists());
        let names: Vec<_> = std::fs::read_dir(f.store.dirs().library_dir())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        assert_eq!(f.store.media(m.id).unwrap().as_ref(), Some(m));
    }

    #[test]
    fn deduplikacja_po_tresci() {
        let f = fixture();
        let a = write(&f.src, "a.wav", b"RIFF-identyczna-tresc");
        let b = write(&f.src, "kopia.wav", b"RIFF-identyczna-tresc");
        let first = f.store.import_file(&a).unwrap();
        let second = f.store.import_file(&b).unwrap();
        assert!(second.already_present);
        assert_eq!(second.media, first.media);
        assert_eq!(second.media.original_name, "a.wav");
        assert_eq!(f.store.list_media().unwrap().len(), 1);
        assert_eq!(
            std::fs::read_dir(f.store.dirs().library_dir())
                .unwrap()
                .count(),
            1
        );

        let c = write(&f.src, "inna.wav", b"inna tresc");
        assert!(!f.store.import_file(&c).unwrap().already_present);
        assert_eq!(f.store.list_media().unwrap().len(), 2);
    }

    #[test]
    fn brakujacy_plik_odtwarzany_przy_ponownym_imporcie() {
        let f = fixture();
        let a = write(&f.src, "a.flac", b"fLaC dane");
        let m = f.store.import_file(&a).unwrap().media;
        std::fs::remove_file(f.store.media_path(&m)).unwrap();
        assert_eq!(f.store.missing_media().unwrap(), vec![m.clone()]);
        let again = f.store.import_file(&a).unwrap();
        assert!(again.already_present);
        assert!(f.store.media_path(&m).is_file());
        assert!(f.store.missing_media().unwrap().is_empty());
    }

    #[test]
    fn wideo_i_nieznane_formaty_odrzucone() {
        let f = fixture();
        let mp4 = write(&f.src, "film.MP4", b"x");
        assert!(matches!(
            f.store.import_file(&mp4),
            Err(Error::VideoNotSupported)
        ));
        let txt = write(&f.src, "notatka.txt", b"x");
        assert!(
            matches!(f.store.import_file(&txt), Err(Error::UnsupportedFormat(e)) if e == "txt")
        );
        let none = write(&f.src, "bez_rozszerzenia", b"x");
        assert!(matches!(
            f.store.import_file(&none),
            Err(Error::UnsupportedFormat(_))
        ));
        assert!(f.store.list_media().unwrap().is_empty());
        assert_eq!(
            std::fs::read_dir(f.store.dirs().library_dir())
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn rozpoznawanie_formatow() {
        for (ext, kind) in [
            ("mp3", AudioKind::Mp3),
            ("WAV", AudioKind::Wav),
            ("wave", AudioKind::Wav),
            ("oga", AudioKind::Ogg),
            ("flac", AudioKind::Flac),
            ("m4a", AudioKind::M4a),
            (".aac", AudioKind::Aac),
            ("wma", AudioKind::Wma),
        ] {
            assert_eq!(AudioKind::from_extension(ext).unwrap(), kind, "{ext}");
        }
        assert!(matches!(
            AudioKind::from_extension("mkv"),
            Err(Error::VideoNotSupported)
        ));
    }

    #[test]
    fn brak_pliku_zrodlowego() {
        let f = fixture();
        let err = f.store.import_file(&f.src.join("nie_ma.mp3")).unwrap_err();
        assert!(matches!(err, Error::Io { .. }));
        assert_eq!(
            std::fs::read_dir(f.store.dirs().library_dir())
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn info_po_analizie() {
        let f = fixture();
        let m = f
            .store
            .import_file(&write(&f.src, "a.ogg", b"OggS"))
            .unwrap()
            .media;
        let info = MediaInfo {
            duration_ms: 61_500,
            sample_rate: 44_100,
            channels: 2,
        };
        f.store.set_media_info(m.id, info).unwrap();
        assert_eq!(f.store.media(m.id).unwrap().unwrap().info, Some(info));
        assert!(matches!(
            f.store.set_media_info(MediaId(9999), info),
            Err(Error::MediaNotFound)
        ));
    }

    #[test]
    fn pid_z_nazwy_odlozonego_pliku() {
        assert_eq!(trash_owner_pid("1234-7"), Some(1234));
        assert_eq!(trash_owner_pid("abc-7"), None);
        assert_eq!(trash_owner_pid("1234"), None);
        assert!(process_alive(std::process::id()));
    }

    /// P2-D2: otwarcie bazy w drugiej instancji nie cofa usuwania trwającego w pierwszej
    /// (plik `*.trash-<pid>-<n>` żyjącego procesu zostaje), a pozostałość po procesie,
    /// który już nie działa, jest sprzątana jak dotąd.
    #[test]
    fn sprzatanie_pomija_pliki_zywego_procesu() {
        use std::process::{Command, Stdio};
        let f = fixture();
        let m = f
            .store
            .import_file(&write(&f.src, "a.mp3", b"ID3a"))
            .unwrap()
            .media;
        let path = f.store.media_path(&m);
        // Proces „drugiej instancji”: `cmd /c pause` czeka na stdin, dopóki go nie zamkniemy.
        let mut live = Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut dead = Command::new("cmd")
            .args(["/c", "exit"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let dead_pid = dead.id();
        dead.wait().unwrap();
        assert!(process_alive(live.id()));
        assert!(!process_alive(dead_pid));

        let lib = f.store.dirs().library_dir();
        let in_flight = lib.join(format!("{}{TRASH_MARK}{}-0", m.file_name(), live.id()));
        std::fs::rename(&path, &in_flight).unwrap();
        recover_library_trash(&f.store);
        assert!(in_flight.is_file(), "plik drugiej instancji został ruszony");
        assert!(
            !path.exists(),
            "plik przywrócony w trakcie cudzego usuwania"
        );

        // Ten sam plik po zakończonym procesie – wraca na miejsce (wpis nadal w bazie).
        let stale = lib.join(format!("{}{TRASH_MARK}{dead_pid}-0", m.file_name()));
        std::fs::rename(&in_flight, &stale).unwrap();
        recover_library_trash(&f.store);
        assert!(path.is_file());
        assert!(!stale.exists());

        let _ = live.kill();
        let _ = live.wait();
    }

    #[test]
    fn usuwanie_nagrania() {
        let f = fixture();
        let m = f
            .store
            .import_file(&write(&f.src, "a.mp3", b"ID3a"))
            .unwrap()
            .media;
        std::fs::write(f.store.peaks_path(&m), b"TPPK").unwrap();

        // Nagranie w playliście nie może zostać usunięte.
        let conn = f.store.conn();
        conn.execute(
            "INSERT INTO playlist (name, created_at, updated_at) VALUES ('P', 0, 0)",
            [],
        )
        .unwrap();
        let pl = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO playlist_item (playlist_id, media_id, created_at) VALUES (?1, ?2, 0)",
            params![pl, m.id.0],
        )
        .unwrap();
        assert!(matches!(f.store.remove_media(m.id), Err(Error::MediaInUse)));
        assert!(f.store.media_path(&m).exists());
        // Klucz obcy też tego pilnuje.
        assert!(conn
            .execute("DELETE FROM media WHERE id = ?1", [m.id.0])
            .is_err());

        conn.execute("DELETE FROM playlist WHERE id = ?1", [pl])
            .unwrap();
        f.store.remove_media(m.id).unwrap();
        assert!(f.store.media(m.id).unwrap().is_none());
        assert!(!f.store.media_path(&m).exists());
        assert!(!f.store.peaks_path(&m).exists());
        assert!(matches!(
            f.store.remove_media(m.id),
            Err(Error::MediaNotFound)
        ));
    }
}
