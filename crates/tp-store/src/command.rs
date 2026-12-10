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
use tp_core::{
    normalize_part_note, plan_part_note, DetailItemId, FrameRange, NoteChange, NotePlan, PartNote,
    PauseAction, PauseOverride, StartMarker, DEFAULT_GAP_MS, MAX_DETAIL_ITEMS, MAX_GAP_MS,
    MAX_PART_NOTES,
};

use crate::db::now_ms;
use crate::detail::{
    insert_detail_row, insert_list_row, known_total_frames, normalize_detail_list_name,
    read_detail_row, read_detail_rows, read_line_rows, read_list_row, read_list_rows,
    read_list_rows_of, DetailListId, DetailRow, ListRow, MAX_DETAIL_LISTS,
};
use crate::error::{Error, Result};
use crate::library::MediaId;
use crate::model::{
    frame_to_sql, item_playlist, read_marker, read_markers, read_overrides, read_part_note,
    read_part_notes, ItemId, Marker, MarkerId, NewMarker, PlaylistId,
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
    /// Linia szczegółowa: dodanie części (także kilku naraz).
    DetailAdd,
    DetailRemove,
    /// Zmiana kolejności części (także kilku naraz).
    DetailMove,
    DetailClear,
    /// Zmiana przerwy po części.
    DetailGap,
    /// Ustawienie lub usunięcie znacznika startu.
    DetailStart,
    /// Zapisanie bieżącej linii jako nowej listy fragmentów.
    DetailListSave,
    DetailListRename,
    DetailListRemove,
    /// Zastąpienie zawartości listy bieżącą linią.
    DetailListReplace,
    DetailListMove,
    /// Wczytanie listy do linii szczegółowej (zastępuje jej zawartość).
    DetailListLoad,
    /// Opis części: nowy (część nie miała opisu).
    PartNoteSet,
    /// Opis części: zmiana tekstu.
    PartNoteEdit,
    /// Opis części: usunięcie.
    PartNoteRemove,
}

impl CommandKind {
    pub const ALL: [CommandKind; 29] = [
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
        Self::DetailAdd,
        Self::DetailRemove,
        Self::DetailMove,
        Self::DetailClear,
        Self::DetailGap,
        Self::DetailStart,
        Self::DetailListSave,
        Self::DetailListRename,
        Self::DetailListRemove,
        Self::DetailListReplace,
        Self::DetailListMove,
        Self::DetailListLoad,
        Self::PartNoteSet,
        Self::PartNoteEdit,
        Self::PartNoteRemove,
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
            Self::DetailAdd => "detail-add",
            Self::DetailRemove => "detail-remove",
            Self::DetailMove => "detail-move",
            Self::DetailClear => "detail-clear",
            Self::DetailGap => "detail-gap",
            Self::DetailStart => "detail-start",
            Self::DetailListSave => "detail-list-save",
            Self::DetailListRename => "detail-list-rename",
            Self::DetailListRemove => "detail-list-remove",
            Self::DetailListReplace => "detail-list-replace",
            Self::DetailListMove => "detail-list-move",
            Self::DetailListLoad => "detail-list-load",
            Self::PartNoteSet => "part-note-set",
            Self::PartNoteEdit => "part-note-edit",
            Self::PartNoteRemove => "part-note-remove",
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
    /// Linia szczegółowa: nowa część z nagrania z biblioteki; `index = None` – na końcu.
    AddDetailItem {
        media: MediaId,
        range: FrameRange,
        gap_after_ms: u32,
        index: Option<usize>,
    },
    /// Usuwa część (razem ze znacznikiem startu, jeśli na niej stał).
    RemoveDetailItem {
        id: DetailItemId,
    },
    /// Przenosi części (w ich obecnej kolejności) na miejsce `index`, liczone w linii po
    /// wyjęciu przenoszonych części.
    MoveDetailItems {
        ids: Vec<DetailItemId>,
        index: usize,
    },
    /// Usuwa wszystkie części (i znacznik startu).
    ClearDetailLine,
    SetDetailGap {
        id: DetailItemId,
        gap_after_ms: u32,
    },
    /// Znacznik startu PLAY; `None` = od początku linii. Ramka spoza części jest
    /// przycinana do jej zakresu.
    SetDetailStart {
        start: Option<StartMarker>,
    },
    /// Zapisuje kopię bieżącej linii jako nową listę na końcu „Zapisanych fragmentów”.
    SaveDetailList {
        name: String,
    },
    RenameDetailList {
        id: DetailListId,
        name: String,
    },
    RemoveDetailList {
        id: DetailListId,
    },
    /// Zastępuje zawartość listy kopią bieżącej linii (nazwa i miejsce bez zmian).
    ReplaceDetailList {
        id: DetailListId,
    },
    /// Przenosi listę na miejsce `index` (liczone po wyjęciu listy).
    MoveDetailList {
        id: DetailListId,
        index: usize,
    },
    /// Zastępuje bieżącą linię kopią listy.
    LoadDetailList {
        id: DetailListId,
    },
    /// Opis części zakotwiczony dokładnie w ramce `at` pozycji (jak [`Edit::SetPause`]);
    /// tekst jest normalizowany (`tp_core::normalize_part_note`), a `None` albo pusty po
    /// normalizacji usuwa opis. Zwykle używane przez [`Command::part_note`].
    SetPartNote {
        item: ItemId,
        at: u64,
        text: Option<String>,
    },
}

/// Nowa część linii szczegółowej (wejście [`Command::detail_add_parts`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewDetailPart {
    pub media: MediaId,
    /// Zakres w ramkach źródła nagrania.
    pub range: FrameRange,
    /// Cisza po części, ms (0 – [`MAX_GAP_MS`]).
    pub gap_after_ms: u32,
}

