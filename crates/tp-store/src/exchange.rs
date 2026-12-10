//! Import i eksport playlist: plik `.tpplaylist` (PLAN.md §3.3 „Import/eksport playlist”).
//!
//! # Format (wersja 3; wersja 2 = bez opisów części, wersja 1 = też bez linii szczegółowej)
//!
//! Archiwum ZIP:
//! - `playlist.json` (UTF-8) – dokument opisany przez [`FORMAT_NAME`], [`FORMAT_VERSION`]:
//!   `{ "format": "tpplaylist", "version": 2, "app_version": "…", "name": "…", "items": [ … ],
//!   "detail": linia|brak, "detail_lists": [ {"name": "…", …linia} ] }`.
//!   Pozycja: `{ "title": "…"|null, "sha256": "<64 znaki hex>", "ext": "mp3", "original_name":
//!   "…", "size_bytes": 123, "pauses": [ {"at": ramka, "action": "skip"} |
//!   {"at": ramka, "action": "length", "ms": 2500} ], "markers": [ {"at": ramka, "label": "…",
//!   "color": 16711680|null} ], "notes": [ {"at": ramka, "text": "…"} ] }`. Ramki są
//!   w ramkach źródła (jak w bazie). `notes` (od wersji 3, pomijane, gdy puste) – opisy
//!   części nagrania (`tp_core::PartNote`, kotwica w ramce źródła).
//!   Linia (szczegółowa albo zapisana lista fragmentów, od wersji 2): `{ "items": [ {"sha256":
//!   "…", "ext": "mp3", "original_name": "…", "size_bytes": 123, "start": ramka, "end": ramka,
//!   "gap_ms": 600} ], "start": {"item": numer części od 0, "at": ramka}|null }`. Nagrania
//!   części są dopasowywane jak nagrania pozycji (także te, których nie ma w żadnej pozycji).
//!   Eksport zapisuje najniższą wersję, która mieści dane: `3`, gdy jest choć jeden opis
//!   części, `2`, gdy jest linia albo zapisana lista, inaczej `1` (plik czyta wtedy także
//!   program 1.0). Starszy program odrzuca nowszy plik jako „z nowszej wersji” zamiast po
//!   cichu zgubić linię albo opisy.
//! - `audio/<sha256>.<ext>` – opcjonalnie nagrania (tryb [`ExportMode::WithRecordings`]),
//!   zapisane bez kompresji (dźwięk jest już skompresowany).
//!
//! Nowsza wersja formatu z dodatkowymi polami wczytuje się bez nich (nieznane pola są
//! pomijane); wersja większa niż [`FORMAT_VERSION`] jest odrzucana z [`Error::PlaylistFileTooNew`].
//!
//! # Bezpieczeństwo importu (plik może pochodzić od kogokolwiek)
//!
//! - Nazwy wpisów archiwum nigdy nie są ścieżkami: czytane są tylko wpisy o nazwach zbudowanych
//!   z zatwierdzonego hasha i rozszerzenia (`audio/<sha256>.<ext>`), więc `..\` i ścieżki
//!   bezwzględne nie mają jak zadziałać. Pliki trafiają do biblioteki pod nazwą z hasha treści.
//! - Limity ([`ImportLimits`]): rozmiar archiwum, liczba wpisów, `playlist.json`, liczba pozycji,
//!   pauz i znaczników, części jednej linii i zapisanych list, rozmiar jednego nagrania
//!   i wszystkich razem. Dane są czytane z twardym
//!   limitem bajtów, a nie według rozmiaru zadeklarowanego w nagłówku (ochrona przed „zip bomb”).
//! - Tylko dźwięk: rozszerzenie pozycji musi być jednym z obsługiwanych formatów audio; wideo
//!   odrzuca cały import ([`Error::VideoNotSupported`]).
//! - Nagranie z archiwum jest przyjmowane tylko wtedy, gdy SHA-256 jego treści zgadza się z
//!   hashem w nazwie; inaczej jest pomijane (ostrzeżenie), a pozycja dostaje nagranie „brakujące”.
//! - Teksty są oczyszczane ze znaków sterujących i przycinane; nieprawidłowe pauzy, znaczniki,
//!   części linii (pusty zakres, przerwa ponad limit) i znaczniki startu są pomijane
//!   z ostrzeżeniem.
//!
//! # Dopasowanie nagrań
//!
//! Po hashu: nagranie już obecne w bibliotece jest używane bez kopiowania. Brakujące, a obecne
//! w archiwum, trafia do biblioteki. Brakujące i nieobecne w archiwum (eksport „tylko
//! modyfikacje” na innym komputerze) dostaje wpis w bibliotece **bez pliku** – pozycja i jej
//! modyfikacje są zachowane, a ponowny import pliku o tej samej treści ([`Store::import_file`])
//! samoczynnie uzupełnia plik. Takie nagrania wypisuje [`ImportReport::missing`] i
//! [`Store::missing_media`].

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tp_core::{
    normalize_part_note, FrameRange, PartNote, PauseAction, PauseOverride, MAX_DETAIL_ITEMS,
    MAX_GAP_MS, MAX_PART_NOTES,
};
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::command::{write_part_note, Edit, Run};
use crate::db::{now_ms, Store};
use crate::detail::{
    known_total_frames, normalize_detail_list_name, read_detail_rows, read_list_rows,
    read_list_rows_of, DetailListId, DetailRow, MAX_DETAIL_LISTS,
};
use crate::error::{Error, Result};
use crate::library::{AudioKind, MediaId, MediaRecord};
use crate::model::{frame_to_sql, NewMarker, PlaylistId};
use crate::playlist::{insert_playlist, normalize_playlist_name};

/// Wartość pola `format` w `playlist.json`.
pub const FORMAT_NAME: &str = "tpplaylist";
/// Bieżąca (i najnowsza obsługiwana) wersja formatu.
pub const FORMAT_VERSION: u32 = 3;
/// Wersja zapisywana, gdy playlista ma linię szczegółową albo listy, ale nie ma opisów części.
const FORMAT_VERSION_DETAIL: u32 = 2;
/// Wersja zapisywana, gdy playlista nie ma linii szczegółowej, zapisanych list ani opisów.
const FORMAT_VERSION_PLAIN: u32 = 1;
/// Zalecane rozszerzenie pliku.
pub const FILE_EXTENSION: &str = "tpplaylist";

const JSON_ENTRY: &str = "playlist.json";
const MAX_TITLE_CHARS: usize = 500;
const MAX_LABEL_CHARS: usize = 500;
const MAX_FILE_NAME_CHARS: usize = 255;

// ---------------------------------------------------------------------------------------------
// Dokument JSON
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Header {
    format: String,
    version: u32,
}

#[derive(Serialize, Deserialize)]
struct Doc {
    format: String,
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_version: Option<String>,
    name: String,
    #[serde(default)]
    items: Vec<ItemDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<LineDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    detail_lists: Vec<NamedLineDoc>,
}

