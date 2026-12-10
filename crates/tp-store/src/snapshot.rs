//! Kopie bazy (snapshoty) dla powrotu do poprzedniej wersji (PLAN.md §4.2–4.3).
//!
//! ```text
//! %APPDATA%\TeacherPlay\snapshots\
//! ├─ <wersja>\                      kopia bazy z danymi programu w wersji <wersja>
//! │  ├─ teacherplay.db              (schemat, który ta wersja umie otworzyć)
//! │  └─ snapshot.json               opis: wersja, schemat, czas, powód
//! └─ rolled-back-<RRRRMMDD-GGMMSS>\ baza odłożona przy przywróceniu kopii (czas UTC):
//!    ├─ teacherplay.db              zmiany zrobione w nowszej wersji – nic nie znika
//!    └─ snapshot.json
//! ```
//!
//! Kiedy powstaje kopia `<wersja>\` (zastępuje starszą kopię o tej nazwie – liczy się
//! najświeższy stan danych – ale nigdy kopii o niższym schemacie; wtedy nowa kopia trafia
//! do `<wersja>-s<schemat>\`, patrz `write_snapshot`):
//! 1. przed przełączeniem na nową wersję (hook `before_activate` aktualizacji, działa
//!    w starej wersji) – [`snapshot_database`] z etykietą starej wersji;
//! 2. przy pierwszym starcie nowej wersji, tuż przed migracją schematu
//!    ([`crate::Store::open_with_snapshot`], [`crate::Store::open_for_app`]) – świeższy
//!    stan, z danymi zmienionymi w starej wersji już po pobraniu aktualizacji.
//!
//! Przywrócenie ([`crate::Store::open_for_app`] → [`restore_snapshot`]) następuje tylko
//! wtedy, gdy uruchomiona wersja nie umie otworzyć bazy (`Error::SchemaTooNew` – baza
//! zmigrowana przez nowszą wersję), czyli po ręcznym „Wróć do poprzedniej wersji” albo po
//! automatycznym powrocie launchera. Bieżąca baza jest wtedy najpierw kopiowana do
//! `rolled-back-<czas>\`, potem kopia z `<wersja>\` zastępuje ją jednym `rename`.
//! Gdy schemat się nie zmienił, starsza wersja otwiera bazę bez przywracania i zmiany
//! zrobione w nowszej wersji zostają w bazie.
//!
//! Katalogów `rolled-back-*` program nigdy nie usuwa ani nie przywraca automatycznie
//! (usuwa je deinstalator razem z `%APPDATA%\TeacherPlay`).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db::{now_ms, schema_version};
use crate::error::{Error, Result};
use crate::paths::{DataDir, DB_FILE_NAME};
use crate::schema::SCHEMA_VERSION;

/// Plik z opisem kopii (informacyjny; schemat czytany jest z nagłówka samej bazy).
pub const SNAPSHOT_META_FILE: &str = "snapshot.json";
/// Prefiks katalogów z bazą odłożoną przy przywróceniu kopii.
pub const ROLLED_BACK_PREFIX: &str = "rolled-back-";
/// Plik tymczasowy kopii w trakcie zapisu (`<katalog>\teacherplay.db.tmp`).
const TMP_SUFFIX: &str = ".tmp";
/// Plik tymczasowy przywracanej bazy w katalogu danych.
const RESTORE_TMP: &str = "teacherplay.db.restore-tmp";
const META_FORMAT: u32 = 1;

/// Dlaczego powstała kopia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SnapshotReason {
    /// Przed przełączeniem na nową wersję (hook aktualizacji).
    BeforeUpdate,
    /// Przed migracją schematu przy starcie nowej wersji.
    BeforeMigration,
    /// Baza odłożona przy przywróceniu kopii (`rolled-back-*`).
    RolledBack,
}

/// Kopia bazy na dysku.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub dir: PathBuf,
    /// Nazwa katalogu (wersja programu albo `rolled-back-…`).
    pub label: String,
    /// Wersja schematu bazy w kopii (z nagłówka pliku).
    pub schema: u32,
    pub created_at_ms: i64,
    /// `None` – brak albo uszkodzony `snapshot.json`.
    pub reason: Option<SnapshotReason>,
}

impl SnapshotInfo {
    pub fn db_path(&self) -> PathBuf {
        self.dir.join(DB_FILE_NAME)
    }