impl NewDetailPart {
    /// Część z domyślną przerwą ([`DEFAULT_GAP_MS`]).
    pub fn new(media: MediaId, range: FrameRange) -> Self {
        Self {
            media,
            range,
            gap_after_ms: DEFAULT_GAP_MS,
        }
    }

    pub fn with_gap(mut self, gap_after_ms: u32) -> Self {
        self.gap_after_ms = gap_after_ms;
        self
    }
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

    /// Dodaje część do linii szczegółowej z domyślną przerwą ([`DEFAULT_GAP_MS`]).
    pub fn detail_add(media: MediaId, range: FrameRange, index: Option<usize>) -> Self {
        Self::detail_add_many([(media, range)], index)
    }

    /// Dodaje kilka części naraz z domyślną przerwą – patrz [`Command::detail_add_parts`].
    pub fn detail_add_many(
        parts: impl IntoIterator<Item = (MediaId, FrameRange)>,
        index: Option<usize>,
    ) -> Self {
        Self::detail_add_parts(
            parts
                .into_iter()
                .map(|(media, range)| NewDetailPart::new(media, range)),
            index,
        )
    }

    /// Dodaje kilka części naraz (zaznaczenie Ctrl/Shift na widmie, przeciągnięcie albo
    /// menu) – **jeden** krok cofania. Każda część ma własną przerwę (np. długość zaznaczonej
    /// pauzy za nią albo 0). Części trafiają w podanej kolejności (UI podaje kolejność
    /// z nagrania) na kolejne miejsca od `index` (`None` – na koniec).
    pub fn detail_add_parts(
        parts: impl IntoIterator<Item = NewDetailPart>,
        index: Option<usize>,
    ) -> Self {
        Self::composite(
            CommandKind::DetailAdd,
            parts
                .into_iter()
                .enumerate()
                .map(|(i, p)| Edit::AddDetailItem {
                    media: p.media,
                    range: p.range,
                    gap_after_ms: p.gap_after_ms,
                    index: index.map(|x| x + i),
                }),
        )
    }

    /// Usuwa części (jedną lub kilka) – jeden krok cofania.
    pub fn detail_remove(ids: impl IntoIterator<Item = DetailItemId>) -> Self {
        Self::composite(
            CommandKind::DetailRemove,
            ids.into_iter().map(|id| Edit::RemoveDetailItem { id }),
        )
    }

    /// Przenosi części (jedną lub kilka) na miejsce `index`.
    pub fn detail_move(ids: impl IntoIterator<Item = DetailItemId>, index: usize) -> Self {
        Self::new(
            CommandKind::DetailMove,
            Edit::MoveDetailItems {
                ids: ids.into_iter().collect(),
                index,
            },
        )
    }

    pub fn detail_clear() -> Self {
        Self::new(CommandKind::DetailClear, Edit::ClearDetailLine)
    }

    /// Ta sama przerwa po wskazanych częściach (jednej albo wszystkich) – jeden krok.
    pub fn detail_set_gap(ids: impl IntoIterator<Item = DetailItemId>, gap_after_ms: u32) -> Self {
        Self::composite(
            CommandKind::DetailGap,
            ids.into_iter()
                .map(|id| Edit::SetDetailGap { id, gap_after_ms }),
        )
    }

    pub fn detail_set_start(start: Option<StartMarker>) -> Self {
        Self::new(CommandKind::DetailStart, Edit::SetDetailStart { start })
    }

    pub fn detail_list_save(name: impl Into<String>) -> Self {
        Self::new(
            CommandKind::DetailListSave,
            Edit::SaveDetailList { name: name.into() },
        )
    }

    pub fn detail_list_rename(id: DetailListId, name: impl Into<String>) -> Self {
        Self::new(
            CommandKind::DetailListRename,
            Edit::RenameDetailList {
                id,
                name: name.into(),
            },
        )
    }

    pub fn detail_list_remove(id: DetailListId) -> Self {
        Self::new(CommandKind::DetailListRemove, Edit::RemoveDetailList { id })
    }

    pub fn detail_list_replace(id: DetailListId) -> Self {
        Self::new(
            CommandKind::DetailListReplace,
            Edit::ReplaceDetailList { id },
        )
    }

