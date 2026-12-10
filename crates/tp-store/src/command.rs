//! Komendy zmieniające zawartość playlisty (wzorzec Command, PLAN.md §3.3 „Undo/Redo”).
//!
//! Warstwy:
//! - [`Edit`] – zamiar użytkownika („ustaw długość pauzy”, „dodaj znacznik”, „przenieś
//!   pozycję”…). Nie zawiera stanu sprzed zmiany – ten jest odczytywany z bazy w chwili
//!   wykonania, więc wywołujący nie może podać błędnego „przed”.
//! - [`Command`] – jeden krok historii: rodzaj ([`CommandKind`], do podpowiedzi przycisków
//!   ↶ ↷) i lista edycji. Komenda złożona (np. auto-podział) to po prostu kilka edycji –
//!   cofa się ją jednym Ctrl+Z.
//! - `Change` (wewnętrzny) – w pełni opisana, odwracalna zmiana wiersza (stan przed i po).
//!   Lista zmian komendy jest zapisywana w `undo_log.payload` jako JSON.
//!
//! Każda zmiana przy stosowaniu sprawdza, czy baza jest w oczekiwanym stanie („przed”).
//! Rozbieżność (dane zmienione poza komendami) kończy się [`Error::HistoryMismatch`] i
//! wycofaniem całej transakcji.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tp_core::{PauseAction, PauseOverride};

use crate::db::now_ms;
use crate::error::{Error, Result};
use crate::library::MediaId;
use crate::model::{
    frame_to_sql, item_playlist, read_marker, read_markers, read_overrides, ItemId, Marker,
    MarkerId, NewMarker, PlaylistId,
};
use crate::schema::pause_action_to_columns;

/// Rodzaj komendy – zapisywany w `undo_log.label`, służy do podpowiedzi „Cofnij: …”.
///
/// UI zamienia go na tekst przez klucz Fluent (np. `history-` + [`CommandKind::as_str`]);
/// tp-store nie zawiera tekstów interfejsu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandKind {
    /// Zmiana długości pauzy.
    PauseLength,
    /// Pominięcie pauzy (przycisk „×”).
    PauseSkip,
    /// Przywrócenie oryginalnej pauzy (usunięcie modyfikacji).
    PauseRestore,
    MarkerAdd,
    MarkerEdit,
    MarkerRemove,
    /// Automatyczny podział na części (komenda złożona).
    AutoSplit,
    ItemAdd,
    ItemRemove,
    ItemMove,
    ItemRename,
    /// „Wyślij do playlisty…” (zapisywane w historii playlisty docelowej).
    SendToPlaylist,
    PlaylistRename,
    /// Inna komenda złożona.
    Batch,
}

impl CommandKind {
    pub const ALL: [CommandKind; 14] = [
        Self::PauseLength,
        Self::PauseSkip,
        Self::PauseRestore,
        Self::MarkerAdd,
        Self::MarkerEdit,
        Self::MarkerRemove,
        Self::AutoSplit,
        Self::ItemAdd,
        Self::ItemRemove,
        Self::ItemMove,
        Self::ItemRename,
        Self::SendToPlaylist,
        Self::PlaylistRename,
        Self::Batch,
    ];