#[derive(Serialize, Deserialize, Default)]
struct LineDoc {
    #[serde(default)]
    items: Vec<DetailItemDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<StartDoc>,
}

#[derive(Serialize, Deserialize)]
struct NamedLineDoc {
    #[serde(default)]
    name: String,
    #[serde(default)]
    items: Vec<DetailItemDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<StartDoc>,
}

#[derive(Serialize, Deserialize)]
struct DetailItemDoc {
    sha256: String,
    ext: String,
    #[serde(default)]
    original_name: String,
    #[serde(default)]
    size_bytes: u64,
    start: u64,
    end: u64,
    #[serde(default)]
    gap_ms: u32,
}

#[derive(Serialize, Deserialize)]
struct StartDoc {
    item: usize,
    at: u64,
}

#[derive(Serialize, Deserialize)]
struct ItemDoc {
    #[serde(default)]
    title: Option<String>,
    sha256: String,
    ext: String,
    #[serde(default)]
    original_name: String,
    #[serde(default)]
    size_bytes: u64,
    #[serde(default)]
    pauses: Vec<PauseDoc>,
    #[serde(default)]
    markers: Vec<MarkerDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<NoteDoc>,
}

#[derive(Serialize, Deserialize)]
struct NoteDoc {
    at: u64,
    #[serde(default)]
    text: String,
}

#[derive(Serialize, Deserialize)]
struct PauseDoc {
    at: u64,
    action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ms: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct MarkerDoc {
    at: u64,
    #[serde(default)]
    label: String,
    #[serde(default)]
    color: Option<u32>,
}

// ---------------------------------------------------------------------------------------------
// Typy publiczne
// ---------------------------------------------------------------------------------------------

/// Co trafia do pliku `.tpplaylist`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportMode {
    /// Tylko `playlist.json` (nazwy, kolejność, pauzy, znaczniki) – mały plik; nagrania
    /// dopasowywane po hashu przy imporcie.
    ModificationsOnly,
    /// Dodatkowo pliki audio (każde nagranie raz).
    WithRecordings,
}

/// Wynik eksportu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportReport {
    pub items: usize,
    /// Części linii szczegółowej i zapisanych list (łącznie).
    pub detail_items: usize,
    /// Zapisane listy fragmentów.
    pub detail_lists: usize,
    /// Opisy części (we wszystkich pozycjach).
    pub part_notes: usize,
    /// Liczba plików audio zapisanych w archiwum.
    pub recordings_included: usize,
    /// Hashe nagrań, których pliku brakowało w bibliotece (nie trafiły do archiwum).
    pub recordings_missing: Vec<String>,
}

/// Limity chroniące przed złośliwym lub błędnym plikiem (patrz opis modułu).
///
/// Eksport sprawdza dokument z domyślnymi limitami ([`ImportLimits::default`]) i odmawia
/// zapisu pliku, którego import by odrzucił ([`Error::PlaylistFileTooLarge`]) – kopia zrobiona
/// eksportem zawsze daje się wczytać. `max_json_bytes` mieści linię i [`MAX_DETAIL_LISTS`]
/// list po [`MAX_DETAIL_ITEMS`] części (zwykłe nazwy plików, zwarty JSON).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportLimits {
    pub max_archive_bytes: u64,
    pub max_entries: usize,
    pub max_json_bytes: u64,
    pub max_items: usize,
    /// Łączna liczba pauz i znaczników we wszystkich pozycjach.
    pub max_modifications: usize,
    pub max_recording_bytes: u64,
    pub max_total_recording_bytes: u64,
    /// Części jednej linii (szczegółowej albo zapisanej listy).
    pub max_detail_items: usize,
    /// Zapisane listy fragmentów.
    pub max_detail_lists: usize,
    /// Opisy części we wszystkich pozycjach razem (jednej pozycji – najwyżej
    /// [`MAX_PART_NOTES`]).
    pub max_part_notes: usize,
}

impl Default for ImportLimits {
    fn default() -> Self {
        const GIB: u64 = 1 << 30;
        Self {
            max_archive_bytes: 4 * GIB,
            max_entries: 10_000,
            // 201 linii × 1000 części × ok. 200 B (zwarty JSON) ≈ 40 MB, z zapasem.
            max_json_bytes: 64 << 20,
            max_items: 5_000,
            max_modifications: 500_000,
            max_recording_bytes: GIB,
            max_total_recording_bytes: 4 * GIB,
            max_detail_items: MAX_DETAIL_ITEMS,
            max_detail_lists: MAX_DETAIL_LISTS,
            max_part_notes: 100_000,
        }
    }
}

/// Nagranie, którego pliku nie ma w bibliotece po imporcie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingRecording {
    pub sha256: String,
    pub original_name: String,
}

/// Rzecz pominięta lub poprawiona podczas importu (import się udał).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportWarning {
    /// Pominięto nieprawidłową pauzę pozycji o tym numerze (od 0).
    InvalidPause { item: usize },
    /// Pominięto nieprawidłowy znacznik pozycji o tym numerze (od 0).
    InvalidMarker { item: usize },
    /// Treść nagrania z archiwum nie zgadza się z hashem – pominięto.
    RecordingCorrupt { sha256: String },
    /// Nagranie z archiwum przekracza limit rozmiaru – pominięto.
    RecordingTooLarge { sha256: String },
    /// Nagrania z archiwum nie dało się odczytać (np. zaszyfrowane) – pominięto.
    RecordingUnreadable { sha256: String },
    /// Pominięto nieprawidłową część linii (`list = None` – linia szczegółowa, inaczej numer
    /// zapisanej listy od 0; `item` – numer części od 0).
    InvalidDetailItem { list: Option<usize>, item: usize },
    /// Pominięto nieprawidłowy znacznik startu linii (`list` jak wyżej).
    InvalidDetailStart { list: Option<usize> },
    /// Zapisana lista bez poprawnej nazwy dostała nazwę zastępczą (`#<numer od 1>`).
    DetailListRenamed { list: usize },
    /// Pominięto nieprawidłowy opis części pozycji o tym numerze (od 0): pusty tekst albo
    /// kotwica poza zakresem nagrania.
    InvalidPartNote { item: usize },
}

/// Wynik importu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportReport {
    /// Nowa playlista (bez historii cofania).
    pub playlist: PlaylistId,
    pub name: String,
    pub items: usize,
    /// Części linii szczegółowej i zapisanych list (łącznie).
    pub detail_items: usize,
    pub detail_lists: usize,
    /// Opisy części (we wszystkich pozycjach).
    pub part_notes: usize,
    /// Nagrania skopiowane z archiwum do biblioteki.
    pub recordings_added: usize,
    /// Nagrania, które już były w bibliotece.
    pub recordings_present: usize,
    /// Nagrania bez pliku w bibliotece (do wskazania ręcznie – patrz opis modułu).
    pub missing: Vec<MissingRecording>,
    pub warnings: Vec<ImportWarning>,
}

