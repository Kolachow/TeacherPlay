//! Linia szczegółowa playlisty i zapisane listy fragmentów (PLAN.md §13): odczyt, stan
//! nagrań, plan odtwarzania i przejęcie fragmentu z wersji 1.0.
//!
//! Model jest w [`tp_core::detail`]. Każda playlista ma własną roboczą linię i własne
//! zapisane listy fragmentów (tabele `detail_item`, `detail_list`, migracja 3). Zapisana
//! lista to **kopia** linii – późniejsze zmiany linii jej nie zmieniają, dopóki użytkownik nie
//! użyje „zastąp”. Zmiany idą wyłącznie przez komendy ([`crate::Command::detail_add`],
//! [`crate::Command::detail_list_save`] i inne), więc każda jest jednym krokiem cofania
//! w historii playlisty i przetrwa restart.
//!
//! Nagranie części jest wskazane hashem treści, nie wierszem `media`:
//! - usunięcie pozycji z playlisty nie zmienia linii (nagranie zostaje w bibliotece);
//! - usunięcie nagrania z biblioteki albo brak pliku → [`RecordingState`] inny niż
//!   `Ready`; część zostaje w linii, przy odtwarzaniu jest pomijana
//!   ([`Store::detail_sequence`]), a ponowny import pliku o tej treści ją przywraca.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use tp_core::detail::duration_ms_to_frames;
use tp_core::{
    plan_sequence, DetailItem, DetailItemId, DetailLine, FrameRange, PlayFrom, RecordingHash,
    RecordingSource, SequencePlan, StartMarker, MAX_SOURCE_FRAMES,
};

use crate::command::{Edit, Run};
use crate::db::Store;
use crate::error::{Error, Result};
use crate::library::MediaId;
use crate::model::{frame_from_sql, frame_to_sql, ItemId, PlaylistId};

/// Klucz `session_state` z fragmentem linii szczegółowej z wersji 1.0 (migracja 3).
pub(crate) const KEY_LEGACY_DETAIL: &str = "legacy_detail";

// ---------------------------------------------------------------------------------------------
// Wiersz tabeli `detail_item` (także zapis w historii – format jest częścią bazy)
// ---------------------------------------------------------------------------------------------

/// Pełny stan części – do cofania wstawienia i usunięcia.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DetailRow {
    #[serde(with = "item_id")]
    pub(crate) id: DetailItemId,
    pub(crate) playlist: PlaylistId,
    /// `None` = robocza linia playlisty.
    #[serde(default)]
    pub(crate) list: Option<DetailListId>,
    pub(crate) position: i64,
    pub(crate) sha256: String,
    pub(crate) ext: String,
    pub(crate) name: String,
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) gap_ms: u32,
    pub(crate) start_at: Option<u64>,
    pub(crate) created_at: i64,
}

/// Zapis [`DetailItemId`] (typ z tp-core, bez serde) jako liczby.
pub(crate) mod item_id {
    use serde::{Deserialize, Deserializer, Serializer};
    use tp_core::DetailItemId;

    pub(crate) fn serialize<S: Serializer>(id: &DetailItemId, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i64(id.0)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DetailItemId, D::Error> {
        i64::deserialize(d).map(DetailItemId)
    }
}

impl DetailRow {
    pub(crate) fn to_item(&self) -> Result<DetailItem> {
        Ok(DetailItem {
            id: self.id,
            recording: RecordingHash::parse(&self.sha256)
                .ok_or_else(|| Error::InvalidData(format!("hash części {}", self.id.0)))?,
            // Wiersze sprzed górnej granicy (np. import z `end` = `i64::MAX`) są przycinane do
            // `MAX_SOURCE_FRAMES`, a nie odrzucane – linia pozostaje czytelna.
            range: FrameRange::new(
                self.start.min(MAX_SOURCE_FRAMES - 1),
                self.end.min(MAX_SOURCE_FRAMES),
            )
            .ok_or_else(|| Error::InvalidData(format!("zakres części {}", self.id.0)))?,
            gap_after_ms: self.gap_ms,
        })
    }
}

const DETAIL_COLUMNS: &str = "id, playlist_id, list_id, position, media_sha256, media_ext,
    media_name, start_frame, end_frame, gap_after_ms, start_at, created_at";

type RawRow = (
    i64,
    i64,
    Option<i64>,
    i64,
    String,
    String,
    String,
    i64,
    i64,
    i64,
    Option<i64>,
    i64,
);

fn raw_row(r: &Row<'_>) -> rusqlite::Result<RawRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
        r.get(11)?,
    ))
}