    /// Stała nazwa (kolumna `undo_log.label`, sufiks klucza Fluent). Nie zmieniać – jest w bazie.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PauseLength => "pause-length",
            Self::PauseSkip => "pause-skip",
            Self::PauseRestore => "pause-restore",
            Self::MarkerAdd => "marker-add",
            Self::MarkerEdit => "marker-edit",
            Self::MarkerRemove => "marker-remove",
            Self::AutoSplit => "auto-split",
            Self::ItemAdd => "item-add",
            Self::ItemRemove => "item-remove",
            Self::ItemMove => "item-move",
            Self::ItemRename => "item-rename",
            Self::SendToPlaylist => "send-to-playlist",
            Self::PlaylistRename => "playlist-rename",
            Self::Batch => "batch",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Zamiar zmiany jednej rzeczy w playliście, której historia jest używana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Ustawia modyfikację pauzy zakotwiczonej w ramce `at`; `None` przywraca oryginał.
    SetPause {
        item: ItemId,
        at: u64,
        action: Option<PauseAction>,
    },
    AddMarker {
        item: ItemId,
        marker: NewMarker,
    },
    /// Nowe położenie, opis i kolor znacznika (pozycja playlisty bez zmian).
    UpdateMarker {
        id: MarkerId,
        marker: NewMarker,
    },
    RemoveMarker {
        id: MarkerId,
    },
    /// Nowa pozycja z nagraniem z biblioteki i (opcjonalnie) gotowymi modyfikacjami.
    /// `index = None` – na końcu listy.
    AddItem {
        media: MediaId,
        title: Option<String>,
        index: Option<usize>,
        overrides: Vec<PauseOverride>,
        markers: Vec<NewMarker>,
    },
    /// Kopia pozycji (z dowolnej playlisty) razem z modyfikacjami – „Wyślij do playlisty”.
    CopyItem {
        source: ItemId,
        index: Option<usize>,
    },
    RemoveItem {
        item: ItemId,
    },
    /// Przenosi pozycję na miejsce `index` (liczone w liście po wyjęciu pozycji).
    MoveItem {
        item: ItemId,
        index: usize,
    },
    /// Własna nazwa pozycji; `None` = nazwa pliku.
    RenameItem {
        item: ItemId,
        title: Option<String>,
    },
    RenamePlaylist {
        name: String,
    },
}

/// Jeden krok historii: rodzaj + edycje wykonywane po kolei w jednej transakcji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub kind: CommandKind,
    pub edits: Vec<Edit>,
}

impl Command {
    pub fn new(kind: CommandKind, edit: Edit) -> Self {
        Self {
            kind,
            edits: vec![edit],
        }
    }

    /// Komenda złożona – wszystkie edycje są jednym krokiem cofania.
    pub fn composite(kind: CommandKind, edits: impl IntoIterator<Item = Edit>) -> Self {
        Self {
            kind,
            edits: edits.into_iter().collect(),
        }
    }

    /// Dokłada edycję do komendy złożonej.
    pub fn push(&mut self, edit: Edit) {
        self.edits.push(edit);
    }

    /// Zmiana pauzy z rodzajem dobranym do akcji (długość / pominięcie / przywrócenie).
    pub fn set_pause(item: ItemId, at: u64, action: Option<PauseAction>) -> Self {
        let kind = match action {
            Some(PauseAction::Length { .. }) => CommandKind::PauseLength,
            Some(PauseAction::Skip) => CommandKind::PauseSkip,
            None => CommandKind::PauseRestore,
        };
        Self::new(kind, Edit::SetPause { item, at, action })
    }

    pub fn add_marker(item: ItemId, marker: NewMarker) -> Self {
        Self::new(CommandKind::MarkerAdd, Edit::AddMarker { item, marker })
    }

    pub fn update_marker(id: MarkerId, marker: NewMarker) -> Self {
        Self::new(CommandKind::MarkerEdit, Edit::UpdateMarker { id, marker })
    }

    pub fn remove_marker(id: MarkerId) -> Self {
        Self::new(CommandKind::MarkerRemove, Edit::RemoveMarker { id })
    }