    /// Baza odłożona przy przywróceniu (nie jest punktem przywracania).
    pub fn is_rolled_back(&self) -> bool {
        self.label.starts_with(ROLLED_BACK_PREFIX)
    }
}

/// Wynik przywrócenia kopii.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreReport {
    /// Przywrócona kopia.
    pub restored: SnapshotInfo,
    /// Katalog z odłożoną dotychczasową bazą (`None` – bazy nie było).
    pub preserved: Option<PathBuf>,
    /// Schemat odłożonej bazy.
    pub replaced_schema: u32,
}

#[derive(Serialize, Deserialize)]
struct Meta {
    format: u32,
    label: String,
    schema: u32,
    created_at_ms: i64,
    reason: SnapshotReason,
    /// Dla `rolled-back-*`: którą kopię przywrócono w miejsce tej bazy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restored_snapshot: Option<String>,
}

/// Kopia bieżącej bazy do `snapshots\<label>\` (zastępuje starszą kopię o tej nazwie).
/// Otwiera własne połączenie, więc działa też z innego wątku, gdy program ma bazę otwartą
/// (WAL – spójny odczyt). `None`, gdy bazy nie ma albo jest pusta (schemat 0), oraz gdy
/// baza jest nowsza niż ten program (taka kopia nie byłaby punktem powrotu dla niego).
pub fn snapshot_database(
    dirs: &DataDir,
    label: &str,
    reason: SnapshotReason,
) -> Result<Option<SnapshotInfo>> {
    let db = dirs.db_path();
    if !db.is_file() {
        return Ok(None);
    }
    let conn = Connection::open(&db)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let schema = schema_version(&conn)?;
    if schema == 0 || schema > SCHEMA_VERSION {
        return Ok(None);
    }
    write_snapshot(&conn, dirs, label, schema, reason).map(Some)
}

/// Zapis kopii z otwartego połączenia: `VACUUM INTO` do pliku tymczasowego, utrwalenie,
/// podmiana jednym `rename`, na końcu opis.
///
/// Kopii o niższym schemacie nie zastępuje (przegląd Fazy 7, W3): to punkt powrotu dla
/// wersji `label`, której nie da się odtworzyć z bazy w nowszym schemacie. Nowa kopia trafia
/// wtedy do `<label>-s<schema>\` – też jest punktem przywracania (dla wersji z tym schematem).
pub(crate) fn write_snapshot(
    conn: &Connection,
    dirs: &DataDir,
    label: &str,
    schema: u32,
    reason: SnapshotReason,
) -> Result<SnapshotInfo> {
    let mut label = sanitize_dir_name(label);
    let existing = dirs.snapshots_dir().join(&label).join(DB_FILE_NAME);
    if read_user_version(&existing).is_some_and(|s| s < schema) {
        label = format!("{label}-s{schema}");
    }
    let dir = dirs.snapshots_dir().join(&label);
    fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
    let target = dir.join(DB_FILE_NAME);
    let tmp = dir.join(format!("{DB_FILE_NAME}{TMP_SUFFIX}"));
    remove_if_exists(&tmp)?;
    let tmp_str = tmp
        .to_str()
        .ok_or_else(|| Error::InvalidData(format!("ścieżka nie jest UTF-8: {tmp:?}")))?;
    conn.execute("VACUUM INTO ?1", [tmp_str])?;
    sync_file(&tmp)?;
    rename_with_retry(&tmp, &target)?;
    let created_at_ms = now_ms();
    write_meta(
        &dir,
        &Meta {
            format: META_FORMAT,
            label: label.clone(),
            schema,
            created_at_ms,
            reason,
            restored_snapshot: None,
        },
    )?;
    Ok(SnapshotInfo {
        dir,
        label,
        schema,
        created_at_ms,
        reason: Some(reason),
    })
}

/// Wszystkie kopie z katalogu `snapshots\` (także `rolled-back-*`), od najstarszej.
/// Katalogi bez bazy albo z plikiem, który nie jest bazą SQLite, są pomijane.
pub fn list_snapshots(dirs: &DataDir) -> Vec<SnapshotInfo> {
    let Ok(entries) = fs::read_dir(dirs.snapshots_dir()) else {
        return Vec::new();
    };
    let mut out: Vec<SnapshotInfo> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let dir = e.path();
            let label = e.file_name().to_str()?.to_owned();
            let db = dir.join(DB_FILE_NAME);
            let schema = read_user_version(&db)?;
            let meta = read_meta(&dir);
            let created_at_ms = meta
                .as_ref()
                .map(|m| m.created_at_ms)
                .or_else(|| modified_ms(&db))
                .unwrap_or(0);
            Some(SnapshotInfo {
                dir,
                label,
                schema,
                created_at_ms,
                reason: meta.map(|m| m.reason),
            })
        })
        .collect();
    out.sort_by(|a, b| (a.created_at_ms, &a.label).cmp(&(b.created_at_ms, &b.label)));
    out
}