fn row_from_raw(raw: RawRow) -> Result<DetailRow> {
    let (id, playlist, list, position, sha256, ext, name, start, end, gap, start_at, created_at) =
        raw;
    Ok(DetailRow {
        id: DetailItemId(id),
        playlist: PlaylistId(playlist),
        list: list.map(DetailListId),
        position,
        sha256,
        ext,
        name,
        start: frame_from_sql(start)?,
        end: frame_from_sql(end)?,
        gap_ms: u32::try_from(gap).map_err(|_| Error::InvalidData(format!("przerwa: {gap}")))?,
        start_at: start_at.map(frame_from_sql).transpose()?,
        created_at,
    })
}

pub(crate) fn read_detail_row(conn: &Connection, id: DetailItemId) -> Result<Option<DetailRow>> {
    conn.query_row(
        &format!("SELECT {DETAIL_COLUMNS} FROM detail_item WHERE id = ?1"),
        [id.0],
        raw_row,
    )
    .optional()?
    .map(row_from_raw)
    .transpose()
}

/// Części roboczej linii playlisty w kolejności.
pub(crate) fn read_detail_rows(conn: &Connection, playlist: PlaylistId) -> Result<Vec<DetailRow>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT {DETAIL_COLUMNS} FROM detail_item WHERE playlist_id = ?1 AND list_id IS NULL
         ORDER BY position, id"
    ))?;
    let rows = st
        .query_map([playlist.0], raw_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(row_from_raw).collect()
}

/// Części zapisanej listy w kolejności.
pub(crate) fn read_list_rows(conn: &Connection, list: DetailListId) -> Result<Vec<DetailRow>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT {DETAIL_COLUMNS} FROM detail_item WHERE list_id = ?1 ORDER BY position, id"
    ))?;
    let rows = st
        .query_map([list.0], raw_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(row_from_raw).collect()
}

/// Części linii: roboczej (`list = None`) albo zapisanej listy.
pub(crate) fn read_line_rows(
    conn: &Connection,
    playlist: PlaylistId,
    list: Option<DetailListId>,
) -> Result<Vec<DetailRow>> {
    match list {
        None => read_detail_rows(conn, playlist),
        Some(l) => read_list_rows(conn, l),
    }
}

/// Wstawia wiersz pod jego identyfikatorem (cofnięcie usunięcia, ponowienie dodania).
pub(crate) fn insert_detail_row(conn: &Connection, r: &DetailRow) -> Result<()> {
    conn.execute(
        "INSERT INTO detail_item (id, playlist_id, list_id, position, media_sha256, media_ext,
             media_name, start_frame, end_frame, gap_after_ms, start_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            r.id.0,
            r.playlist.0,
            r.list.map(|l| l.0),
            r.position,
            r.sha256,
            r.ext,
            r.name,
            frame_to_sql(r.start)?,
            frame_to_sql(r.end)?,
            r.gap_ms,
            r.start_at.map(frame_to_sql).transpose()?,
            r.created_at
        ],
    )?;
    Ok(())
}

/// Linia z wierszy (w kolejności `position`).
pub(crate) fn line_from_rows(rows: &[DetailRow]) -> Result<DetailLine> {
    let items = rows
        .iter()
        .map(DetailRow::to_item)
        .collect::<Result<Vec<_>>>()?;
    let start = rows
        .iter()
        .find_map(|r| r.start_at.map(|at| StartMarker { item: r.id, at }));
    Ok(DetailLine { items, start })
}

/// Identyfikator zapisanej listy fragmentów (wiersz `detail_list`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DetailListId(pub i64);

/// Wiersz `detail_list` (bez części) – także zapis w historii.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ListRow {
    pub(crate) id: DetailListId,
    pub(crate) playlist: PlaylistId,
    pub(crate) name: String,
    pub(crate) position: i64,
    pub(crate) created_at: i64,
}

fn list_from_row(r: &Row<'_>) -> rusqlite::Result<ListRow> {
    Ok(ListRow {
        id: DetailListId(r.get(0)?),
        playlist: PlaylistId(r.get(1)?),
        name: r.get(2)?,
        position: r.get(3)?,
        created_at: r.get(4)?,
    })
}

const LIST_COLUMNS: &str = "id, playlist_id, name, position, created_at";

pub(crate) fn read_list_row(conn: &Connection, id: DetailListId) -> Result<Option<ListRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {LIST_COLUMNS} FROM detail_list WHERE id = ?1"),
            [id.0],
            list_from_row,
        )
        .optional()?)
}