    /// „Wyślij do playlisty”: wykonać w historii playlisty docelowej.
    pub fn send_to_playlist(source: ItemId) -> Self {
        Self::new(
            CommandKind::SendToPlaylist,
            Edit::CopyItem {
                source,
                index: None,
            },
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Zapis zmian (payload) – format jest częścią bazy, zmiany tylko zgodne wstecz.
// ---------------------------------------------------------------------------------------------

/// Wersja formatu `undo_log.payload`.
const PAYLOAD_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum PauseRepr {
    Skip,
    Length { ms: u32 },
}

impl From<PauseAction> for PauseRepr {
    fn from(a: PauseAction) -> Self {
        match a {
            PauseAction::Skip => Self::Skip,
            PauseAction::Length { ms } => Self::Length { ms },
        }
    }
}

impl From<PauseRepr> for PauseAction {
    fn from(a: PauseRepr) -> Self {
        match a {
            PauseRepr::Skip => Self::Skip,
            PauseRepr::Length { ms } => Self::Length { ms },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OverrideRepr {
    at: u64,
    action: PauseRepr,
}

/// Pełny stan pozycji playlisty (wiersz + modyfikacje) – do cofania wstawienia/usunięcia.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ItemSnapshot {
    pub(crate) id: ItemId,
    pub(crate) playlist: PlaylistId,
    pub(crate) media: i64,
    pub(crate) position: i64,
    pub(crate) title: Option<String>,
    pub(crate) created_at: i64,
    pub(crate) overrides: Vec<OverrideRepr>,
    pub(crate) markers: Vec<Marker>,
}

/// Odwracalna zmiana jednego wiersza (lub kolejności pozycji).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Change {
    Pause {
        item: ItemId,
        at: u64,
        before: Option<PauseRepr>,
        after: Option<PauseRepr>,
    },
    MarkerInsert {
        marker: Marker,
    },
    MarkerDelete {
        marker: Marker,
    },
    MarkerUpdate {
        before: Marker,
        after: Marker,
    },
    ItemInsert {
        item: ItemSnapshot,
    },
    ItemDelete {
        item: ItemSnapshot,
    },
    /// Pozycje (`position`) zmienionych wierszy przed i po.
    Reorder {
        playlist: PlaylistId,
        before: Vec<(ItemId, i64)>,
        after: Vec<(ItemId, i64)>,
    },
    ItemTitle {
        item: ItemId,
        before: Option<String>,
        after: Option<String>,
    },
    PlaylistName {
        playlist: PlaylistId,
        before: String,
        after: String,
    },
}

#[derive(Serialize, Deserialize)]
struct Payload {
    v: u32,
    changes: Vec<Change>,
}

pub(crate) fn encode_changes(changes: &[Change]) -> Result<String> {
    serde_json::to_string(&Payload {
        v: PAYLOAD_VERSION,
        changes: changes.to_vec(),
    })
    .map_err(|e| Error::InvalidData(format!("zapis historii: {e}")))
}

pub(crate) fn decode_changes(payload: &str) -> Result<Vec<Change>> {
    let p: Payload = serde_json::from_str(payload)
        .map_err(|e| Error::InvalidData(format!("odczyt historii: {e}")))?;
    if p.v != PAYLOAD_VERSION {
        return Err(Error::InvalidData(format!(
            "nieznana wersja zapisu historii: {}",
            p.v
        )));
    }
    Ok(p.changes)
}

/// Co zmieniła komenda / cofnięcie / ponowienie – UI przeładowuje tylko te dane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Affected {
    /// Pozycje, których pauzy lub znaczniki się zmieniły (także wstawione i usunięte).
    pub items: std::collections::BTreeSet<ItemId>,
    /// Zmienił się skład, kolejność lub nazwy pozycji playlisty.
    pub item_list: bool,
    /// Zmieniła się nazwa playlisty.
    pub playlist_name: bool,
}

impl Change {
    /// Zmiana odwrotna (cofnięcie = zastosowanie odwrotności).
    pub(crate) fn inverse(&self) -> Change {
        match self.clone() {
            Self::Pause {
                item,
                at,
                before,
                after,
            } => Self::Pause {
                item,
                at,
                before: after,
                after: before,
            },
            Self::MarkerInsert { marker } => Self::MarkerDelete { marker },
            Self::MarkerDelete { marker } => Self::MarkerInsert { marker },
            Self::MarkerUpdate { before, after } => Self::MarkerUpdate {
                before: after,
                after: before,
            },
            Self::ItemInsert { item } => Self::ItemDelete { item },
            Self::ItemDelete { item } => Self::ItemInsert { item },
            Self::Reorder {
                playlist,
                before,
                after,
            } => Self::Reorder {
                playlist,
                before: after,
                after: before,
            },
            Self::ItemTitle {
                item,
                before,
                after,
            } => Self::ItemTitle {
                item,
                before: after,
                after: before,
            },
            Self::PlaylistName {
                playlist,
                before,
                after,
            } => Self::PlaylistName {
                playlist,
                before: after,
                after: before,
            },
        }
    }

    pub(crate) fn record(&self, out: &mut Affected) {
        match self {
            Self::Pause { item, .. } => {
                out.items.insert(*item);
            }
            Self::MarkerInsert { marker } | Self::MarkerDelete { marker } => {
                out.items.insert(marker.item);
            }
            Self::MarkerUpdate { after, .. } => {
                out.items.insert(after.item);
            }
            Self::ItemInsert { item } | Self::ItemDelete { item } => {
                out.items.insert(item.id);
                out.item_list = true;
            }
            Self::Reorder { .. } | Self::ItemTitle { .. } => out.item_list = true,
            Self::PlaylistName { .. } => out.playlist_name = true,
        }
    }

    /// Czy zmiana odwołuje się do nagrania (pozycja wstawiona/usunięta).
    pub(crate) fn media(&self) -> Option<MediaId> {
        match self {
            Self::ItemInsert { item } | Self::ItemDelete { item } => Some(MediaId(item.media)),
            _ => None,
        }
    }

    /// Stosuje zmianę, sprawdzając najpierw stan „przed”.
    pub(crate) fn apply(&self, conn: &Connection) -> Result<()> {
        match self {
            Self::Pause {
                item,
                at,
                before,
                after,
            } => {
                let current = read_pause(conn, *item, *at)?;
                expect(current == *before, || {
                    format!("pauza {at} pozycji {}: jest {current:?}", item.0)
                })?;
                write_pause(conn, *item, *at, *after)
            }
            Self::MarkerInsert { marker } => insert_marker(conn, marker),
            Self::MarkerDelete { marker } => {
                expect_marker(conn, marker)?;
                conn.execute("DELETE FROM marker WHERE id = ?1", [marker.id.0])?;
                Ok(())
            }
            Self::MarkerUpdate { before, after } => {
                expect_marker(conn, before)?;
                conn.execute(
                    "UPDATE marker SET item_id = ?2, at_frame = ?3, label = ?4, color = ?5
                     WHERE id = ?1",
                    params![
                        after.id.0,
                        after.item.0,
                        frame_to_sql(after.at)?,
                        after.label,
                        after.color
                    ],
                )?;
                Ok(())
            }
            Self::ItemInsert { item } => insert_item(conn, item),
            Self::ItemDelete { item } => {
                let current = read_snapshot(conn, item.id)?;
                expect(current.as_ref() == Some(item), || {
                    format!("pozycja {} różni się od zapisu", item.id.0)
                })?;
                conn.execute("DELETE FROM playlist_item WHERE id = ?1", [item.id.0])?;
                Ok(())
            }
            Self::Reorder {
                playlist,
                before,
                after,
            } => {
                for (id, pos) in before {
                    let current: Option<(i64, i64)> = conn
                        .query_row(
                            "SELECT playlist_id, position FROM playlist_item WHERE id = ?1",
                            [id.0],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?;
                    expect(current == Some((playlist.0, *pos)), || {
                        format!("kolejność pozycji {}: jest {current:?}", id.0)
                    })?;
                }
                for (id, pos) in after {
                    conn.execute(
                        "UPDATE playlist_item SET position = ?2 WHERE id = ?1",
                        params![id.0, pos],
                    )?;
                }
                Ok(())
            }
            Self::ItemTitle {
                item,
                before,
                after,
            } => {
                let current: Option<Option<String>> = conn
                    .query_row(
                        "SELECT title FROM playlist_item WHERE id = ?1",
                        [item.0],
                        |r| r.get(0),
                    )
                    .optional()?;
                expect(current.as_ref() == Some(before), || {
                    format!("nazwa pozycji {}: jest {current:?}", item.0)
                })?;
                conn.execute(
                    "UPDATE playlist_item SET title = ?2 WHERE id = ?1",
                    params![item.0, after],
                )?;
                Ok(())
            }
            Self::PlaylistName {
                playlist,
                before,
                after,
            } => {
                let current = read_playlist_name(conn, *playlist)?;
                expect(current.as_ref() == Some(before), || {
                    format!("nazwa playlisty {}: jest {current:?}", playlist.0)
                })?;
                conn.execute(
                    "UPDATE playlist SET name = ?2 WHERE id = ?1",
                    params![playlist.0, after],
                )?;
                Ok(())
            }
        }
    }
}

fn expect(ok: bool, msg: impl FnOnce() -> String) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::HistoryMismatch(msg()))
    }
}

fn expect_marker(conn: &Connection, expected: &Marker) -> Result<()> {
    let current = read_marker(conn, expected.id)?;
    expect(current.as_ref() == Some(expected), || {
        format!("znacznik {}: jest {current:?}", expected.id.0)
    })
}

fn read_pause(conn: &Connection, item: ItemId, at: u64) -> Result<Option<PauseRepr>> {
    let row: Option<(String, Option<i64>)> = conn
        .query_row(
            "SELECT action, length_ms FROM segment_override WHERE item_id = ?1 AND at_frame = ?2",
            params![item.0, frame_to_sql(at)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(action, len)| {
        crate::schema::pause_action_from_columns(&action, len).map(PauseRepr::from)
    })
    .transpose()
}

fn write_pause(conn: &Connection, item: ItemId, at: u64, action: Option<PauseRepr>) -> Result<()> {
    let at = frame_to_sql(at)?;
    match action {
        None => {
            conn.execute(
                "DELETE FROM segment_override WHERE item_id = ?1 AND at_frame = ?2",
                params![item.0, at],
            )?;
        }
        Some(a) => {
            let (action, len) = pause_action_to_columns(a.into());
            conn.execute(
                "INSERT INTO segment_override (item_id, at_frame, action, length_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (item_id, at_frame)
                 DO UPDATE SET action = excluded.action, length_ms = excluded.length_ms",
                params![item.0, at, action, len],
            )?;
        }
    }
    Ok(())
}

fn insert_marker(conn: &Connection, m: &Marker) -> Result<()> {
    conn.execute(
        "INSERT INTO marker (id, item_id, at_frame, label, color) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![m.id.0, m.item.0, frame_to_sql(m.at)?, m.label, m.color],
    )?;
    Ok(())
}

fn insert_item(conn: &Connection, s: &ItemSnapshot) -> Result<()> {
    conn.execute(
        "INSERT INTO playlist_item (id, playlist_id, media_id, position, title, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            s.id.0,
            s.playlist.0,
            s.media,
            s.position,
            s.title,
            s.created_at
        ],
    )?;
    for o in &s.overrides {
        write_pause(conn, s.id, o.at, Some(o.action))?;
    }
    for m in &s.markers {
        insert_marker(conn, m)?;
    }
    Ok(())
}

pub(crate) fn read_snapshot(conn: &Connection, id: ItemId) -> Result<Option<ItemSnapshot>> {
    let row: Option<(i64, i64, i64, Option<String>, i64)> = conn
        .query_row(
            "SELECT playlist_id, media_id, position, title, created_at
             FROM playlist_item WHERE id = ?1",
            [id.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((playlist, media, position, title, created_at)) = row else {
        return Ok(None);
    };
    let overrides = read_overrides(conn, id)?
        .into_iter()
        .map(|o| OverrideRepr {
            at: o.at,
            action: o.action.into(),
        })
        .collect();
    Ok(Some(ItemSnapshot {
        id,
        playlist: PlaylistId(playlist),
        media,
        position,
        title,
        created_at,
        overrides,
        markers: read_markers(conn, id)?,
    }))
}

pub(crate) fn read_playlist_name(conn: &Connection, id: PlaylistId) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT name FROM playlist WHERE id = ?1", [id.0], |r| {
            r.get(0)
        })
        .optional()?)
}