// ---------------------------------------------------------------------------------------------
// Narzędzia
// ---------------------------------------------------------------------------------------------

fn zip_err(path: &Path, e: ZipError) -> Error {
    match e {
        ZipError::Io(e) => io_err(path, e),
        other => Error::InvalidPlaylistFile(other.to_string()),
    }
}

/// Błąd danych w środku archiwum (CRC, ucięty strumień) to uszkodzony plik, nie błąd dysku.
fn io_err(path: &Path, e: std::io::Error) -> Error {
    use std::io::ErrorKind::{InvalidData, UnexpectedEof};
    if matches!(e.kind(), InvalidData | UnexpectedEof) {
        Error::InvalidPlaylistFile(e.to_string())
    } else {
        Error::io(path, e)
    }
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

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Usuwa znaki sterujące, przycina spacje i długość (w znakach).
fn clean_text(s: &str, max_chars: usize) -> String {
    let cleaned: String = s.chars().filter(|c| !c.is_control()).collect();
    cleaned.trim().chars().take(max_chars).collect()
}

/// Nazwa wyłącznie do wyświetlania: ostatni element ścieżki, oczyszczony.
fn display_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    clean_text(last, MAX_FILE_NAME_CHARS)
}

fn audio_entry_name(sha: &str, kind: AudioKind) -> String {
    format!("audio/{sha}.{}", kind.extension())
}

fn unique_suffix() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Plik tymczasowy usuwany przy porzuceniu, chyba że został przeniesiony (`keep`).
struct TempFile {
    path: PathBuf,
    keep: bool,
}

impl TempFile {
    fn new(dir: &Path, prefix: &str) -> Self {
        Self {
            path: dir.join(format!(
                ".{prefix}-{}-{}.tmp",
                std::process::id(),
                unique_suffix()
            )),
            keep: false,
        }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Kopiuje z limitem bajtów, licząc hash. `Ok(None)` = źródło dłuższe niż `limit`.
fn copy_limited(
    src: &mut impl Read,
    dst: &mut impl Write,
    hasher: &mut Sha256,
    limit: u64,
) -> std::io::Result<Option<u64>> {
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => return Ok(Some(total)),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        total += n as u64;
        if total > limit {
            return Ok(None);
        }
        hasher.update(&buf[..n]);
        dst.write_all(&buf[..n])?;
    }
}

// ---------------------------------------------------------------------------------------------
// Eksport
// ---------------------------------------------------------------------------------------------

impl Store {
    /// Zapisuje playlistę do pliku `.tpplaylist` (ZIP). Plik powstaje obok docelowego pod nazwą
    /// tymczasową i jest przenoszony na miejsce po zakończeniu, więc przerwany eksport nie
    /// niszczy istniejącego pliku. Playlista i biblioteka nie są zmieniane.
    pub fn export_playlist(
        &self,
        playlist: PlaylistId,
        dest: &Path,
        mode: ExportMode,
    ) -> Result<ExportReport> {
        let record = self.playlist(playlist)?.ok_or(Error::NotFound {
            what: "playlista",
            id: playlist.0,
        })?;
        let items = self.items(playlist)?;

        let mut docs = Vec::with_capacity(items.len());
        // Nagrania do dołączenia, każde raz, w kolejności pierwszego użycia.
        let mut recordings: Vec<(String, AudioKind, PathBuf, u64)> = Vec::new();
        let mut missing = Vec::new();
        let mut part_notes = 0;
        for item in &items {
            let notes: Vec<NoteDoc> = self
                .part_notes(item.id)?
                .into_iter()
                .map(|n| NoteDoc {
                    at: n.at,
                    text: n.text,
                })
                .collect();
            part_notes += notes.len();
            let media = self.media(item.media)?.ok_or(Error::MediaNotFound)?;
            docs.push(ItemDoc {
                title: item.title.clone(),
                sha256: media.sha256.clone(),
                ext: media.kind.extension().to_owned(),
                original_name: media.original_name.clone(),
                size_bytes: media.size_bytes,
                pauses: self
                    .pause_overrides(item.id)?
                    .into_iter()
                    .map(|o| match o.action {
                        PauseAction::Skip => PauseDoc {
                            at: o.at,
                            action: "skip".into(),
                            ms: None,
                        },
                        PauseAction::Length { ms } => PauseDoc {
                            at: o.at,
                            action: "length".into(),
                            ms: Some(ms),
                        },
                    })
                    .collect(),
                markers: self
                    .markers(item.id)?
                    .into_iter()
                    .map(|m| MarkerDoc {
                        at: m.at,
                        label: m.label,
                        color: m.color,
                    })
                    .collect(),
                notes,
            });
            if mode == ExportMode::WithRecordings {
                self.want_recording(&media.sha256, Some(&media), &mut recordings, &mut missing);
            }
        }

        // Linia szczegółowa i zapisane listy (nagrania także spoza pozycji playlisty).
        let mut detail_items = 0;
        let mut line_doc = |rows: &[DetailRow]| -> Result<LineDoc> {
            let mut doc = LineDoc::default();
            for (i, row) in rows.iter().enumerate() {
                let media = self.media_by_hash(&row.sha256)?;
                if mode == ExportMode::WithRecordings {
                    self.want_recording(&row.sha256, media.as_ref(), &mut recordings, &mut missing);
                }
                doc.items.push(DetailItemDoc {
                    sha256: row.sha256.clone(),
                    ext: row.ext.clone(),
                    original_name: media
                        .as_ref()
                        .map_or_else(|| row.name.clone(), |m| m.original_name.clone()),
                    size_bytes: media.as_ref().map_or(0, |m| m.size_bytes),
                    start: row.start,
                    end: row.end,
                    gap_ms: row.gap_ms,
                });
                if let Some(at) = row.start_at {
                    doc.start = Some(StartDoc { item: i, at });
                }
            }
            detail_items += rows.len();
            Ok(doc)
        };
        let working = read_detail_rows(self.conn(), playlist)?;
        let detail = if working.is_empty() {
            None
        } else {
            Some(line_doc(&working)?)
        };
        let mut detail_lists = Vec::new();
        for list in read_list_rows_of(self.conn(), playlist)? {
            let line = line_doc(&read_list_rows(self.conn(), list.id)?)?;
            detail_lists.push(NamedLineDoc {
                name: list.name,
                items: line.items,
                start: line.start,
            });
        }
        let version = if part_notes > 0 {
            FORMAT_VERSION
        } else if detail.is_some() || !detail_lists.is_empty() {
            FORMAT_VERSION_DETAIL
        } else {
            FORMAT_VERSION_PLAIN
        };
        let lists_count = detail_lists.len();
        let doc = Doc {
            format: FORMAT_NAME.into(),
            version,
            app_version: Some(env!("CARGO_PKG_VERSION").into()),
            name: record.name,
            items: docs,
            detail,
            detail_lists,
        };

        // Zwarty JSON (mniejszy niż „ładny”; import czyta oba). Plik, którego import by
        // odrzucił, nie powstaje.
        let json = serde_json::to_vec(&doc)
            .map_err(|e| Error::InvalidData(format!("zapis playlisty: {e}")))?;
        check_export_limits(&doc, json.len(), &recordings, &ImportLimits::default())?;

        let file_name = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "playlist".into());
        let dir = match dest.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let mut tmp = TempFile::new(&dir, &format!("{file_name}-export"));
        write_archive(&tmp.path, &json, &recordings)?;
        std::fs::rename(&tmp.path, dest).map_err(|e| Error::io(dest, e))?;
        tmp.keep = true;