pub(crate) fn read_list_rows_of(conn: &Connection, playlist: PlaylistId) -> Result<Vec<ListRow>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT {LIST_COLUMNS} FROM detail_list WHERE playlist_id = ?1 ORDER BY position, id"
    ))?;
    let rows = st
        .query_map([playlist.0], list_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(crate) fn insert_list_row(conn: &Connection, r: &ListRow) -> Result<()> {
    conn.execute(
        "INSERT INTO detail_list (id, playlist_id, name, position, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![r.id.0, r.playlist.0, r.name, r.position, r.created_at],
    )?;
    Ok(())
}

/// Najdłuższa nazwa zapisanej listy fragmentów (w znakach).
pub const MAX_DETAIL_LIST_NAME_CHARS: usize = 100;
/// Najwięcej zapisanych list fragmentów w jednej playliście.
pub const MAX_DETAIL_LISTS: usize = 200;

/// Nazwa listy: bez znaków sterujących, przycięta, niepusta, najwyżej
/// [`MAX_DETAIL_LIST_NAME_CHARS`] znaków (dłuższa jest skracana). Duplikaty są dozwolone.
pub fn normalize_detail_list_name(name: &str) -> Result<String> {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).collect();
    let trimmed: String = cleaned
        .trim()
        .chars()
        .take(MAX_DETAIL_LIST_NAME_CHARS)
        .collect();
    let trimmed = trimmed.trim_end().to_owned();
    if trimmed.is_empty() {
        Err(Error::InvalidName)
    } else {
        Ok(trimmed)
    }
}

/// Numer dla nazwy domyślnej „<prefiks> N” (prefiks z Fluent, np. „Fragmenty”): o 1 większy
/// niż największy numer wśród istniejących nazw w tej postaci (pierwsza lista = 1).
pub fn next_detail_list_number<'a>(
    existing: impl IntoIterator<Item = &'a str>,
    prefix: &str,
) -> u32 {
    let prefix = prefix.trim();
    existing
        .into_iter()
        .filter_map(|n| n.trim().strip_prefix(prefix))
        .filter_map(|rest| rest.trim().parse::<u32>().ok())
        .max()
        .map_or(1, |m| m.saturating_add(1))
}

// ---------------------------------------------------------------------------------------------
// API publiczne
// ---------------------------------------------------------------------------------------------

/// Zapisana lista fragmentów z kopią linii.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailListRecord {
    pub id: DetailListId,
    pub playlist: PlaylistId,
    pub name: String,
    /// Miejsce na liście „Zapisane fragmenty” (rosnąco).
    pub position: i64,
    pub created_at: i64,
    /// Części, przerwy i znacznik startu (kopia z chwili zapisu albo „zastąp”).
    pub line: DetailLine,
}

/// Czy nagranie części da się odtworzyć.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordingState {
    /// Nagranie jest w bibliotece razem z plikiem.
    Ready,
    /// Wpis w bibliotece jest, pliku brak (np. import `.tpplaylist` bez nagrań) – „brak
    /// nagrania”; import pliku o tej treści uzupełnia go.
    FileMissing,
    /// Nagrania nie ma w bibliotece (usunięte) – „brak nagrania”; ponowny import pliku o tej
    /// treści przywraca część.
    NotInLibrary,
}

impl RecordingState {
    pub fn is_ready(self) -> bool {
        self == Self::Ready
    }
}

/// Część linii z opisem do wyświetlenia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailEntry {
    pub item: DetailItem,
    /// Nazwa nagrania: z biblioteki, a gdy go tam nie ma – zapamiętana przy dodaniu.
    pub name: String,
    /// Wpis w bibliotece (`None` przy [`RecordingState::NotInLibrary`]).
    pub media: Option<MediaId>,
    pub state: RecordingState,
    /// Na tej części stoi znacznik startu.
    pub has_start_marker: bool,
}

/// Fragment linii szczegółowej zapamiętany przez wersję 1.0 (do przejęcia po migracji).
///
/// 1.0 trzymała jeden fragment zaznaczonego pliku, zakotwiczony w ms czasu źródła. Granice
/// fragmentu wyznacza detekcja ciszy, więc pozycję tworzy UI po wczytaniu nagrania:
/// `range` = odcinek segmentacji zawierający `at_ms` → [`Store::adopt_legacy_detail`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegacyDetail {
    pub media: MediaId,
    /// Pozycja playlisty, z której pochodził fragment (gdy istnieje).
    pub item: Option<ItemId>,
    /// Playlista dla nowej linii: playlista pozycji, inaczej otwarta wtedy playlista;
    /// `None` – UI wybiera playlistę roboczą (jak przy pierwszej zmianie pauzy).
    pub playlist: Option<PlaylistId>,
    /// Ms czasu źródła wewnątrz fragmentu.
    pub at_ms: u64,
}