/// Kopia, którą może otworzyć program obsługujący schemat ≤ `max_schema`: najpierw kopia
/// z etykietą `prefer_label` (dane tej wersji), inaczej najwyższy schemat, potem
/// najświeższa. Bazy odłożone (`rolled-back-*`) i puste kopie nie są brane pod uwagę.
pub fn find_restore_point(
    dirs: &DataDir,
    prefer_label: &str,
    max_schema: u32,
) -> Option<SnapshotInfo> {
    let candidates: Vec<SnapshotInfo> = list_snapshots(dirs)
        .into_iter()
        .filter(|s| !s.is_rolled_back() && (1..=max_schema).contains(&s.schema))
        .collect();
    let preferred = sanitize_dir_name(prefer_label);
    if let Some(exact) = candidates.iter().find(|s| s.label == preferred) {
        return Some(exact.clone());
    }
    candidates
        .into_iter()
        .max_by(|a, b| (a.schema, a.created_at_ms).cmp(&(b.schema, b.created_at_ms)))
}

/// Przywraca kopię w miejsce bieżącej bazy. Baza nie może być otwarta (program woła to
/// przed otwarciem [`crate::Store`]). Kolejność jest odporna na przerwanie: bieżąca baza
/// jest najpierw scalana z WAL i kopiowana do `rolled-back-<czas>\`, kopia trafia do pliku
/// tymczasowego, a podmiana to jeden `rename` – w każdej chwili w katalogu danych jest
/// cała stara albo cała przywrócona baza.
pub fn restore_snapshot(dirs: &DataDir, point: &SnapshotInfo) -> Result<RestoreReport> {
    let source = point.db_path();
    if read_user_version(&source).is_none() {
        return Err(Error::InvalidData(format!(
            "kopia {} nie jest bazą programu",
            point.label
        )));
    }
    let db = dirs.db_path();
    let mut preserved = None;
    let mut replaced_schema = 0;
    if db.is_file() {
        replaced_schema = checkpoint(&db)?;
        let dir = unique_rolled_back_dir(dirs)?;
        let copy = dir.join(DB_FILE_NAME);
        let tmp = dir.join(format!("{DB_FILE_NAME}{TMP_SUFFIX}"));
        copy_synced(&db, &tmp)?;
        rename_with_retry(&tmp, &copy)?;
        let label = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        write_meta(
            &dir,
            &Meta {
                format: META_FORMAT,
                label,
                schema: replaced_schema,
                created_at_ms: now_ms(),
                reason: SnapshotReason::RolledBack,
                restored_snapshot: Some(point.label.clone()),
            },
        )?;
        preserved = Some(dir);
    }
    let tmp = dirs.root().join(RESTORE_TMP);
    copy_synced(&source, &tmp)?;
    // Po scaleniu z WAL pliki pomocnicze są puste albo ich nie ma; zostawione dołączyłyby
    // się do przywróconej bazy.
    for side in sidecars(&db) {
        remove_if_exists(&side)?;
    }
    rename_with_retry(&tmp, &db)?;
    Ok(RestoreReport {
        restored: point.clone(),
        preserved,
        replaced_schema,
    })
}

/// Scala WAL z plikiem bazy i zamyka połączenie (plik bazy jest potem kompletny).
/// Zwraca wersję schematu. Baza używana przez inny proces → [`Error::DatabaseInUse`].
fn checkpoint(db: &Path) -> Result<u32> {
    let conn = Connection::open(db)?;
    conn.busy_timeout(Duration::from_secs(3))?;
    let schema = schema_version(&conn)?;
    let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    drop(conn);
    if busy != 0 {
        return Err(Error::DatabaseInUse);
    }
    let wal = sidecars(db)[0].clone();
    if fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
        return Err(Error::DatabaseInUse);
    }
    Ok(schema)
}

fn sidecars(db: &Path) -> [PathBuf; 2] {
    let name = db
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(DB_FILE_NAME);
    [
        db.with_file_name(format!("{name}-wal")),
        db.with_file_name(format!("{name}-shm")),
    ]
}