// ---------------------------------------------------------------------------------------------
// Wykonanie edycji
// ---------------------------------------------------------------------------------------------

/// Wynik wykonania edycji w transakcji: lista zmian + identyfikatory nowych wierszy.
#[derive(Default)]
pub(crate) struct Run {
    pub(crate) changes: Vec<Change>,
    pub(crate) created_markers: Vec<MarkerId>,
    pub(crate) created_items: Vec<ItemId>,
}

impl Run {
    /// Stosuje zmianę i dopisuje ją do listy.
    fn push(&mut self, conn: &Connection, change: Change) -> Result<()> {
        change.apply(conn)?;
        self.changes.push(change);
        Ok(())
    }
}

/// Sprawdza, że pozycja istnieje i należy do playlisty historii.
fn check_item(conn: &Connection, playlist: PlaylistId, item: ItemId) -> Result<()> {
    match item_playlist(conn, item)? {
        None => Err(Error::NotFound {
            what: "pozycja",
            id: item.0,
        }),
        Some(p) if p != playlist => Err(Error::WrongPlaylist),
        Some(_) => Ok(()),
    }
}

fn existing_marker(conn: &Connection, playlist: PlaylistId, id: MarkerId) -> Result<Marker> {
    let m = read_marker(conn, id)?.ok_or(Error::NotFound {
        what: "znacznik",
        id: id.0,
    })?;
    check_item(conn, playlist, m.item)?;
    Ok(m)
}