#[derive(Deserialize)]
struct LegacyDoc {
    detail: Option<LegacyFragment>,
    #[serde(default)]
    files: Option<LegacyFiles>,
    #[serde(default)]
    playlist: Option<i64>,
}

#[derive(Deserialize)]
struct LegacyFragment {
    at_ms: u64,
}

#[derive(Deserialize)]
struct LegacyFiles {
    #[serde(default)]
    selected: Option<LegacyFileRef>,
}

#[derive(Deserialize)]
struct LegacyFileRef {
    media: i64,
    #[serde(default)]
    item: Option<i64>,
}

/// Długość nagrania w ramkach źródła, gdy biblioteka ją zna.
fn total_frames(rec: &crate::library::MediaRecord) -> Option<u64> {
    rec.info
        .map(|i| duration_ms_to_frames(i.duration_ms, i.sample_rate))
}

/// Długość nagrania w ramkach źródła z kolumn `media.duration_ms` i `media.sample_rate`;
/// `None`, gdy nagranie nie było jeszcze analizowane (albo wartości są niewiarygodne: 0,
/// ujemne). Do przycinania zakresów części przy dodawaniu i imporcie.
pub(crate) fn known_total_frames(
    duration_ms: Option<i64>,
    sample_rate: Option<i64>,
) -> Option<u64> {
    let ms = u64::try_from(duration_ms?).ok().filter(|&ms| ms > 0)?;
    let rate = u32::try_from(sample_rate?).ok().filter(|&r| r > 0)?;
    Some(duration_ms_to_frames(ms, rate))
}

impl Store {
    /// Linia szczegółowa playlisty (pusta, gdy playlisty nie ma).
    pub fn detail_line(&self, playlist: PlaylistId) -> Result<DetailLine> {
        line_from_rows(&read_detail_rows(self.conn(), playlist)?)
    }

    /// Części roboczej linii z nazwą i stanem nagrania (oznaczenie „brak nagrania” w UI).
    pub fn detail_entries(&self, playlist: PlaylistId) -> Result<Vec<DetailEntry>> {
        self.entries_of(&read_detail_rows(self.conn(), playlist)?)
    }

    /// Części zapisanej listy z nazwą i stanem nagrania (pusta, gdy listy nie ma).
    pub fn detail_list_entries(&self, list: DetailListId) -> Result<Vec<DetailEntry>> {
        self.entries_of(&read_list_rows(self.conn(), list)?)
    }

    /// Zapisane listy fragmentów playlisty w kolejności panelu.
    pub fn detail_lists(&self, playlist: PlaylistId) -> Result<Vec<DetailListRecord>> {
        read_list_rows_of(self.conn(), playlist)?
            .into_iter()
            .map(|r| self.list_record(r))
            .collect()
    }

    /// Jedna zapisana lista.
    pub fn detail_list(&self, id: DetailListId) -> Result<Option<DetailListRecord>> {
        read_list_row(self.conn(), id)?
            .map(|r| self.list_record(r))
            .transpose()
    }

    fn list_record(&self, r: ListRow) -> Result<DetailListRecord> {
        let line = line_from_rows(&read_list_rows(self.conn(), r.id)?)?;
        Ok(DetailListRecord {
            id: r.id,
            playlist: r.playlist,
            name: r.name,
            position: r.position,
            created_at: r.created_at,
            line,
        })
    }