        Ok(ExportReport {
            items: items.len(),
            detail_items,
            detail_lists: lists_count,
            part_notes,
            recordings_included: recordings.len(),
            recordings_missing: missing,
        })
    }
}

impl Store {
    /// Dopisuje nagranie do archiwum (każde raz) albo do listy brakujących plików.
    fn want_recording(
        &self,
        sha: &str,
        media: Option<&MediaRecord>,
        recordings: &mut Vec<(String, AudioKind, PathBuf, u64)>,
        missing: &mut Vec<String>,
    ) {
        if recordings.iter().any(|r| r.0 == sha) || missing.iter().any(|m| m == sha) {
            return;
        }
        match media {
            Some(m) if self.media_path(m).is_file() => {
                recordings.push((m.sha256.clone(), m.kind, self.media_path(m), m.size_bytes));
            }
            _ => missing.push(sha.to_owned()),
        }
    }
}

/// Sprawdza, że import z `limits` przyjmie eksportowany dokument (te same granice, które
/// sprawdza [`read_doc`] i [`validate`], oraz rozmiar archiwum).
fn check_export_limits(
    doc: &Doc,
    json_bytes: usize,
    recordings: &[(String, AudioKind, PathBuf, u64)],
    limits: &ImportLimits,
) -> Result<()> {
    let too_large = |what| Err(Error::PlaylistFileTooLarge(what));
    let json_bytes = json_bytes as u64;
    if json_bytes > limits.max_json_bytes {
        return too_large(JSON_ENTRY);
    }
    if doc.items.len() > limits.max_items {
        return too_large("liczba pozycji");
    }
    let modifications = doc.items.iter().fold(0usize, |n, it| {
        n.saturating_add(it.pauses.len() + it.markers.len())
    });
    if modifications > limits.max_modifications {
        return too_large("liczba pauz i znaczników");
    }
    let notes = doc
        .items
        .iter()
        .fold(0usize, |n, it| n.saturating_add(it.notes.len()));
    if notes > limits.max_part_notes || doc.items.iter().any(|it| it.notes.len() > MAX_PART_NOTES) {
        return too_large("liczba opisów części");
    }
    if doc.detail_lists.len() > limits.max_detail_lists {
        return too_large("liczba zapisanych list");
    }
    let longest = doc
        .detail_lists
        .iter()
        .map(|l| l.items.len())
        .chain(doc.detail.iter().map(|d| d.items.len()))
        .max()
        .unwrap_or(0);
    if longest > limits.max_detail_items {
        return too_large("liczba części linii szczegółowej");
    }
    if recordings.len().saturating_add(1) > limits.max_entries {
        return too_large("liczba wpisów archiwum");
    }
    // Rozmiar archiwum: dokument (górne oszacowanie – w archiwum jest skompresowany),
    // nagrania i nagłówki wpisów.
    let archive = recordings
        .iter()
        .fold(json_bytes.saturating_add(4096), |n, r| {
            n.saturating_add(r.3).saturating_add(512)
        });
    if archive > limits.max_archive_bytes {
        return too_large("rozmiar pliku");
    }
    Ok(())
}