impl Edit {
    /// Wykonuje edycję w bieżącej transakcji; edycja bez skutku nie dodaje zmian.
    pub(crate) fn run(&self, conn: &Connection, playlist: PlaylistId, run: &mut Run) -> Result<()> {
        match self {
            Edit::SetPause { item, at, action } => {
                check_item(conn, playlist, *item)?;
                let before = read_pause(conn, *item, *at)?;
                let after = action.map(PauseRepr::from);
                if before != after {
                    run.push(
                        conn,
                        Change::Pause {
                            item: *item,
                            at: *at,
                            before,
                            after,
                        },
                    )?;
                }
            }
            Edit::AddMarker { item, marker } => {
                check_item(conn, playlist, *item)?;
                let id = new_marker(conn, *item, marker)?;
                run.created_markers.push(id);
                let stored = read_marker(conn, id)?.ok_or(Error::NotFound {
                    what: "znacznik",
                    id: id.0,
                })?;
                run.changes.push(Change::MarkerInsert { marker: stored });
            }
            Edit::UpdateMarker { id, marker } => {
                let before = existing_marker(conn, playlist, *id)?;
                let after = Marker {
                    id: *id,
                    item: before.item,
                    at: marker.at,
                    label: marker.label.clone(),
                    color: marker.color,
                };
                if before != after {
                    run.push(conn, Change::MarkerUpdate { before, after })?;
                }
            }
            Edit::RemoveMarker { id } => {
                let marker = existing_marker(conn, playlist, *id)?;
                run.push(conn, Change::MarkerDelete { marker })?;
            }
            Edit::AddItem {
                media,
                title,
                index,
                overrides,
                markers,
            } => {
                add_item(
                    conn, playlist, *media, title, *index, overrides, markers, run,
                )?;
            }
            Edit::CopyItem { source, index } => {
                let src = read_snapshot(conn, *source)?.ok_or(Error::NotFound {
                    what: "pozycja",
                    id: source.0,
                })?;
                let overrides: Vec<PauseOverride> = src
                    .overrides
                    .iter()
                    .map(|o| PauseOverride {
                        at: o.at,
                        action: o.action.into(),
                    })
                    .collect();
                let markers: Vec<NewMarker> = src.markers.iter().map(NewMarker::from).collect();
                add_item(
                    conn,
                    playlist,
                    MediaId(src.media),
                    &src.title,
                    *index,
                    &overrides,
                    &markers,
                    run,
                )?;
            }
            Edit::RemoveItem { item } => {
                check_item(conn, playlist, *item)?;
                let snap = read_snapshot(conn, *item)?.ok_or(Error::NotFound {
                    what: "pozycja",
                    id: item.0,
                })?;
                run.push(conn, Change::ItemDelete { item: snap })?;
            }
            Edit::MoveItem { item, index } => {
                check_item(conn, playlist, *item)?;
                if let Some(change) = reorder(conn, playlist, *item, *index)? {
                    run.push(conn, change)?;
                }
            }
            Edit::RenameItem { item, title } => {
                check_item(conn, playlist, *item)?;
                let before: Option<String> = conn.query_row(
                    "SELECT title FROM playlist_item WHERE id = ?1",
                    [item.0],
                    |r| r.get(0),
                )?;
                if before != *title {
                    run.push(
                        conn,
                        Change::ItemTitle {
                            item: *item,
                            before,
                            after: title.clone(),
                        },
                    )?;
                }
            }
            Edit::RenamePlaylist { name } => {
                let before = read_playlist_name(conn, playlist)?.ok_or(Error::NotFound {
                    what: "playlista",
                    id: playlist.0,
                })?;
                if before != *name {
                    run.push(
                        conn,
                        Change::PlaylistName {
                            playlist,
                            before,
                            after: name.clone(),
                        },
                    )?;
                }
            }
        }
        Ok(())
    }
}

