//! Identyfikatory wierszy playlist i odczyt modyfikacji pozycji (pauzy, znaczniki, opisy
//! części).
//!
//! Zapis tych danych odbywa się wyłącznie przez komendy ([`crate::command`]), żeby każda
//! zmiana trafiła do historii cofania.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tp_core::{PartNote, PauseOverride, RecordingHash};

use crate::db::Store;
use crate::error::{Error, Result};
use crate::schema::pause_override_from_columns;

/// Identyfikator wiersza tabeli `playlist`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlaylistId(pub i64);

/// Identyfikator wiersza tabeli `playlist_item` (pozycja playlisty z własnymi modyfikacjami).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub i64);

/// Identyfikator wiersza tabeli `marker`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MarkerId(pub i64);

/// Znacznik: punkt w nagraniu (ramka źródła) + krótki opis, opcjonalnie kolor 0xRRGGBB.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub id: MarkerId,
    pub item: ItemId,
    pub at: u64,
    pub label: String,
    pub color: Option<u32>,
}

/// Dane nowego znacznika (bez identyfikatora i pozycji playlisty).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewMarker {
    pub at: u64,
    pub label: String,
    pub color: Option<u32>,
}

impl NewMarker {
    pub fn new(at: u64, label: impl Into<String>) -> Self {
        Self {
            at,
            label: label.into(),
            color: None,
        }
    }
}

impl From<&Marker> for NewMarker {
    fn from(m: &Marker) -> Self {
        Self {
            at: m.at,
            label: m.label.clone(),
            color: m.color,
        }
    }
}

/// Ramka źródła jako wartość kolumny `INTEGER`.
pub(crate) fn frame_to_sql(at: u64) -> Result<i64> {
    i64::try_from(at).map_err(|_| Error::InvalidData(format!("ramka poza zakresem: {at}")))
}

pub(crate) fn frame_from_sql(at: i64) -> Result<u64> {
    u64::try_from(at).map_err(|_| Error::InvalidData(format!("ujemna ramka: {at}")))
}

pub(crate) fn color_from_sql(c: Option<i64>) -> Result<Option<u32>> {
    c.map(|c| u32::try_from(c).map_err(|_| Error::InvalidData(format!("kolor: {c}"))))
        .transpose()
}

pub(crate) fn read_overrides(conn: &Connection, item: ItemId) -> Result<Vec<PauseOverride>> {
    let mut st = conn.prepare_cached(
        "SELECT at_frame, action, length_ms FROM segment_override
         WHERE item_id = ?1 ORDER BY at_frame",
    )?;
    let rows = st.query_map([item.0], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<i64>>(2)?,
        ))
    })?;
    rows.map(|row| {
        let (at, action, len) = row?;
        pause_override_from_columns(at, &action, len)
    })
    .collect()
}

pub(crate) fn read_markers(conn: &Connection, item: ItemId) -> Result<Vec<Marker>> {
    let mut st = conn.prepare_cached(
        "SELECT id, at_frame, label, color FROM marker WHERE item_id = ?1 ORDER BY at_frame, id",
    )?;
    let rows = st.query_map([item.0], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<i64>>(3)?,
        ))
    })?;
    rows.map(|row| {
        let (id, at, label, color) = row?;
        Ok(Marker {
            id: MarkerId(id),
            item,
            at: frame_from_sql(at)?,
            label,
            color: color_from_sql(color)?,
        })
    })
    .collect()
}

pub(crate) fn read_marker(conn: &Connection, id: MarkerId) -> Result<Option<Marker>> {
    conn.query_row(
        "SELECT item_id, at_frame, label, color FROM marker WHERE id = ?1",
        params![id.0],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        },
    )
    .optional()?
    .map(|(item, at, label, color)| {
        Ok(Marker {
            id,
            item: ItemId(item),
            at: frame_from_sql(at)?,
            label,
            color: color_from_sql(color)?,
        })
    })
    .transpose()
}

pub(crate) fn read_part_notes(conn: &Connection, item: ItemId) -> Result<Vec<PartNote>> {
    let mut st = conn.prepare_cached(
        "SELECT at_frame, text FROM part_note WHERE item_id = ?1 ORDER BY at_frame",
    )?;
    let rows = st.query_map([item.0], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    rows.map(|row| {
        let (at, text) = row?;
        Ok(PartNote {
            at: frame_from_sql(at)?,
            text,
        })
    })
    .collect()
}

/// Opis zakotwiczony dokładnie w ramce `at` pozycji.
pub(crate) fn read_part_note(conn: &Connection, item: ItemId, at: u64) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT text FROM part_note WHERE item_id = ?1 AND at_frame = ?2")?
        .query_row(params![item.0, frame_to_sql(at)?], |r| r.get(0))
        .optional()?)
}

/// Playlista, do której należy pozycja (`None` = brak pozycji).
pub(crate) fn item_playlist(conn: &Connection, item: ItemId) -> Result<Option<PlaylistId>> {
    Ok(conn
        .query_row(
            "SELECT playlist_id FROM playlist_item WHERE id = ?1",
            [item.0],
            |r| r.get(0),
        )
        .optional()?
        .map(PlaylistId))
}

impl Store {
    /// Zmiany pauz pozycji (rosnąco po ramce) – wejście dla `tp_core::Schedule::build`.
    pub fn pause_overrides(&self, item: ItemId) -> Result<Vec<PauseOverride>> {
        read_overrides(self.conn(), item)
    }

    /// Znaczniki pozycji (rosnąco po ramce).
    pub fn markers(&self, item: ItemId) -> Result<Vec<Marker>> {
        read_markers(self.conn(), item)
    }

    /// Opisy części pozycji (rosnąco po kotwicy) – wejście dla `tp_core::notes_for_parts`
    /// i `tp_core::note_for_range`.
    pub fn part_notes(&self, item: ItemId) -> Result<Vec<PartNote>> {
        read_part_notes(self.conn(), item)
    }

    /// Opisy części nagrania w playliście – dla bloków linii szczegółowej, które wskazują
    /// nagranie hashem, a nie pozycją. Gdy nagranie jest w kilku pozycjach playlisty, opisy
    /// pierwszej z nich (kolejność playlisty); gdy w żadnej – pusto.
    pub fn part_notes_for_recording(
        &self,
        playlist: PlaylistId,
        recording: &RecordingHash,
    ) -> Result<Vec<PartNote>> {
        let item: Option<i64> = self
            .conn()
            .prepare_cached(
                "SELECT i.id FROM playlist_item i JOIN media m ON m.id = i.media_id
                 WHERE i.playlist_id = ?1 AND m.sha256 = ?2
                 ORDER BY i.position, i.id LIMIT 1",
            )?
            .query_row(params![playlist.0, recording.as_str()], |r| r.get(0))
            .optional()?;
        match item {
            Some(id) => read_part_notes(self.conn(), ItemId(id)),
            None => Ok(Vec::new()),
        }
    }

    /// Jeden znacznik.
    pub fn marker(&self, id: MarkerId) -> Result<Option<Marker>> {
        read_marker(self.conn(), id)
    }
}