fn write_archive(
    path: &Path,
    json: &[u8],
    recordings: &[(String, AudioKind, PathBuf, u64)],
) -> Result<()> {
    let file = File::create(path).map_err(|e| Error::io(path, e))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    zip.start_file(
        JSON_ENTRY,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|e| zip_err(path, e))?;
    zip.write_all(json).map_err(|e| Error::io(path, e))?;

    for (sha, kind, src, size) in recordings {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(*size >= u64::from(u32::MAX) / 2);
        zip.start_file(audio_entry_name(sha, *kind), options)
            .map_err(|e| zip_err(path, e))?;
        let mut input = BufReader::new(File::open(src).map_err(|e| Error::io(src, e))?);
        std::io::copy(&mut input, &mut zip).map_err(|e| Error::io(src, e))?;
    }
    let writer = zip.finish().map_err(|e| zip_err(path, e))?;
    let file = writer
        .into_inner()
        .map_err(|e| Error::io(path, e.into_error()))?;
    file.sync_all().map_err(|e| Error::io(path, e))?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------------------------

/// Zwalidowana pozycja gotowa do wstawienia.
struct PlannedItem {
    title: Option<String>,
    media: usize,
    overrides: Vec<PauseOverride>,
    markers: Vec<NewMarker>,
    /// Opisy części (kotwice jeszcze nieprzycięte do długości nagrania).
    notes: Vec<PartNote>,
}

/// Zwalidowane nagranie opisane w pliku (każdy hash raz).
struct MediaSpec {
    sha: String,
    kind: AudioKind,
    name: String,
}

/// Zwalidowana część linii.
struct PlannedDetail {
    media: usize,
    range: FrameRange,
    gap_ms: u32,
    /// Numer części w pliku (od 0) – do ostrzeżeń.
    source: usize,
}

/// Zwalidowana linia: części i znacznik startu (numer części w `items`, ramka).
#[derive(Default)]
struct PlannedLine {
    items: Vec<PlannedDetail>,
    start: Option<(usize, u64)>,
}

struct Plan {
    name: String,
    items: Vec<PlannedItem>,
    media: Vec<MediaSpec>,
    detail: PlannedLine,
    lists: Vec<(String, PlannedLine)>,
    warnings: Vec<ImportWarning>,
}

impl Store {
    /// Importuje `.tpplaylist` z domyślnymi limitami ([`ImportLimits::default`]) jako nową
    /// playlistę. Patrz opis modułu: bezpieczeństwo i dopasowanie nagrań.
    ///
    /// Wpisy nagrań, playlista i pozycje powstają w jednej transakcji, bez historii cofania
    /// (import nie jest krokiem cofania). Przy błędzie nie zostaje ani playlista, ani nowe
    /// nagrania, ani ich pliki. Rozmiar nagrania w bazie to rzeczywisty rozmiar pliku, nie
    /// `size_bytes` z `playlist.json`.
    pub fn import_playlist(&mut self, path: &Path) -> Result<ImportReport> {
        self.import_playlist_with(path, &ImportLimits::default())
    }

    pub fn import_playlist_with(
        &mut self,
        path: &Path,
        limits: &ImportLimits,
    ) -> Result<ImportReport> {
        let file = File::open(path).map_err(|e| Error::io(path, e))?;
        let len = file.metadata().map_err(|e| Error::io(path, e))?.len();
        if len > limits.max_archive_bytes {
            return Err(Error::PlaylistFileTooLarge("rozmiar pliku"));
        }
        let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|e| zip_err(path, e))?;
        if zip.len() > limits.max_entries {
            return Err(Error::PlaylistFileTooLarge("liczba wpisów archiwum"));
        }
        let doc = read_doc(&mut zip, path, limits)?;
        let fallback_name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let plan = validate(doc, &fallback_name, limits)?;

        let mut placed: Vec<PathBuf> = Vec::new();
        let result = self.import_plan(&mut zip, path, limits, plan, &mut placed);
        if result.is_err() {
            // Transakcja wycofana – pliki położone przez ten import też znikają.
            for p in &placed {
                let _ = std::fs::remove_file(p);
            }
        }
        result
    }

    /// Import w trzech etapach (przegląd Fazy 7, D5/D6):
    /// 1. nagrania nieobecne w bibliotece są wypakowywane do plików tymczasowych i sprawdzane
    ///    (hash, limity) – baza bez zmian;
    /// 2. sprawdzone pliki trafiają pod nazwy `<sha256>.<ext>`; ścieżki plików, których
    ///    wcześniej nie było, trafiają do `placed` (wołający usuwa je przy błędzie);
    /// 3. jedna transakcja: wpisy `media` (rozmiar = rzeczywisty rozmiar pliku, bez pliku 0),
    ///    playlista i pozycje z modyfikacjami, bez historii cofania.
    fn import_plan(
        &self,
        zip: &mut ZipArchive<BufReader<File>>,
        path: &Path,
        limits: &ImportLimits,
        plan: Plan,
        placed: &mut Vec<PathBuf>,
    ) -> Result<ImportReport> {
        let Plan {
            name,
            items,
            media,
            detail,
            lists,
            mut warnings,
        } = plan;

        // 1. Dopasowanie i wypakowanie.
        let mut resolved = Vec::with_capacity(media.len());
        let mut recordings_added = 0;
        let mut recordings_present = 0;
        let mut missing = Vec::new();
        let mut total_bytes = 0u64;
        for spec in &media {
            let existing = self.media_by_hash(&spec.sha)?;
            if let Some(rec) = &existing {
                if self.media_path(rec).is_file() {
                    recordings_present += 1;
                    resolved.push(Resolved {
                        existing: Some(rec.id),
                        target: None,
                        file: None,
                    });
                    continue;
                }
            }
            // Nagranie nieobecne (albo wpis bez pliku): spróbuj wziąć je z archiwum.
            let file = extract_recording(
                self,
                zip,
                path,
                spec,
                limits,
                &mut total_bytes,
                &mut warnings,
            )?;
            if file.is_some() {
                recordings_added += 1;
            } else {
                missing.push(MissingRecording {
                    sha256: spec.sha.clone(),
                    original_name: existing
                        .as_ref()
                        .map_or_else(|| spec.name.clone(), |r| r.original_name.clone()),
                });
            }
            let target = match &existing {
                Some(rec) => self.media_path(rec),
                None => self.dirs().library_dir().join(format!(
                    "{}.{}",
                    spec.sha,
                    spec.kind.extension()
                )),
            };
            resolved.push(Resolved {
                existing: existing.map(|r| r.id),
                target: Some(target),
                file,
            });
        }

        // 2. Pliki na miejsce (przed transakcją: przerwanie zostawia najwyżej plik bez wpisu,
        //    który ponowny import tej treści wykorzysta).
        let mut sizes = Vec::with_capacity(resolved.len());
        for r in &mut resolved {
            let size = match (r.file.take(), &r.target) {
                (Some(extracted), Some(target)) => {
                    let fresh = !target.exists();
                    place_file(extracted.tmp, target)?;
                    if fresh {
                        placed.push(target.clone());
                    }
                    Some(extracted.size)
                }
                _ => None,
            };
            sizes.push(size);
        }

        // 3. Jedna transakcja.
        let tx = Transaction::new_unchecked(self.conn(), TransactionBehavior::Immediate)?;
        let mut ids = Vec::with_capacity(resolved.len());
        for ((spec, r), size) in media.iter().zip(&resolved).zip(&sizes) {
            let id = match (r.existing, size) {
                (Some(id), Some(size)) => {
                    tx.execute(
                        "UPDATE media SET size_bytes = ?1 WHERE id = ?2",
                        params![size_to_sql(*size)?, id.0],
                    )?;
                    id
                }
                (Some(id), None) => id,
                (None, size) => insert_media(&tx, spec, size.unwrap_or(0))?,
            };
            ids.push(id);
        }
        let playlist = insert_playlist(&tx, &name)?;
        let item_count = items.len();
        let mut run = Run::default();
        // Długości nagrań: zakresy części i kotwice opisów przycinane do znanej długości (D2).
        let line_media = read_line_media(&tx, &ids)?;
        let mut part_notes = 0;
        for (index, it) in items.into_iter().enumerate() {
            Edit::AddItem {
                media: ids[it.media],
                title: it.title,
                index: None,
                overrides: it.overrides,
                markers: it.markers,
            }
            .run(&tx, playlist, &mut run)?;
            let item = *run
                .created_items
                .last()
                .ok_or(Error::InvalidData("import: brak nowej pozycji".into()))?;
            let total = line_media[it.media].total;
            for note in it.notes {
                if total.is_some_and(|t| note.at >= t) {
                    warnings.push(ImportWarning::InvalidPartNote { item: index });
                    continue;
                }
                write_part_note(&tx, item, note.at, Some(&note.text))?;
                part_notes += 1;
            }
        }
        // Linia i zapisane listy: wstawianie wsadowe (przygotowane zapytania, pozycje 0..n,
        // bez ponownego czytania linii) – czas liniowy w liczbie części (przegląd Fazy 9, D1).
        if lists.len() > MAX_DETAIL_LISTS {
            return Err(Error::DetailLimit("liczba zapisanych list"));
        }
        let now = now_ms();
        let mut detail_items = 0;
        let lists_count = lists.len();
        for (position, (list_name, line)) in lists.into_iter().enumerate() {
            let line = fit_line(line, &line_media, Some(position), &mut warnings);
            let list = insert_list(&tx, playlist, &list_name, position, now)?;
            detail_items += insert_line(&tx, playlist, Some(list), &line, &line_media, now)?;
        }
        let detail = fit_line(detail, &line_media, None, &mut warnings);
        detail_items += insert_line(&tx, playlist, None, &detail, &line_media, now)?;
        // Import nie jest krokiem cofania – zmiany nie trafiają do `undo_log`.
        tx.commit()?;

        Ok(ImportReport {
            playlist,
            name,
            items: item_count,
            detail_items,
            detail_lists: lists_count,
            part_notes,
            recordings_added,
            recordings_present,
            missing,
            warnings,
        })
    }
}