fn new_marker(conn: &Connection, item: ItemId, m: &NewMarker) -> Result<MarkerId> {
    conn.execute(
        "INSERT INTO marker (item_id, at_frame, label, color) VALUES (?1, ?2, ?3, ?4)",
        params![item.0, frame_to_sql(m.at)?, m.label, m.color],
    )?;
    Ok(MarkerId(conn.last_insert_rowid()))
}

#[allow(clippy::too_many_arguments)]
fn add_item(
    conn: &Connection,
    playlist: PlaylistId,
    media: MediaId,
    title: &Option<String>,
    index: Option<usize>,
    overrides: &[PauseOverride],
    markers: &[NewMarker],
    run: &mut Run,
) -> Result<()> {
    let position: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_item WHERE playlist_id = ?1",
        [playlist.0],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO playlist_item (playlist_id, media_id, position, title, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![playlist.0, media.0, position, title, now_ms()],
    )?;
    let id = ItemId(conn.last_insert_rowid());
    for o in overrides {
        write_pause(conn, id, o.at, Some(o.action.into()))?;
    }
    for m in markers {
        new_marker(conn, id, m)?;
    }
    let snap = read_snapshot(conn, id)?.ok_or(Error::NotFound {
        what: "pozycja",
        id: id.0,
    })?;
    run.changes.push(Change::ItemInsert { item: snap });
    run.created_items.push(id);
    if let Some(index) = index {
        if let Some(change) = reorder(conn, playlist, id, index)? {
            run.push(conn, change)?;
        }
    }
    Ok(())
}