fn unique_rolled_back_dir(dirs: &DataDir) -> Result<PathBuf> {
    let base = format!("{ROLLED_BACK_PREFIX}{}", utc_stamp(now_ms()));
    let root = dirs.snapshots_dir();
    for n in 0..1000 {
        let name = if n == 0 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        let dir = root.join(name);
        match fs::create_dir_all(&root).and_then(|()| fs::create_dir(&dir)) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Error::io(&dir, e)),
        }
    }
    Err(Error::InvalidData(
        "brak wolnej nazwy katalogu kopii".into(),
    ))
}

/// `RRRRMMDD-GGMMSS` (UTC) z czasu uniksowego w ms.
pub(crate) fn utc_stamp(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}

/// Data kalendarzowa z liczby dni od 1970-01-01 (algorytm H. Hinnanta).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// `PRAGMA user_version` z nagłówka pliku (bajty 60–63), bez otwierania przez SQLite –
/// nie tworzy plików `-wal`/`-shm` w katalogach kopii. `None` – to nie jest baza SQLite.
fn read_user_version(path: &Path) -> Option<u32> {
    let mut header = [0u8; 100];
    File::open(path).ok()?.read_exact(&mut header).ok()?;
    if &header[..16] != b"SQLite format 3\0" {
        return None;
    }
    Some(u32::from_be_bytes([
        header[60], header[61], header[62], header[63],
    ]))
}

fn read_meta(dir: &Path) -> Option<Meta> {
    let bytes = fs::read(dir.join(SNAPSHOT_META_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_meta(dir: &Path, meta: &Meta) -> Result<()> {
    let path = dir.join(SNAPSHOT_META_FILE);
    let tmp = dir.join(format!("{SNAPSHOT_META_FILE}{TMP_SUFFIX}"));
    let json = serde_json::to_vec_pretty(meta)
        .map_err(|e| Error::InvalidData(format!("opis kopii: {e}")))?;
    fs::write(&tmp, json).map_err(|e| Error::io(&tmp, e))?;
    rename_with_retry(&tmp, &path)
}

fn modified_ms(path: &Path) -> Option<i64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(d.as_millis()).ok()
}

fn copy_synced(from: &Path, to: &Path) -> Result<()> {
    remove_if_exists(to)?;
    fs::copy(from, to).map_err(|e| Error::io(from, e))?;
    sync_file(to)
}

fn sync_file(path: &Path) -> Result<()> {
    File::options()
        .write(true)
        .open(path)
        .and_then(|f| f.sync_all())
        .map_err(|e| Error::io(path, e))
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io(path, e)),
    }
}

/// `rename` z zastąpieniem celu i kilkoma ponowieniami (antywirus albo indeksowanie
/// mogą chwilowo trzymać plik).
fn rename_with_retry(from: &Path, to: &Path) -> Result<()> {
    const ATTEMPTS: u32 = 20;
    let mut attempt = 0;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if attempt + 1 < ATTEMPTS && is_transient(&e) => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(Error::io(to, e)),
        }
    }
}

fn is_transient(e: &io::Error) -> bool {
    // 5 = ERROR_ACCESS_DENIED, 32 = ERROR_SHARING_VIOLATION, 33 = ERROR_LOCK_VIOLATION.
    e.kind() == io::ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// Nazwa katalogu bez znaków niedozwolonych w Windows.
pub(crate) fn sanitize_dir_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() {
        "unknown".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn znacznik_czasu_utc() {
        assert_eq!(utc_stamp(0), "19700101-000000");
        // 2026-12-10 13:45:07 UTC
        assert_eq!(utc_stamp(1_796_910_307_000), "20261210-134507");
        // Rok przestępny: 2024-02-29 23:59:59 UTC
        assert_eq!(utc_stamp(1_709_251_199_000), "20240229-235959");
    }

    #[test]
    fn nazwa_katalogu_kopii() {
        assert_eq!(sanitize_dir_name("1.2.3"), "1.2.3");
        assert_eq!(sanitize_dir_name("a/b:c"), "a_b_c");
        assert_eq!(sanitize_dir_name(".."), "unknown");
    }

    #[test]
    fn naglowek_nie_bazy() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.db");
        fs::write(&p, b"to nie jest baza").unwrap();
        assert_eq!(read_user_version(&p), None);
        assert_eq!(read_user_version(&dir.path().join("brak.db")), None);
    }
}