/// Kolumny nagrania przepisywane do części linii i jego znana długość.
struct LineMedia {
    sha256: String,
    ext: String,
    name: String,
    /// Długość w ramkach źródła, gdy biblioteka ją zna.
    total: Option<u64>,
}

/// Opisy nagrań `ids` (w tej samej kolejności) – każde jednym zapytaniem.
fn read_line_media(conn: &Connection, ids: &[MediaId]) -> Result<Vec<LineMedia>> {
    let mut st = conn.prepare_cached(
        "SELECT sha256, ext, original_name, duration_ms, sample_rate FROM media WHERE id = ?1",
    )?;
    ids.iter()
        .map(|id| {
            let (sha256, ext, name, duration, rate) = st.query_row([id.0], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            })?;
            Ok(LineMedia {
                sha256,
                ext,
                name,
                total: known_total_frames(duration, rate),
            })
        })
        .collect()
}

/// Przycina części do znanej długości nagrań. Część zaczynająca się za końcem nagrania jest
/// pomijana ([`ImportWarning::InvalidDetailItem`]), znacznik startu poza swoją częścią po
/// przycięciu też ([`ImportWarning::InvalidDetailStart`]).
fn fit_line(
    line: PlannedLine,
    media: &[LineMedia],
    list: Option<usize>,
    warnings: &mut Vec<ImportWarning>,
) -> PlannedLine {
    let mut out = PlannedLine {
        items: Vec::with_capacity(line.items.len()),
        start: None,
    };
    for (i, d) in line.items.into_iter().enumerate() {
        let marker = line.start.filter(|&(k, _)| k == i).map(|(_, at)| at);
        match d.range.fit(media[d.media].total) {
            Some(range) => {
                match marker {
                    Some(at) if range.contains(at) => out.start = Some((out.items.len(), at)),
                    Some(_) => warnings.push(ImportWarning::InvalidDetailStart { list }),
                    None => {}
                }
                out.items.push(PlannedDetail { range, ..d });
            }
            None => {
                warnings.push(ImportWarning::InvalidDetailItem {
                    list,
                    item: d.source,
                });
                if marker.is_some() {
                    warnings.push(ImportWarning::InvalidDetailStart { list });
                }
            }
        }
    }
    out
}

/// Nowa zapisana lista fragmentów nowej playlisty.
fn insert_list(
    conn: &Connection,
    playlist: PlaylistId,
    name: &str,
    position: usize,
    now: i64,
) -> Result<DetailListId> {
    conn.prepare_cached(
        "INSERT INTO detail_list (playlist_id, name, position, created_at)
         VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![playlist.0, name, position as i64, now])?;
    Ok(DetailListId(conn.last_insert_rowid()))
}