    fn entries_of(&self, rows: &[DetailRow]) -> Result<Vec<DetailEntry>> {
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let (name, media, state) = match self.media_by_hash(&row.sha256)? {
                Some(rec) => {
                    let state = if self.media_path(&rec).is_file() {
                        RecordingState::Ready
                    } else {
                        RecordingState::FileMissing
                    };
                    (rec.original_name.clone(), Some(rec.id), state)
                }
                None => (row.name.clone(), None, RecordingState::NotInLibrary),
            };
            out.push(DetailEntry {
                item: row.to_item()?,
                name,
                media,
                state,
                has_start_marker: row.start_at.is_some(),
            });
        }
        Ok(out)
    }

    /// Odcinki do odtwarzania linii (ścieżki plików z biblioteki, zakresy w ramkach źródła,
    /// przerwy). Części bez nagrania są pominięte i wypisane w [`SequencePlan::skipped`].
    pub fn detail_sequence(&self, playlist: PlaylistId, from: PlayFrom) -> Result<SequencePlan> {
        let line = self.detail_line(playlist)?;
        let mut sources: HashMap<RecordingHash, Option<RecordingSource>> = HashMap::new();
        for item in &line.items {
            if sources.contains_key(&item.recording) {
                continue;
            }
            let source = self
                .media_by_hash(item.recording.as_str())?
                .and_then(|rec| {
                    let path = self.media_path(&rec);
                    path.is_file().then(|| RecordingSource {
                        path,
                        sample_rate: rec.info.map(|i| i.sample_rate),
                        total_frames: total_frames(&rec),
                    })
                });
            sources.insert(item.recording.clone(), source);
        }
        Ok(plan_sequence(&line, from, |h| {
            sources.get(h).cloned().flatten()
        }))
    }

    /// Czy któraś linia szczegółowa albo zapisana lista (dowolnej playlisty) używa nagrania – UI może uprzedzić
    /// przed usunięciem go z biblioteki (części zostaną oznaczone „brak nagrania”).
    pub fn detail_references_media(&self, media: MediaId) -> Result<bool> {
        let Some(rec) = self.media(media)? else {
            return Ok(false);
        };
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM detail_item WHERE media_sha256 = ?1)",
            [rec.sha256],
            |r| r.get(0),
        )?)
    }

    /// Fragment linii szczegółowej z wersji 1.0 czekający na przejęcie (patrz
    /// [`LegacyDetail`]). `None`, gdy go nie ma, zapis jest nieczytelny albo nagranie zniknęło
    /// z biblioteki (wtedy [`Store::discard_legacy_detail`]).
    pub fn legacy_detail(&self) -> Result<Option<LegacyDetail>> {
        let raw: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM session_state WHERE key = ?1",
                [KEY_LEGACY_DETAIL],
                |r| r.get(0),
            )
            .optional()?;
        let Some(doc) = raw.and_then(|s| serde_json::from_str::<LegacyDoc>(&s).ok()) else {
            return Ok(None);
        };
        let (Some(fragment), Some(selected)) = (doc.detail, doc.files.and_then(|f| f.selected))
        else {
            return Ok(None);
        };
        let media = MediaId(selected.media);
        if self.media(media)?.is_none() {
            return Ok(None);
        }
        let item = match selected.item.map(ItemId) {
            Some(id) => self.item(id)?.filter(|r| r.media == media),
            None => None,
        };
        let playlist = match &item {
            Some(rec) => Some(rec.playlist),
            None => match doc.playlist.map(PlaylistId) {
                Some(pl) if self.playlist(pl)?.is_some() => Some(pl),
                _ => None,
            },
        };
        Ok(Some(LegacyDetail {
            media,
            item: item.map(|r| r.id),
            playlist,
            at_ms: fragment.at_ms,
        }))
    }

    /// Przejmuje fragment z 1.0: gdy `range` jest podany, a linia playlisty jest pusta, dodaje
    /// go jako jedną część (przerwa domyślna) – **bez** kroku historii (to przeniesienie
    /// danych, nie zmiana użytkownika). Zapis 1.0 jest usuwany w tej samej transakcji, więc
    /// przejęcie dzieje się raz. Zwraca nową część albo `None`, gdy niczego nie dodano.
    pub fn adopt_legacy_detail(
        &mut self,
        legacy: &LegacyDetail,
        playlist: PlaylistId,
        range: Option<FrameRange>,
    ) -> Result<Option<DetailItemId>> {
        let tx = self.conn_mut().transaction()?;
        let mut created = None;
        let empty = read_detail_rows(&tx, playlist)?.is_empty();
        let exists = crate::command::read_playlist_name(&tx, playlist)?.is_some();
        if let (Some(range), true, true) = (range, empty, exists) {
            let mut run = Run::default();
            Edit::AddDetailItem {
                media: legacy.media,
                range,
                gap_after_ms: tp_core::DEFAULT_GAP_MS,
                index: None,
            }
            .run(&tx, playlist, &mut run)?;
            created = run.created_detail_items.first().copied();
        }
        tx.execute(
            "DELETE FROM session_state WHERE key = ?1",
            [KEY_LEGACY_DETAIL],
        )?;
        tx.commit()?;
        Ok(created)
    }

    /// Porzuca fragment z 1.0 (np. nagranie usunięte albo UI nie umie go wyznaczyć).
    pub fn discard_legacy_detail(&mut self) -> Result<()> {
        self.conn().execute(
            "DELETE FROM session_state WHERE key = ?1",
            [KEY_LEGACY_DETAIL],
        )?;
        Ok(())
    }
}