    pub fn detail_list_move(id: DetailListId, index: usize) -> Self {
        Self::new(
            CommandKind::DetailListMove,
            Edit::MoveDetailList { id, index },
        )
    }

    pub fn detail_list_load(id: DetailListId) -> Self {
        Self::new(CommandKind::DetailListLoad, Edit::LoadDetailList { id })
    }

    /// Ustawia, zmienia albo usuwa (pusty tekst) opis części `index` pozycji `item` – jeden
    /// krok cofania. `parts` – bieżące części nagrania (np. `tp_core::sound_parts`), `notes` –
    /// bieżące opisy pozycji ([`crate::Store::part_notes`]). Rodzaj komendy (ustaw / zmień /
    /// usuń) wynika ze stanu. `None`, gdy `index` jest spoza listy albo nic by się nie
    /// zmieniło. Reguły kotwiczenia: `tp_core::plan_part_note`.
    pub fn part_note(
        item: ItemId,
        parts: &[FrameRange],
        notes: &[PartNote],
        index: usize,
        text: &str,
    ) -> Option<Self> {
        plan_part_note(parts, notes, index, text).map(|plan| Self::from_note_plan(item, plan))
    }

    /// Komenda z gotowego planu `tp_core::plan_part_note`.
    pub fn from_note_plan(item: ItemId, plan: NotePlan) -> Self {
        let kind = match plan.change {
            NoteChange::Set => CommandKind::PartNoteSet,
            NoteChange::Edit => CommandKind::PartNoteEdit,
            NoteChange::Remove => CommandKind::PartNoteRemove,
        };
        let removals = plan.remove.into_iter().map(|at| Edit::SetPartNote {
            item,
            at,
            text: None,
        });
        let set = plan.set.map(|n| Edit::SetPartNote {
            item,
            at: n.at,
            text: Some(n.text),
        });
        Self::composite(kind, removals.chain(set))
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
    /// Opisy części (od schematu 4; starsze zapisy historii ich nie mają).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) notes: Vec<NoteRepr>,
}

/// Opis części w zapisie historii.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NoteRepr {
    pub(crate) at: u64,
    pub(crate) text: String,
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
    /// Część linii szczegółowej albo zapisanej listy (pełny wiersz).
    DetailInsert {
        item: DetailRow,
    },
    DetailDelete {
        item: DetailRow,
    },
    /// Pozycje części jednej linii (identyfikator, `position`) przed i po.
    DetailReorder {
        playlist: PlaylistId,
        #[serde(default)]
        list: Option<DetailListId>,
        before: Vec<(i64, i64)>,
        after: Vec<(i64, i64)>,
    },
    DetailGap {
        item: i64,
        before: u32,
        after: u32,
    },
    DetailStart {
        item: i64,
        before: Option<u64>,
        after: Option<u64>,
    },
    DetailListInsert {
        list: ListRow,
    },
    DetailListDelete {
        list: ListRow,
    },
    DetailListName {
        list: DetailListId,
        before: String,
        after: String,
    },
    DetailListReorder {
        playlist: PlaylistId,
        before: Vec<(DetailListId, i64)>,
        after: Vec<(DetailListId, i64)>,
    },
    /// Opis części pozycji zakotwiczony w ramce `at` (`None` = brak opisu).
    PartNote {
        item: ItemId,
        at: u64,
        before: Option<String>,
        after: Option<String>,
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
    /// Pozycje, których pauzy, znaczniki lub opisy części się zmieniły (także wstawione
    /// i usunięte).
    pub items: std::collections::BTreeSet<ItemId>,
    /// Zmienił się skład, kolejność lub nazwy pozycji playlisty.
    pub item_list: bool,
    /// Zmieniła się nazwa playlisty.
    pub playlist_name: bool,
    /// Zmieniła się robocza linia szczegółowa (części, kolejność, przerwy, znacznik startu).
    pub detail_line: bool,
    /// Zmieniły się zapisane listy fragmentów (skład, nazwy, kolejność, zawartość).
    pub detail_lists: bool,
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
            Self::DetailInsert { item } => Self::DetailDelete { item },
            Self::DetailDelete { item } => Self::DetailInsert { item },
            Self::DetailReorder {
                playlist,
                list,
                before,
                after,
            } => Self::DetailReorder {
                playlist,
                list,
                before: after,
                after: before,
            },
            Self::DetailGap {
                item,
                before,
                after,
            } => Self::DetailGap {
                item,
                before: after,
                after: before,
            },
            Self::DetailStart {
                item,
                before,
                after,
            } => Self::DetailStart {
                item,
                before: after,
                after: before,
            },
            Self::DetailListInsert { list } => Self::DetailListDelete { list },
            Self::DetailListDelete { list } => Self::DetailListInsert { list },
            Self::DetailListName {
                list,
                before,
                after,
            } => Self::DetailListName {
                list,
                before: after,
                after: before,
            },
            Self::DetailListReorder {
                playlist,
                before,
                after,
            } => Self::DetailListReorder {
                playlist,
                before: after,
                after: before,
            },
            Self::PartNote {
                item,
                at,
                before,
                after,
            } => Self::PartNote {
                item,
                at,
                before: after,
                after: before,
            },
        }
    }

    pub(crate) fn record(&self, out: &mut Affected) {
        match self {
            Self::Pause { item, .. } | Self::PartNote { item, .. } => {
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
            Self::DetailInsert { item } | Self::DetailDelete { item } => match item.list {
                None => out.detail_line = true,
                Some(_) => out.detail_lists = true,
            },
            Self::DetailReorder { list, .. } => match list {
                None => out.detail_line = true,
                Some(_) => out.detail_lists = true,
            },
            Self::DetailGap { .. } | Self::DetailStart { .. } => out.detail_line = true,
            Self::DetailListInsert { .. }
            | Self::DetailListDelete { .. }
            | Self::DetailListName { .. }
            | Self::DetailListReorder { .. } => out.detail_lists = true,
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
            Self::DetailInsert { item } => insert_detail_row(conn, item),
            Self::DetailDelete { item } => {
                let current = read_detail_row(conn, item.id)?;
                expect(current.as_ref() == Some(item), || {
                    format!("część linii {} różni się od zapisu", item.id.0)
                })?;
                conn.execute("DELETE FROM detail_item WHERE id = ?1", [item.id.0])?;
                Ok(())
            }
            Self::DetailReorder {
                playlist,
                list,
                before,
                after,
            } => {
                for (id, pos) in before {
                    let current = read_detail_row(conn, DetailItemId(*id))?
                        .map(|r| (r.playlist, r.list, r.position));
                    expect(current == Some((*playlist, *list, *pos)), || {
                        format!("kolejność części {id}: jest {current:?}")
                    })?;
                }
                for (id, pos) in after {
                    conn.execute(
                        "UPDATE detail_item SET position = ?2 WHERE id = ?1",
                        params![id, pos],
                    )?;
                }
                Ok(())
            }
            Self::DetailGap {
                item,
                before,
                after,
            } => {
                let current = read_detail_row(conn, DetailItemId(*item))?.map(|r| r.gap_ms);
                expect(current == Some(*before), || {
                    format!("przerwa części {item}: jest {current:?}")
                })?;
                conn.execute(
                    "UPDATE detail_item SET gap_after_ms = ?2 WHERE id = ?1",
                    params![item, after],
                )?;
                Ok(())
            }
            Self::DetailStart {
                item,
                before,
                after,
            } => {
                let current = read_detail_row(conn, DetailItemId(*item))?.map(|r| r.start_at);
                expect(current == Some(*before), || {
                    format!("znacznik startu części {item}: jest {current:?}")
                })?;
                conn.execute(
                    "UPDATE detail_item SET start_at = ?2 WHERE id = ?1",
                    params![item, after.map(frame_to_sql).transpose()?],
                )?;
                Ok(())
            }
            Self::DetailListInsert { list } => insert_list_row(conn, list),
            Self::DetailListDelete { list } => {
                let current = read_list_row(conn, list.id)?;
                expect(current.as_ref() == Some(list), || {
                    format!("lista fragmentów {} różni się od zapisu", list.id.0)
                })?;
                // Części usuwają osobne zmiany zapisane wcześniej w tej samej komendzie.
                let has_items: bool = conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM detail_item WHERE list_id = ?1)",
                    [list.id.0],
                    |r| r.get(0),
                )?;
                expect(!has_items, || {
                    format!("lista fragmentów {} ma jeszcze części", list.id.0)
                })?;
                conn.execute("DELETE FROM detail_list WHERE id = ?1", [list.id.0])?;
                Ok(())
            }
            Self::DetailListName {
                list,
                before,
                after,
            } => {
                let current = read_list_row(conn, *list)?.map(|r| r.name);
                expect(current.as_ref() == Some(before), || {
                    format!("nazwa listy fragmentów {}: jest {current:?}", list.0)
                })?;
                conn.execute(
                    "UPDATE detail_list SET name = ?2 WHERE id = ?1",
                    params![list.0, after],
                )?;
                Ok(())
            }
            Self::DetailListReorder {
                playlist,
                before,
                after,
            } => {
                for (id, pos) in before {
                    let current = read_list_row(conn, *id)?.map(|r| (r.playlist, r.position));
                    expect(current == Some((*playlist, *pos)), || {
                        format!("kolejność listy fragmentów {}: jest {current:?}", id.0)
                    })?;
                }
                for (id, pos) in after {
                    conn.execute(
                        "UPDATE detail_list SET position = ?2 WHERE id = ?1",
                        params![id.0, pos],
                    )?;
                }
                Ok(())
            }
            Self::PartNote {
                item,
                at,
                before,
                after,
            } => {
                let current = read_part_note(conn, *item, *at)?;
                expect(current == *before, || {
                    format!("opis części {at} pozycji {}: jest {current:?}", item.0)
                })?;
                write_part_note(conn, *item, *at, after.as_deref())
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

pub(crate) fn write_part_note(
    conn: &Connection,
    item: ItemId,
    at: u64,
    text: Option<&str>,
) -> Result<()> {
    let at = frame_to_sql(at)?;
    match text {
        None => {
            conn.execute(
                "DELETE FROM part_note WHERE item_id = ?1 AND at_frame = ?2",
                params![item.0, at],
            )?;
        }
        Some(text) => {
            conn.execute(
                "INSERT INTO part_note (item_id, at_frame, text) VALUES (?1, ?2, ?3)
                 ON CONFLICT (item_id, at_frame) DO UPDATE SET text = excluded.text",
                params![item.0, at, text],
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
    for n in &s.notes {
        write_part_note(conn, s.id, n.at, Some(&n.text))?;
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
        notes: read_part_notes(conn, id)?
            .into_iter()
            .map(|n| NoteRepr {
                at: n.at,
                text: n.text,
            })
            .collect(),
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
    pub(crate) created_detail_items: Vec<DetailItemId>,
    pub(crate) created_detail_lists: Vec<DetailListId>,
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
                    conn,
                    playlist,
                    *media,
                    title,
                    *index,
                    overrides,
                    markers,
                    &[],
                    run,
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
                    &src.notes,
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
            Edit::AddDetailItem {
                media,
                range,
                gap_after_ms,
                index,
            } => add_detail_item(conn, playlist, *media, *range, *gap_after_ms, *index, run)?,
            Edit::RemoveDetailItem { id } => {
                let item = working_detail(conn, playlist, *id)?;
                run.push(conn, Change::DetailDelete { item })?;
            }
            Edit::MoveDetailItems { ids, index } => {
                for id in ids {
                    working_detail(conn, playlist, *id)?;
                }
                let rows = read_detail_rows(conn, playlist)?;
                if let Some(change) = reorder_detail(&rows, playlist, None, ids, *index) {
                    run.push(conn, change)?;
                }
            }
            Edit::ClearDetailLine => {
                for item in read_detail_rows(conn, playlist)? {
                    run.push(conn, Change::DetailDelete { item })?;
                }
            }
            Edit::SetDetailGap { id, gap_after_ms } => {
                check_gap(*gap_after_ms)?;
                let row = working_detail(conn, playlist, *id)?;
                if row.gap_ms != *gap_after_ms {
                    run.push(
                        conn,
                        Change::DetailGap {
                            item: id.0,
                            before: row.gap_ms,
                            after: *gap_after_ms,
                        },
                    )?;
                }
            }
            Edit::SetDetailStart { start } => set_detail_start(conn, playlist, *start, run)?,
            Edit::SaveDetailList { name } => {
                let name = normalize_detail_list_name(name)?;
                let lists = read_list_rows_of(conn, playlist)?;
                if lists.len() >= MAX_DETAIL_LISTS {
                    return Err(Error::DetailLimit("liczba zapisanych list"));
                }
                let position = lists.iter().map(|l| l.position + 1).max().unwrap_or(0);
                conn.execute(
                    "INSERT INTO detail_list (playlist_id, name, position, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![playlist.0, name, position, now_ms()],
                )?;
                let id = DetailListId(conn.last_insert_rowid());
                let list = read_list_row(conn, id)?.ok_or(Error::NotFound {
                    what: "lista fragmentów",
                    id: id.0,
                })?;
                run.changes.push(Change::DetailListInsert { list });
                run.created_detail_lists.push(id);
                let rows = read_detail_rows(conn, playlist)?;
                copy_detail_rows(conn, playlist, Some(id), &rows, run)?;
            }
            Edit::RenameDetailList { id, name } => {
                let list = existing_list(conn, playlist, *id)?;
                let name = normalize_detail_list_name(name)?;
                if list.name != name {
                    run.push(
                        conn,
                        Change::DetailListName {
                            list: *id,
                            before: list.name,
                            after: name,
                        },
                    )?;
                }
            }
            Edit::RemoveDetailList { id } => {
                let list = existing_list(conn, playlist, *id)?;
                for item in read_list_rows(conn, *id)? {
                    run.push(conn, Change::DetailDelete { item })?;
                }
                run.push(conn, Change::DetailListDelete { list })?;
            }
            Edit::ReplaceDetailList { id } => {
                existing_list(conn, playlist, *id)?;
                let source = read_detail_rows(conn, playlist)?;
                replace_line(conn, playlist, Some(*id), &source, run)?;
            }
            Edit::MoveDetailList { id, index } => {
                existing_list(conn, playlist, *id)?;
                let order: Vec<(DetailListId, i64)> = read_list_rows_of(conn, playlist)?
                    .iter()
                    .map(|l| (l.id, l.position))
                    .collect();
                if let Some((before, after)) = reorder_positions(&order, &[*id], *index) {
                    run.push(
                        conn,
                        Change::DetailListReorder {
                            playlist,
                            before,
                            after,
                        },
                    )?;
                }
            }
            Edit::LoadDetailList { id } => {
                existing_list(conn, playlist, *id)?;
                let source = read_list_rows(conn, *id)?;
                replace_line(conn, playlist, None, &source, run)?;
            }
            Edit::SetPartNote { item, at, text } => {
                check_item(conn, playlist, *item)?;
                if !PartNote::anchor_is_valid(*at) {
                    return Err(Error::InvalidData(format!(
                        "kotwica opisu poza zakresem: {at}"
                    )));
                }
                let before = read_part_note(conn, *item, *at)?;
                let after = text.as_deref().and_then(normalize_part_note);
                if before.is_none() && after.is_some() {
                    check_note_limit(conn, *item)?;
                }
                if before != after {
                    run.push(
                        conn,
                        Change::PartNote {
                            item: *item,
                            at: *at,
                            before,
                            after,
                        },
                    )?;
                }
            }
        }
        Ok(())
    }
}

/// Pozycja może mieć najwyżej [`MAX_PART_NOTES`] opisów.
fn check_note_limit(conn: &Connection, item: ItemId) -> Result<()> {
    let n: i64 = conn
        .prepare_cached("SELECT COUNT(*) FROM part_note WHERE item_id = ?1")?
        .query_row([item.0], |r| r.get(0))?;
    if usize::try_from(n).unwrap_or(usize::MAX) >= MAX_PART_NOTES {
        return Err(Error::DetailLimit("liczba opisów części"));
    }
    Ok(())
}

fn check_gap(gap_after_ms: u32) -> Result<()> {
    if gap_after_ms > MAX_GAP_MS {
        return Err(Error::InvalidDetailItem("przerwa po części"));
    }
    Ok(())
}

/// Część roboczej linii playlisty (nie zapisanej listy).
fn working_detail(conn: &Connection, playlist: PlaylistId, id: DetailItemId) -> Result<DetailRow> {
    let row = read_detail_row(conn, id)?
        .filter(|r| r.list.is_none())
        .ok_or(Error::NotFound {
            what: "część linii szczegółowej",
            id: id.0,
        })?;
    if row.playlist != playlist {
        return Err(Error::WrongPlaylist);
    }
    Ok(row)
}

fn existing_list(conn: &Connection, playlist: PlaylistId, id: DetailListId) -> Result<ListRow> {
    let list = read_list_row(conn, id)?.ok_or(Error::NotFound {
        what: "lista fragmentów",
        id: id.0,
    })?;
    if list.playlist != playlist {
        return Err(Error::WrongPlaylist);
    }
    Ok(list)
}

/// Wstawia nowy wiersz części (identyfikator nadaje baza) i dopisuje zmianę do komendy.
fn insert_new_detail(
    conn: &Connection,
    template: &DetailRow,
    run: &mut Run,
) -> Result<DetailItemId> {
    conn.execute(
        "INSERT INTO detail_item (playlist_id, list_id, position, media_sha256, media_ext,
             media_name, start_frame, end_frame, gap_after_ms, start_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            template.playlist.0,
            template.list.map(|l| l.0),
            template.position,
            template.sha256,
            template.ext,
            template.name,
            frame_to_sql(template.start)?,
            frame_to_sql(template.end)?,
            template.gap_ms,
            template.start_at.map(frame_to_sql).transpose()?,
            template.created_at
        ],
    )?;
    let id = DetailItemId(conn.last_insert_rowid());
    let item = read_detail_row(conn, id)?.ok_or(Error::NotFound {
        what: "część linii szczegółowej",
        id: id.0,
    })?;
    run.changes.push(Change::DetailInsert { item });
    Ok(id)
}

/// `sha256`, `ext`, `original_name`, `duration_ms`, `sample_rate` z tabeli `media`.
type MediaColumns = (String, String, String, Option<i64>, Option<i64>);

fn add_detail_item(
    conn: &Connection,
    playlist: PlaylistId,
    media: MediaId,
    range: FrameRange,
    gap_after_ms: u32,
    index: Option<usize>,
    run: &mut Run,
) -> Result<()> {
    // Pola `FrameRange` są publiczne – zakres sprawdzany jeszcze raz (pusty, odwrócony, za
    // `MAX_SOURCE_FRAMES`).
    let range =
        FrameRange::new(range.start, range.end).ok_or(Error::InvalidDetailItem("zakres części"))?;
    check_gap(gap_after_ms)?;
    let (sha256, ext, name, duration_ms, sample_rate): MediaColumns = conn
        .query_row(
            "SELECT sha256, ext, original_name, duration_ms, sample_rate FROM media WHERE id = ?1",
            [media.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or(Error::MediaNotFound)?;
    // Koniec nie dalej niż znana długość nagrania; zakres zaczynający się za końcem jest błędem.
    let range = match known_total_frames(duration_ms, sample_rate) {
        Some(total) => range
            .clamp_to(total)
            .ok_or(Error::InvalidDetailItem("zakres części za końcem nagrania"))?,
        None => range,
    };
    // Liczba części i następna pozycja jednym zapytaniem (bez czytania całej linii).
    let (count, next_position): (i64, i64) = conn
        .prepare_cached(
            "SELECT COUNT(*), COALESCE(MAX(position) + 1, 0) FROM detail_item
             WHERE playlist_id = ?1 AND list_id IS NULL",
        )?
        .query_row([playlist.0], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_DETAIL_ITEMS {
        return Err(Error::DetailLimit("liczba części linii"));
    }
    let id = insert_new_detail(
        conn,
        &DetailRow {
            id: DetailItemId(0),
            playlist,
            list: None,
            position: next_position,
            sha256,
            ext,
            name,
            start: range.start,
            end: range.end,
            gap_ms: gap_after_ms,
            start_at: None,
            created_at: now_ms(),
        },
        run,
    )?;
    run.created_detail_items.push(id);
    if let Some(index) = index {
        let rows = read_detail_rows(conn, playlist)?;
        if let Some(change) = reorder_detail(&rows, playlist, None, &[id], index) {
            run.push(conn, change)?;
        }
    }
    Ok(())
}

/// Kopiuje części (z przerwami i znacznikiem startu) do pustej linii `list`.
fn copy_detail_rows(
    conn: &Connection,
    playlist: PlaylistId,
    list: Option<DetailListId>,
    rows: &[DetailRow],
    run: &mut Run,
) -> Result<()> {
    let now = now_ms();
    for (pos, row) in rows.iter().enumerate() {
        let id = insert_new_detail(
            conn,
            &DetailRow {
                playlist,
                list,
                position: pos as i64,
                created_at: now,
                ..row.clone()
            },
            run,
        )?;
        if list.is_none() {
            run.created_detail_items.push(id);
        }
    }
    Ok(())
}

/// Zastępuje zawartość linii (roboczej albo listy) kopią `source`; bez zmian, gdy treść
/// jest już taka sama.
fn replace_line(
    conn: &Connection,
    playlist: PlaylistId,
    target: Option<DetailListId>,
    source: &[DetailRow],
    run: &mut Run,
) -> Result<()> {
    let current = read_line_rows(conn, playlist, target)?;
    let key = |r: &DetailRow| (r.sha256.clone(), r.start, r.end, r.gap_ms, r.start_at);
    if current.iter().map(key).eq(source.iter().map(key)) {
        return Ok(());
    }
    for item in current {
        run.push(conn, Change::DetailDelete { item })?;
    }
    copy_detail_rows(conn, playlist, target, source, run)
}

/// Znacznik startu: najpierw zdjęcie starego (indeks: jeden na linię), potem nowy.
fn set_detail_start(
    conn: &Connection,
    playlist: PlaylistId,
    start: Option<StartMarker>,
    run: &mut Run,
) -> Result<()> {
    let rows = read_detail_rows(conn, playlist)?;
    let current = rows.iter().find(|r| r.start_at.is_some());
    let target = match start {
        Some(m) => {
            let row = working_detail(conn, playlist, m.item)?;
            let range = FrameRange::new(row.start, row.end)
                .ok_or(Error::InvalidDetailItem("zakres części"))?;
            Some((row.id, range.clamp(m.at)))
        }
        None => None,
    };
    if let (Some(cur), Some((id, at))) = (current, target) {
        if cur.id == id {
            if cur.start_at != Some(at) {
                run.push(
                    conn,
                    Change::DetailStart {
                        item: id.0,
                        before: cur.start_at,
                        after: Some(at),
                    },
                )?;
            }
            return Ok(());
        }
    }
    if let Some(cur) = current {
        run.push(
            conn,
            Change::DetailStart {
                item: cur.id.0,
                before: cur.start_at,
                after: None,
            },
        )?;
    }
    if let Some((id, at)) = target {
        run.push(
            conn,
            Change::DetailStart {
                item: id.0,
                before: None,
                after: Some(at),
            },
        )?;
    }
    Ok(())
}

/// Zmiana kolejności przed i po.
type Positions<T> = Vec<(T, i64)>;

/// Nowa kolejność: `moved` (w obecnej kolejności) na miejscu `index` w liście bez nich;
/// numeracja od nowa 0..n. `None`, gdy nic się nie zmienia.
fn reorder_positions<T: Copy + PartialEq>(
    order: &[(T, i64)],
    moved: &[T],
    index: usize,
) -> Option<(Positions<T>, Positions<T>)> {
    let picked: Vec<T> = order
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| moved.contains(id))
        .collect();
    if picked.is_empty() {
        return None;
    }
    let mut rest: Vec<T> = order
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !moved.contains(id))
        .collect();
    let at = index.min(rest.len());
    rest.splice(at..at, picked);
    let mut before = Vec::new();
    let mut after = Vec::new();
    for (new_pos, id) in rest.iter().enumerate() {
        let old_pos = order.iter().find(|(r, _)| r == id).map_or(0, |(_, p)| *p);
        let new_pos = new_pos as i64;
        if old_pos != new_pos {
            before.push((*id, old_pos));
            after.push((*id, new_pos));
        }
    }
    (!before.is_empty()).then_some((before, after))
}

fn reorder_detail(
    rows: &[DetailRow],
    playlist: PlaylistId,
    list: Option<DetailListId>,
    moved: &[DetailItemId],
    index: usize,
) -> Option<Change> {
    let order: Vec<(i64, i64)> = rows.iter().map(|r| (r.id.0, r.position)).collect();
    let moved: Vec<i64> = moved.iter().map(|m| m.0).collect();
    reorder_positions(&order, &moved, index).map(|(before, after)| Change::DetailReorder {
        playlist,
        list,
        before,
        after,
    })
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
    notes: &[NoteRepr],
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
    for n in notes {
        write_part_note(conn, id, n.at, Some(&n.text))?;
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
                    notes: vec![NoteRepr {
                        at: 15,
                        text: "Dialog".into(),
                    }],
                },
            },
            Change::Reorder {
                playlist: PlaylistId(1),
                before: vec![(ItemId(1), 0), (ItemId(2), 1)],
                after: vec![(ItemId(1), 1), (ItemId(2), 0)],
            },
            Change::PartNote {
                item: ItemId(3),
                at: 77,
                before: None,
                after: Some("Pytanie „2”".into()),
            },
        ];
        let text = encode_changes(&changes).unwrap();
        assert_eq!(decode_changes(&text).unwrap(), changes);
        for c in &changes {
            assert_eq!(&c.inverse().inverse(), c);
        }
        // Zapis pozycji sprzed schematu 4 (bez opisów) nadal się wczytuje.
        let old = r#"{"v":1,"changes":[{"op":"item_delete","item":{"id":3,"playlist":1,"media":9,"position":2,"title":null,"created_at":123,"overrides":[],"markers":[]}}]}"#;
        match &decode_changes(old).unwrap()[0] {
            Change::ItemDelete { item } => assert!(item.notes.is_empty()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn zapis_zmian_linii_szczegolowej_w_obie_strony() {
        let row = DetailRow {
            id: DetailItemId(4),
            playlist: PlaylistId(1),
            list: Some(DetailListId(2)),
            position: 3,
            sha256: "a".repeat(64),
            ext: "mp3".into(),
            name: "Lekcja „1”.mp3".into(),
            start: 10,
            end: u64::MAX / 4,
            gap_ms: 600,
            start_at: Some(11),
            created_at: 5,
        };
        let list = ListRow {
            id: DetailListId(2),
            playlist: PlaylistId(1),
            name: "Fragmenty 1".into(),
            position: 0,
            created_at: 5,
        };
        let changes = vec![
            Change::DetailListInsert { list: list.clone() },
            Change::DetailInsert { item: row.clone() },
            Change::DetailDelete {
                item: DetailRow { list: None, ..row },
            },
            Change::DetailReorder {
                playlist: PlaylistId(1),
                list: None,
                before: vec![(4, 0)],
                after: vec![(4, 1)],
            },
            Change::DetailGap {
                item: 4,
                before: 600,
                after: 0,
            },
            Change::DetailStart {
                item: 4,
                before: None,
                after: Some(12),
            },
            Change::DetailListName {
                list: list.id,
                before: "a".into(),
                after: "b".into(),
            },
            Change::DetailListReorder {
                playlist: PlaylistId(1),
                before: vec![(list.id, 0)],
                after: vec![(list.id, 1)],
            },
            Change::DetailListDelete { list },
        ];
        let text = encode_changes(&changes).unwrap();
        assert_eq!(decode_changes(&text).unwrap(), changes);
        for c in &changes {
            assert_eq!(&c.inverse().inverse(), c);
            assert_eq!(c.media(), None);
        }
        // Wiersz zapisany bez `list` (pole opcjonalne) to część roboczej linii.
        let text = text.replace(r#""list":null,"#, "");
        assert_eq!(decode_changes(&text).unwrap(), changes);
    }

    #[test]
    fn kolejnosc_przy_przenoszeniu_kilku() {
        let order = [(1, 0), (2, 1), (3, 2), (4, 3)];
        let (before, after) = reorder_positions(&order, &[4, 2], 0).unwrap();
        // Przenoszone w obecnej kolejności: 2, 4, potem reszta.
        assert_eq!(after, vec![(2, 0), (4, 1), (1, 2), (3, 3)]);
        assert_eq!(before, vec![(2, 1), (4, 3), (1, 0), (3, 2)]);
        assert!(reorder_positions(&order, &[1], 0).is_none());
        assert!(reorder_positions(&order, &[9], 0).is_none());
        let (_, after) = reorder_positions(&order, &[1], 99).unwrap();
        assert_eq!(after.last(), Some(&(1, 3)));
    }

    #[test]
    fn bledny_zapis_historii() {
        assert!(decode_changes("nie json").is_err());
        assert!(decode_changes(r#"{"v":99,"changes":[]}"#).is_err());
        assert!(decode_changes(r#"{"v":1,"changes":[{"op":"nieznana"}]}"#).is_err());
    }
}