/// Wstawia zwalidowaną linię jednym przebiegiem do pustej linii roboczej (`list = None`) albo
/// zapisanej listy; zwraca liczbę części.
fn insert_line(
    conn: &Connection,
    playlist: PlaylistId,
    list: Option<DetailListId>,
    line: &PlannedLine,
    media: &[LineMedia],
    now: i64,
) -> Result<usize> {
    if line.items.len() > MAX_DETAIL_ITEMS {
        return Err(Error::DetailLimit("liczba części linii"));
    }
    let mut st = conn.prepare_cached(
        "INSERT INTO detail_item (playlist_id, list_id, position, media_sha256, media_ext,
             media_name, start_frame, end_frame, gap_after_ms, start_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    for (position, d) in line.items.iter().enumerate() {
        let m = &media[d.media];
        let start_at = line
            .start
            .filter(|&(k, _)| k == position)
            .map(|(_, at)| frame_to_sql(at))
            .transpose()?;
        st.execute(params![
            playlist.0,
            list.map(|l| l.0),
            position as i64,
            m.sha256,
            m.ext,
            m.name,
            frame_to_sql(d.range.start)?,
            frame_to_sql(d.range.end)?,
            d.gap_ms,
            start_at,
            now
        ])?;
    }
    Ok(line.items.len())
}

/// Nagranie z pliku po dopasowaniu do biblioteki.
struct Resolved {
    /// Wpis w bazie (`None` – nowe nagranie).
    existing: Option<MediaId>,
    /// Docelowy plik w bibliotece (`None` – plik już jest).
    target: Option<PathBuf>,
    /// Sprawdzony plik z archiwum.
    file: Option<Extracted>,
}

/// Nagranie wypakowane z archiwum i sprawdzone.
struct Extracted {
    tmp: TempFile,
    /// Rzeczywisty rozmiar w bajtach (a nie `size_bytes` z `playlist.json`).
    size: u64,
}

fn size_to_sql(size: u64) -> Result<i64> {
    i64::try_from(size).map_err(|_| Error::InvalidData("plik za duży".into()))
}

fn read_doc(
    zip: &mut ZipArchive<BufReader<File>>,
    path: &Path,
    limits: &ImportLimits,
) -> Result<Doc> {
    let mut entry = zip.by_name(JSON_ENTRY).map_err(|e| match e {
        ZipError::FileNotFound => Error::InvalidPlaylistFile(format!("brak {JSON_ENTRY}")),
        e => zip_err(path, e),
    })?;
    if entry.size() > limits.max_json_bytes {
        return Err(Error::PlaylistFileTooLarge(JSON_ENTRY));
    }
    let mut buf = Vec::new();
    (&mut entry)
        .take(limits.max_json_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| io_err(path, e))?;
    if buf.len() as u64 > limits.max_json_bytes {
        return Err(Error::PlaylistFileTooLarge(JSON_ENTRY));
    }
    let bad = |e: serde_json::Error| Error::InvalidPlaylistFile(format!("{JSON_ENTRY}: {e}"));
    let header: Header = serde_json::from_slice(&buf).map_err(bad)?;
    if header.format != FORMAT_NAME {
        return Err(Error::InvalidPlaylistFile(
            "to nie jest plik playlisty".into(),
        ));
    }
    if header.version == 0 {
        return Err(Error::InvalidPlaylistFile("wersja formatu 0".into()));
    }
    if header.version > FORMAT_VERSION {
        return Err(Error::PlaylistFileTooNew {
            found: header.version,
            supported: FORMAT_VERSION,
        });
    }
    serde_json::from_slice(&buf).map_err(bad)
}

fn validate(doc: Doc, fallback_name: &str, limits: &ImportLimits) -> Result<Plan> {
    if doc.items.len() > limits.max_items {
        return Err(Error::PlaylistFileTooLarge("liczba pozycji"));
    }
    let name = normalize_playlist_name(&clean_text(&doc.name, 10_000))
        .or_else(|_| normalize_playlist_name(&clean_text(fallback_name, 200)))
        .or_else(|_| normalize_playlist_name("playlist"))?;

    let mut warnings = Vec::new();
    let mut media: Vec<MediaSpec> = Vec::new();
    let mut by_hash: HashMap<String, usize> = HashMap::new();
    let mut items = Vec::with_capacity(doc.items.len());
    let mut modifications = 0usize;
    let mut notes_total = 0usize;

    if doc.detail_lists.len() > limits.max_detail_lists {
        return Err(Error::PlaylistFileTooLarge("liczba zapisanych list"));
    }
    let too_long = |line_items: usize| line_items > limits.max_detail_items;
    if doc.detail.as_ref().is_some_and(|d| too_long(d.items.len()))
        || doc.detail_lists.iter().any(|l| too_long(l.items.len()))
    {
        return Err(Error::PlaylistFileTooLarge(
            "liczba części linii szczegółowej",
        ));
    }

    for (index, it) in doc.items.into_iter().enumerate() {
        modifications = modifications
            .saturating_add(it.pauses.len())
            .saturating_add(it.markers.len());
        if modifications > limits.max_modifications {
            return Err(Error::PlaylistFileTooLarge("liczba pauz i znaczników"));
        }
        notes_total = notes_total.saturating_add(it.notes.len());
        if notes_total > limits.max_part_notes || it.notes.len() > MAX_PART_NOTES {
            return Err(Error::PlaylistFileTooLarge("liczba opisów części"));
        }
        let media_index = register_media(
            &mut media,
            &mut by_hash,
            &it.sha256,
            &it.ext,
            &it.original_name,
            &format!("pozycja {index}"),
        )?;

        // Ostatnia pauza dla danej ramki wygrywa (klucz bazy: pozycja + ramka).
        let mut pauses: BTreeMap<u64, PauseAction> = BTreeMap::new();
        for p in it.pauses {
            let action = match (p.action.as_str(), p.ms) {
                ("skip", _) => Some(PauseAction::Skip),
                ("length", Some(ms)) => Some(PauseAction::Length { ms }),
                _ => None,
            };
            match action {
                Some(a) if p.at <= i64::MAX as u64 => {
                    pauses.insert(p.at, a);
                }
                _ => warnings.push(ImportWarning::InvalidPause { item: index }),
            }
        }
        let mut markers = Vec::with_capacity(it.markers.len());
        for m in it.markers {
            if m.at > i64::MAX as u64 {
                warnings.push(ImportWarning::InvalidMarker { item: index });
                continue;
            }
            markers.push(NewMarker {
                at: m.at,
                label: clean_text(&m.label, MAX_LABEL_CHARS),
                color: m.color.filter(|c| *c <= 0x00FF_FFFF),
            });
        }
        // Ostatni opis dla danej ramki wygrywa (klucz bazy: pozycja + ramka).
        let mut notes: BTreeMap<u64, String> = BTreeMap::new();
        for n in it.notes {
            match normalize_part_note(&n.text) {
                Some(text) if PartNote::anchor_is_valid(n.at) => {
                    notes.insert(n.at, text);
                }
                _ => warnings.push(ImportWarning::InvalidPartNote { item: index }),
            }
        }
        let title = it
            .title
            .map(|t| clean_text(&t, MAX_TITLE_CHARS))
            .filter(|t| !t.is_empty());
        items.push(PlannedItem {
            title,
            media: media_index,
            overrides: pauses
                .into_iter()
                .map(|(at, action)| PauseOverride { at, action })
                .collect(),
            markers,
            notes: notes
                .into_iter()
                .map(|(at, text)| PartNote { at, text })
                .collect(),
        });
    }
    let detail = match doc.detail {
        Some(d) => plan_line(
            d.items,
            d.start,
            None,
            &mut media,
            &mut by_hash,
            &mut warnings,
        )?,
        None => PlannedLine::default(),
    };
    let mut lists = Vec::with_capacity(doc.detail_lists.len());
    for (i, l) in doc.detail_lists.into_iter().enumerate() {
        let line = plan_line(
            l.items,
            l.start,
            Some(i),
            &mut media,
            &mut by_hash,
            &mut warnings,
        )?;
        let name = normalize_detail_list_name(&clean_text(&l.name, 10_000)).unwrap_or_else(|_| {
            warnings.push(ImportWarning::DetailListRenamed { list: i });
            format!("#{}", i + 1)
        });
        lists.push((name, line));
    }
    Ok(Plan {
        name,
        items,
        media,
        detail,
        lists,
        warnings,
    })
}

/// Sprawdza opis nagrania (hash, rozszerzenie – wideo odrzuca cały plik) i zwraca jego numer
/// w `media` (każdy hash raz).
fn register_media(
    media: &mut Vec<MediaSpec>,
    by_hash: &mut HashMap<String, usize>,
    sha256: &str,
    ext: &str,
    original_name: &str,
    what: &str,
) -> Result<usize> {
    if !is_sha256_hex(sha256) {
        return Err(Error::InvalidPlaylistFile(format!(
            "{what}: nieprawidłowy hash"
        )));
    }
    let sha = sha256.to_ascii_lowercase();
    // Wideo i nieznane formaty odrzucają cały plik (tylko dźwięk).
    let kind = AudioKind::from_extension(ext).map_err(|e| match e {
        Error::UnsupportedFormat(ext) => Error::InvalidPlaylistFile(format!(
            "{what}: nieobsługiwane rozszerzenie {:?}",
            clean_text(&ext, 16)
        )),
        other => other,
    })?;
    Ok(*by_hash.entry(sha.clone()).or_insert_with(|| {
        let mut name = display_name(original_name);
        if name.is_empty() {
            name = format!("{}.{}", &sha[..8], kind.extension());
        }
        media.push(MediaSpec {
            sha: sha.clone(),
            kind,
            name,
        });
        media.len() - 1
    }))
}

/// Waliduje linię: nieprawidłowe części i znacznik startu są pomijane z ostrzeżeniem.
fn plan_line(
    items: Vec<DetailItemDoc>,
    start: Option<StartDoc>,
    list: Option<usize>,
    media: &mut Vec<MediaSpec>,
    by_hash: &mut HashMap<String, usize>,
    warnings: &mut Vec<ImportWarning>,
) -> Result<PlannedLine> {
    let what = match list {
        None => "linia szczegółowa".to_owned(),
        Some(i) => format!("lista fragmentów {i}"),
    };
    let mut line = PlannedLine::default();
    // Numer części w pliku → numer w `line.items` (pominięte części nie mają numeru).
    let mut kept: Vec<Option<usize>> = Vec::with_capacity(items.len());
    for (i, d) in items.into_iter().enumerate() {
        let media_index = register_media(
            media,
            by_hash,
            &d.sha256,
            &d.ext,
            &d.original_name,
            &format!("{what}, część {i}"),
        )?;
        match FrameRange::new(d.start, d.end) {
            Some(range) if d.gap_ms <= MAX_GAP_MS => {
                kept.push(Some(line.items.len()));
                line.items.push(PlannedDetail {
                    media: media_index,
                    range,
                    gap_ms: d.gap_ms,
                    source: i,
                });
            }
            _ => {
                kept.push(None);
                warnings.push(ImportWarning::InvalidDetailItem { list, item: i });
            }
        }
    }
    if let Some(s) = start {
        let target = kept.get(s.item).copied().flatten();
        match target {
            Some(k) if line.items[k].range.contains(s.at) => line.start = Some((k, s.at)),
            _ => warnings.push(ImportWarning::InvalidDetailStart { list }),
        }
    }
    Ok(line)
}

/// Czyta `audio/<hash>.<ext>` z archiwum do pliku tymczasowego w bibliotece, weryfikując hash
/// i limity. `Ok(None)` = nagrania nie ma lub nie nadaje się do użycia (ostrzeżenie, jeśli było
/// w archiwum).
fn extract_recording(
    store: &Store,
    zip: &mut ZipArchive<BufReader<File>>,
    path: &Path,
    spec: &MediaSpec,
    limits: &ImportLimits,
    total: &mut u64,
    warnings: &mut Vec<ImportWarning>,
) -> Result<Option<Extracted>> {
    let Some(index) = zip.index_for_name(&audio_entry_name(&spec.sha, spec.kind)) else {
        return Ok(None);
    };
    let sha = spec.sha.clone();
    let mut entry = match zip.by_index(index) {
        Ok(e) if !e.is_dir() => e,
        Ok(_) => return Ok(None),
        Err(ZipError::Io(e)) => return Err(io_err(path, e)),
        Err(_) => {
            warnings.push(ImportWarning::RecordingUnreadable { sha256: sha });
            return Ok(None);
        }
    };
    let budget = limits
        .max_recording_bytes
        .min(limits.max_total_recording_bytes.saturating_sub(*total));
    if entry.size() > budget {
        warnings.push(ImportWarning::RecordingTooLarge { sha256: sha });
        return Ok(None);
    }

    let lib = store.dirs().library_dir();
    std::fs::create_dir_all(&lib).map_err(|e| Error::io(&lib, e))?;
    let tmp = TempFile::new(&lib, "playlist-import");
    let mut out = BufWriter::new(File::create(&tmp.path).map_err(|e| Error::io(&tmp.path, e))?);
    let mut hasher = Sha256::new();
    let copied = copy_limited(&mut entry, &mut out, &mut hasher, budget);
    let copied = match copied {
        Ok(c) => c,
        Err(e) if matches!(e.kind(), std::io::ErrorKind::InvalidData) => {
            warnings.push(ImportWarning::RecordingCorrupt { sha256: sha });
            return Ok(None);
        }
        Err(e) => return Err(io_err(path, e)),
    };
    let Some(size) = copied else {
        // Wpis większy niż zadeklarowano w nagłówku (zip bomb) albo ponad budżet.
        warnings.push(ImportWarning::RecordingTooLarge { sha256: sha });
        return Ok(None);
    };
    let file = out
        .into_inner()
        .map_err(|e| Error::io(&tmp.path, e.into_error()))?;
    file.sync_all().map_err(|e| Error::io(&tmp.path, e))?;
    drop(file);
    if to_hex(&hasher.finalize()) != spec.sha {
        warnings.push(ImportWarning::RecordingCorrupt { sha256: sha });
        return Ok(None);
    }
    *total += size;
    Ok(Some(Extracted { tmp, size }))
}

/// Przenosi zweryfikowany plik tymczasowy na miejsce w bibliotece.
fn place_file(mut tmp: TempFile, target: &Path) -> Result<()> {
    std::fs::rename(&tmp.path, target).map_err(|e| Error::io(target, e))?;
    tmp.keep = true;
    Ok(())
}

/// Nowy wpis nagrania; `size` – rzeczywisty rozmiar pliku (0, gdy pliku nie ma; uzupełni go
/// [`Store::import_file`] tej treści).
fn insert_media(conn: &Connection, spec: &MediaSpec, size: u64) -> Result<MediaId> {
    conn.execute(
        "INSERT INTO media (sha256, ext, original_name, size_bytes, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            spec.sha,
            spec.kind.extension(),
            spec.name,
            size_to_sql(size)?,
            now_ms()
        ],
    )?;
    Ok(MediaId(conn.last_insert_rowid()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part() -> DetailItemDoc {
        DetailItemDoc {
            sha256: "a".repeat(64),
            ext: "mp3".into(),
            original_name: "a.mp3".into(),
            size_bytes: 1,
            start: 0,
            end: 10,
            gap_ms: 0,
        }
    }

    fn doc(lists: usize, parts: usize) -> Doc {
        Doc {
            format: FORMAT_NAME.into(),
            version: FORMAT_VERSION,
            app_version: None,
            name: "p".into(),
            items: Vec::new(),
            detail: Some(LineDoc {
                items: (0..parts).map(|_| part()).collect(),
                start: None,
            }),
            detail_lists: (0..lists)
                .map(|_| NamedLineDoc {
                    name: "L".into(),
                    items: (0..parts).map(|_| part()).collect(),
                    start: None,
                })
                .collect(),
        }
    }

    #[test]
    fn eksport_odmawia_pliku_ktorego_import_by_nie_przyjal() {
        let limits = ImportLimits {
            max_json_bytes: 1_000,
            max_detail_items: 3,
            max_detail_lists: 2,
            max_entries: 3,
            max_archive_bytes: 10_000,
            ..ImportLimits::default()
        };
        let rec = |size| ("a".repeat(64), AudioKind::Mp3, PathBuf::from("a.mp3"), size);
        let ok = doc(2, 3);
        assert!(check_export_limits(&ok, 1_000, &[rec(10)], &limits).is_ok());
        let too_large = |r: Result<()>| matches!(r, Err(Error::PlaylistFileTooLarge(_)));
        assert!(too_large(check_export_limits(&ok, 1_001, &[], &limits)));
        assert!(too_large(check_export_limits(&doc(3, 1), 10, &[], &limits)));
        assert!(too_large(check_export_limits(&doc(1, 4), 10, &[], &limits)));
        assert!(too_large(check_export_limits(
            &ok,
            10,
            &[rec(1), rec(1), rec(1)],
            &limits
        )));
        assert!(too_large(check_export_limits(
            &ok,
            10,
            &[rec(9_000)],
            &limits
        )));
    }

    #[test]
    fn domyslny_limit_dokumentu_miesci_wszystkie_linie_i_listy() {
        // Linia + MAX_DETAIL_LISTS list po MAX_DETAIL_ITEMS części ze zwykłymi nazwami.
        let mut d = doc(MAX_DETAIL_LISTS, MAX_DETAIL_ITEMS);
        for l in d.detail_lists.iter_mut() {
            for p in l.items.iter_mut() {
                p.original_name = "Lekcja 12 – rozmowa przy stole (nagranie).mp3".into();
                p.size_bytes = 123_456_789;
                p.start = 12_345_678_901;
                p.end = 12_345_678_999;
                p.gap_ms = 600_000;
            }
        }
        let json = serde_json::to_vec(&d).unwrap();
        assert!(check_export_limits(&d, json.len(), &[], &ImportLimits::default()).is_ok());
    }
}