/// Zmiana kolejności przenosząca `item` na miejsce `index` (pozycje numerowane od 0).
/// `None`, gdy kolejność się nie zmienia.
fn reorder(
    conn: &Connection,
    playlist: PlaylistId,
    item: ItemId,
    index: usize,
) -> Result<Option<Change>> {
    let mut st = conn.prepare_cached(
        "SELECT id, position FROM playlist_item WHERE playlist_id = ?1 ORDER BY position, id",
    )?;
    let rows: Vec<(ItemId, i64)> = st
        .query_map([playlist.0], |r| Ok((ItemId(r.get(0)?), r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut order: Vec<ItemId> = rows.iter().map(|(id, _)| *id).collect();
    let Some(from) = order.iter().position(|id| *id == item) else {
        return Ok(None);
    };
    order.remove(from);
    order.insert(index.min(order.len()), item);
    if order.iter().copied().eq(rows.iter().map(|(id, _)| *id)) {
        return Ok(None);
    }

    let mut before = Vec::new();
    let mut after = Vec::new();
    for (new_pos, id) in order.iter().enumerate() {
        let old_pos = rows.iter().find(|(r, _)| r == id).map_or(0, |(_, p)| *p);
        let new_pos = new_pos as i64;
        if old_pos != new_pos {
            before.push((*id, old_pos));
            after.push((*id, new_pos));
        }
    }
    // Przy zmianie kolejności pozycje są numerowane od nowa (0..n), więc luki po usuniętych
    // pozycjach i równe wartości `position` znikają.
    if before.is_empty() {
        return Ok(None);
    }
    Ok(Some(Change::Reorder {
        playlist,
        before,
        after,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rodzaje_komend_maja_stale_unikalne_nazwy() {
        let mut names: Vec<_> = CommandKind::ALL.iter().map(|k| k.as_str()).collect();
        for k in CommandKind::ALL {
            assert_eq!(CommandKind::parse(k.as_str()), Some(k));
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CommandKind::ALL.len());
        assert_eq!(CommandKind::parse("nieznana"), None);
    }

    #[test]
    fn rodzaj_zmiany_pauzy() {
        let i = ItemId(1);
        assert_eq!(
            Command::set_pause(i, 5, Some(PauseAction::Skip)).kind,
            CommandKind::PauseSkip
        );
        assert_eq!(
            Command::set_pause(i, 5, Some(PauseAction::Length { ms: 10 })).kind,
            CommandKind::PauseLength
        );
        assert_eq!(
            Command::set_pause(i, 5, None).kind,
            CommandKind::PauseRestore
        );
    }

    #[test]
    fn zapis_zmian_w_obie_strony() {
        let marker = Marker {
            id: MarkerId(7),
            item: ItemId(3),
            at: 44_100,
            label: "Zadanie 2a – „cudzysłów”".into(),
            color: Some(0xFF_00_00),
        };
        let changes = vec![
            Change::Pause {
                item: ItemId(3),
                at: u64::MAX / 4,
                before: None,
                after: Some(PauseRepr::Length { ms: u32::MAX }),
            },
            Change::MarkerUpdate {
                before: marker.clone(),
                after: Marker {
                    color: None,
                    ..marker.clone()
                },
            },
            Change::ItemDelete {
                item: ItemSnapshot {
                    id: ItemId(3),
                    playlist: PlaylistId(1),
                    media: 9,
                    position: 2,
                    title: None,
                    created_at: 123,
                    overrides: vec![OverrideRepr {
                        at: 10,
                        action: PauseRepr::Skip,
                    }],
                    markers: vec![marker],
                },
            },
            Change::Reorder {
                playlist: PlaylistId(1),
                before: vec![(ItemId(1), 0), (ItemId(2), 1)],
                after: vec![(ItemId(1), 1), (ItemId(2), 0)],
            },
        ];
        let text = encode_changes(&changes).unwrap();
        assert_eq!(decode_changes(&text).unwrap(), changes);
        for c in &changes {
            assert_eq!(&c.inverse().inverse(), c);
        }
    }

    #[test]
    fn bledny_zapis_historii() {
        assert!(decode_changes("nie json").is_err());
        assert!(decode_changes(r#"{"v":99,"changes":[]}"#).is_err());
        assert!(decode_changes(r#"{"v":1,"changes":[{"op":"nieznana"}]}"#).is_err());
    }
}
