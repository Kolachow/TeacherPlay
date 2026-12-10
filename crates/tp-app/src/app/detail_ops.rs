//! Zaznaczenie na widmie, linia szczegółowa z wieloma częściami i „Zapisane fragmenty”
//! w oknie głównym (PLAN.md §13): odtwarzanie (zaznaczenie, dwuklik, sekwencja linii),
//! komendy `detail_*` (każda = jeden krok Ctrl+Z), dane do rysowania i przejęcie
//! fragmentu z 1.0.
//!
//! Odtwarzacz ma jedno źródło naraz: nagranie (z zakresami zaznaczenia albo bez) albo
//! sekwencję linii szczegółowej. Gdy gra linia, [`SeqInfo::resume`] pamięta miejsce w
//! otwartym nagraniu; pierwsza czynność na widmie wczytuje nagranie z powrotem w tym
//! miejscu ([`TeacherPlayApp::ensure_file_loaded`]).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tp_audio::{PeakCache, PlaybackMode, PlaybackState, SeqPos};
use tp_core::{
    DetailItemId, FrameRange, LevelEnvelope, PlayFrom, Schedule, StartMarker, MAX_GAP_MS,
};
use tp_store::{
    Command, DetailEntry, DetailListId, MediaId, NewDetailPart, PlaylistId, RecordingState,
};

use super::TeacherPlayApp;
use crate::detail::play::{
    self, default_list_name, len_ms, part_number, play_target, recording_indices, summarize, Focus,
    PlayTarget,
};
use crate::detail::LineEvent;
use crate::panels::{DetailListRow, DetailListsEvent, Dialog, PromptKind};
use crate::waveform::labels::{format_duration, DurationText};
use crate::waveform::WaveformData;

/// Grająca sekwencja linii szczegółowej.
pub(super) struct SeqInfo {
    /// Część linii każdego odcinka (kursor na linii).
    pub items: Vec<DetailItemId>,
    /// Plik każdego odcinka (kursor na widmie, gdy to otwarte nagranie).
    pub paths: Vec<PathBuf>,
    /// Miejsce w otwartym nagraniu (ramka źródła) – powrót po sekwencji.
    pub resume: u64,
}

/// Część linii przygotowana do rysowania (odświeżana przy zmianach, nie co klatkę).
pub(super) struct LineRow {
    pub id: DetailItemId,
    pub media: Option<MediaId>,
    pub caption: String,
    pub range: FrameRange,
    pub len_ms: u64,
    pub gap_ms: u32,
    pub color_index: usize,
    pub missing: bool,
}

/// Dane linii i list otwartej playlisty.
#[derive(Default)]
pub(super) struct DetailData {
    pub rows: Vec<LineRow>,
    pub start: Option<StartMarker>,
    pub title: String,
    /// Są części z nagraniem (PLAY ma co grać).
    pub playable: bool,
    pub lists: Vec<DetailListRow>,
    /// Widma nagrań z linii (z cache na dysku; `None` – brak cache albo pliku).
    pub recordings: HashMap<MediaId, Option<WaveformData>>,
}

impl TeacherPlayApp {
    // -----------------------------------------------------------------------------------------
    // Dane do rysowania
    // -----------------------------------------------------------------------------------------

    /// Linia, listy i opisy z bazy (po komendzie, cofnięciu, zmianie playlisty i języka).
    pub(super) fn refresh_detail_data(&mut self) {
        let (entries, start, lists) = match (self.store.as_ref(), self.playlist()) {
            (Some(store), Some(pl)) => (
                store.detail_entries(pl).unwrap_or_default(),
                store.detail_line(pl).ok().and_then(|l| l.start),
                store
                    .detail_lists(pl)
                    .unwrap_or_default()
                    .iter()
                    .map(DetailListRow::of)
                    .collect(),
            ),
            _ => (Vec::new(), None, Vec::new()),
        };
        self.load_recordings(&entries);
        let hashes: Vec<&str> = entries.iter().map(|e| e.item.recording.as_str()).collect();
        let colors = recording_indices(&hashes);
        let rows: Vec<LineRow> = entries
            .iter()
            .zip(colors)
            .map(|(e, color_index)| self.line_row(e, color_index))
            .collect();
        let summary_rows: Vec<(&str, u64, u32)> = entries
            .iter()
            .zip(&rows)
            .map(|(e, r)| (e.item.recording.as_str(), r.len_ms, r.gap_ms))
            .collect();
        let sum = summarize(&summary_rows);
        self.detail.title = if sum.parts == 0 {
            self.i18n.tr("detail-title-empty")
        } else {
            self.i18n.tr_args(
                "detail-title-line",
                &[
                    ("parts", (sum.parts as i64).into()),
                    ("recordings", (sum.recordings as i64).into()),
                    ("length", self.duration_text(sum.total_ms).into()),
                ],
            )
        };
        self.detail.playable = rows.iter().any(|r| !r.missing);
        self.detail.rows = rows;
        self.detail.start = start;
        if self
            .list_selected
            .is_some_and(|id| !lists.iter().any(|l: &DetailListRow| l.id == id))
        {
            self.list_selected = None;
        }
        self.detail.lists = lists;
        self.update_sequence();
    }

    fn duration_text(&self, ms: u64) -> String {
        match format_duration(ms, self.i18n.language().decimal_separator()) {
            DurationText::Seconds(v) => self.i18n.tr_args("wf-seconds", &[("value", v.into())]),
            DurationText::Clock(v) => v,
        }
    }

    fn line_row(&self, e: &DetailEntry, color_index: usize) -> LineRow {
        let data = e
            .media
            .and_then(|m| self.detail.recordings.get(&m))
            .and_then(Option::as_ref);
        let sample_rate = data.map(WaveformData::sample_rate).or_else(|| {
            let store = self.store.as_ref()?;
            store
                .media(e.media?)
                .ok()
                .flatten()
                .and_then(|r| r.info.map(|i| i.sample_rate))
        });
        let len_ms = len_ms(e.item.range, sample_rate.unwrap_or(48_000));
        let missing = e.state != RecordingState::Ready;
        let name = e.name.as_str();
        let caption = if missing {
            self.i18n
                .tr_args("detail-part-missing", &[("name", name.into())])
        } else {
            match data.and_then(|d| part_number(d.segments(), e.item.range)) {
                Some(n) => self.i18n.tr_args(
                    "detail-part-caption",
                    &[
                        ("name", name.into()),
                        ("number", (n as i64).into()),
                        ("length", self.duration_text(len_ms).into()),
                    ],
                ),
                None => self.i18n.tr_args(
                    "detail-part-caption-short",
                    &[
                        ("name", name.into()),
                        ("length", self.duration_text(len_ms).into()),
                    ],
                ),
            }
        };
        LineRow {
            id: e.item.id,
            media: e.media,
            caption,
            range: e.item.range,
            len_ms,
            gap_ms: e.item.gap_after_ms,
            color_index,
            missing,
        }
    }

    /// Widma nagrań linii z cache na dysku (bez dekodowania; brak cache = bez przebiegu).
    fn load_recordings(&mut self, entries: &[DetailEntry]) {
        let params = self.silence_params();
        for e in entries {
            let Some(media) = e.media.filter(|_| e.state == RecordingState::Ready) else {
                continue;
            };
            if self.detail.recordings.contains_key(&media) {
                continue;
            }
            let data = self.store.as_ref().and_then(|store| {
                let rec = store.media(media).ok().flatten()?;
                let peaks = PeakCache::load(&store.peaks_path(&rec)).ok()?;
                let envelope = LevelEnvelope::new(
                    peaks.rms_db(),
                    peaks.window_frames(),
                    peaks.sample_rate(),
                    peaks.total_frames(),
                );
                let schedule = Schedule::build(&envelope.detect(&params), &[]);
                Some(WaveformData::new(Arc::new(peaks), &schedule))
            });
            self.detail.recordings.insert(media, data);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Odtwarzanie
    // -----------------------------------------------------------------------------------------

    /// PLAY / pauza według fokusu i zaznaczenia ([`play_target`]).
    pub(super) fn play_pause(&mut self, playing: bool) {
        let has_selection = self
            .file
            .as_ref()
            .is_some_and(|f| !f.view.selection.is_empty());
        match play_target(self.focus, playing, self.detail.playable, has_selection) {
            PlayTarget::Pause => self.player.pause(),
            PlayTarget::Line => self.play_line(),
            PlayTarget::Selection => self.play_selection(false),
            PlayTarget::File => {
                self.ensure_file_loaded();
                self.player.play();
            }
        }
    }

    /// Części linii po kolei od znacznika Start (bez znacznika – od początku); wstrzymana
    /// sekwencja gra dalej od miejsca pauzy.
    pub(super) fn play_line(&mut self) {
        if self.seq.is_some()
            && self.player.mode() == PlaybackMode::Sequence
            && self.player.state() == PlaybackState::Paused
        {
            self.player.play();
            return;
        }
        let Some(pl) = self.playlist() else {
            return;
        };
        let plan = match self
            .store
            .as_ref()
            .map(|s| s.detail_sequence(pl, PlayFrom::StartMarker))
        {
            Some(Ok(p)) => p,
            Some(Err(e)) => return self.error("err-edit", None, e),
            None => return,
        };
        if plan.is_empty() {
            self.info(self.i18n.tr("detail-nothing-to-play"));
            return;
        }
        let resume = match &self.seq {
            Some(s) => s.resume,
            None => self.player.source_position(),
        };
        let segs = play::seq_segments(&plan);
        if let Err(e) = self.player.load_sequence(&segs, SeqPos::Time(0)) {
            let name = plan
                .segments
                .get(e.segment)
                .and_then(|s| s.path.file_name())
                .map(|n| n.to_string_lossy().into_owned());
            self.error("err-open-file", name.as_deref(), format!("{e:?}"));
            self.seq = None;
            self.reload_file_at(resume);
            return;
        }
        self.seq = Some(SeqInfo {
            items: plan.segments.iter().map(|s| s.item).collect(),
            paths: plan.segments.iter().map(|s| s.path.clone()).collect(),
            resume,
        });
        self.player.play();
        if plan.skipped.is_empty() {
            self.message = None;
            self.notice = None;
        } else {
            self.info(self.i18n.tr_args(
                "detail-skipped",
                &[("count", (plan.skipped.len() as i64).into())],
            ));
        }
    }

    /// Linia zmieniła się w trakcie sekwencji: nowa lista odcinków bez przerywania dźwięku.
    fn update_sequence(&mut self) {
        if self.seq.is_none() {
            return;
        }
        let plan = match (self.store.as_ref(), self.playlist()) {
            (Some(s), Some(pl)) => s.detail_sequence(pl, PlayFrom::Beginning).ok(),
            _ => None,
        };
        let Some(plan) = plan.filter(|p| !p.is_empty()) else {
            self.ensure_file_loaded();
            return;
        };
        match self.player.set_sequence(&play::seq_segments(&plan)) {
            Ok(_) => {
                if let Some(seq) = self.seq.as_mut() {
                    seq.items = plan.segments.iter().map(|s| s.item).collect();
                    seq.paths = plan.segments.iter().map(|s| s.path.clone()).collect();
                }
            }
            Err(_) => self.ensure_file_loaded(),
        }
    }

    /// Tylko zaznaczone części i pauzy (`Player::play_ranges_from`). `from_start` – od
    /// pierwszego zaznaczonego miejsca (menu „Odtwórz zaznaczenie”).
    pub(super) fn play_selection(&mut self, from_start: bool) {
        self.ensure_file_loaded();
        if !from_start && self.player.mode() == PlaybackMode::Ranges {
            self.player.play();
            return;
        }
        let ranges = self.selection_ranges();
        if ranges.is_empty() {
            self.player.play();
            return;
        }
        let from = if from_start {
            0
        } else {
            play::ranges_start(&ranges, self.player.position())
        };
        if !self.player.play_ranges_from(&ranges, from) {
            self.player.play();
        }
    }

    fn selection_ranges(&self) -> Vec<(u64, u64)> {
        match (&self.file, self.player.schedule()) {
            (Some(f), Some(schedule)) if self.seq.is_none() => {
                f.view.selection.engine_ranges(f.data.segments(), schedule)
            }
            _ => Vec::new(),
        }
    }

    /// Zaznaczenie się zmieniło: w trybie zakresów gra dalej nowe zaznaczenie (albo całe
    /// nagranie, gdy zaznaczenie znikło).
    pub(super) fn selection_changed(&mut self) {
        self.focus = Focus::Waveform;
        if self.seq.is_some() || self.player.mode() != PlaybackMode::Ranges {
            return;
        }
        let ranges = self.selection_ranges();
        let playing = self.player.state() == PlaybackState::Playing;
        if playing && !ranges.is_empty() {
            let pos = self.player.position();
            self.player.play_ranges_from(&ranges, pos);
        } else {
            self.player.clear_ranges();
        }
    }

    /// Esc: koniec zaznaczenia (PLAY znów gra całe nagranie).
    pub(super) fn clear_selection(&mut self) {
        self.line.selected = None;
        let cleared = self.file.as_mut().is_some_and(|f| f.view.clear_selection());
        if cleared || self.player.mode() == PlaybackMode::Ranges {
            self.selection_changed();
            if self.seq.is_none() {
                self.player.clear_ranges();
            }
        }
    }

    /// Dwuklik na części: tylko ona, zatrzymanie dokładnie na jej końcu.
    pub(super) fn play_part(&mut self, start: u64, end: u64) {
        self.focus = Focus::Waveform;
        self.ensure_file_loaded();
        self.player.play_range_source(start, end);
    }

    /// Wraca z sekwencji linii do otwartego nagrania (w zapamiętanym miejscu).
    pub(super) fn ensure_file_loaded(&mut self) {
        if let Some(seq) = self.seq.take() {
            self.reload_file_at(seq.resume);
        }
    }

    fn reload_file_at(&mut self, frame: u64) {
        let Some(file) = &self.file else {
            self.player.unload();
            return;
        };
        let schedule = Schedule::build(&file.segmentation, &file.overrides);
        let t = schedule.to_schedule(frame);
        let path = file.path.clone();
        if let Err(e) = self.player.load(&path, schedule, t) {
            let name = self.current_name();
            self.error("err-open-file", name.as_deref(), e);
        }
    }

    /// Kursor na widmie: w sekwencji tylko wtedy, gdy gra część z otwartego nagrania.
    pub(super) fn wave_cursor(&self, status: &tp_audio::PlayerStatus) -> Option<u64> {
        let Some(seq) = &self.seq else {
            return Some(status.source_position);
        };
        let file = self.file.as_ref()?;
        let s = status.sequence?;
        (seq.paths.get(s.segment) == Some(&file.path)).then_some(s.source_frame)
    }

    /// Kursor na linii: grająca część i miejsce w niej.
    pub(super) fn line_cursor(
        &self,
        status: &tp_audio::PlayerStatus,
    ) -> Option<(DetailItemId, u64)> {
        let seq = self.seq.as_ref()?;
        let s = status.sequence?;
        seq.items.get(s.segment).map(|&id| (id, s.source_frame))
    }

    // -----------------------------------------------------------------------------------------
    // Komendy linii szczegółowej
    // -----------------------------------------------------------------------------------------

    /// Zaznaczone części widma na linię (na koniec albo w miejscu `index`) – jeden krok.
    pub(super) fn add_selection_to_line(&mut self, index: Option<usize>) {
        let parts = match &self.file {
            Some(f) => {
                let media = f.media.id;
                f.view
                    .selection
                    .detail_parts(f.data.segments())
                    .into_iter()
                    .map(|(range, gap)| NewDetailPart::new(media, range).with_gap(gap))
                    .collect::<Vec<_>>()
            }
            None => return,
        };
        if parts.is_empty() {
            self.info(self.i18n.tr("detail-no-parts-selected"));
            return;
        }
        let Some((pl, _)) = self.ensure_item() else {
            return;
        };
        self.detail_closed = false;
        self.run_command(pl, Command::detail_add_parts(parts, index));
    }

    fn line_command(&mut self, cmd: Command) {
        if let Some(pl) = self.playlist() {
            self.run_command(pl, cmd);
        }
    }

    pub(super) fn apply_line_event(&mut self, ev: LineEvent) {
        match ev {
            LineEvent::Focus => self.focus = Focus::Detail,
            LineEvent::SetStart { item, at } => {
                if self.detail.start != Some(StartMarker { item, at }) {
                    self.line_command(Command::detail_set_start(Some(StartMarker { item, at })));
                }
                // Nowy znacznik – następne PLAY zaczyna od niego.
                if self.seq.is_some() && self.player.state() != PlaybackState::Playing {
                    self.ensure_file_loaded();
                }
            }
            LineEvent::ClearStart => self.line_command(Command::detail_set_start(None)),
            LineEvent::Move { id, index } => self.line_command(Command::detail_move([id], index)),
            LineEvent::Remove(id) => self.line_command(Command::detail_remove([id])),
            LineEvent::SetGap { id, ms } => {
                self.line_command(Command::detail_set_gap([id], ms.min(MAX_GAP_MS)));
            }
            LineEvent::Clear => self.line_command(Command::detail_clear()),
            LineEvent::Close => self.detail_closed = true,
            LineEvent::DropSelection { index } => self.add_selection_to_line(Some(index)),
        }
    }

    /// Delete: zaznaczona część linii albo zaznaczona zapisana lista (według fokusu).
    pub(super) fn delete_selected(&mut self) {
        match self.focus {
            Focus::Detail => {
                if let Some(id) = self.line.selected {
                    self.line_command(Command::detail_remove([id]));
                }
            }
            Focus::Lists => {
                if let Some(id) = self.list_selected {
                    self.line_command(Command::detail_list_remove(id));
                }
            }
            Focus::Waveform => {}
        }
    }

    /// F2: zmiana nazwy zaznaczonej listy.
    pub(super) fn rename_selected(&mut self) {
        if self.focus == Focus::Lists {
            if let Some(id) = self.list_selected {
                self.ask_rename_list(id);
            }
        }
    }

    fn ask_rename_list(&mut self, id: DetailListId) {
        let name = self
            .detail
            .lists
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        self.dialog = Some(Dialog::prompt(PromptKind::RenameDetailList(id), name));
    }

    pub(super) fn rename_list(&mut self, id: DetailListId, name: &str) {
        self.line_command(Command::detail_list_rename(id, name.trim()));
    }

    // -----------------------------------------------------------------------------------------
    // Zapisane fragmenty
    // -----------------------------------------------------------------------------------------

    pub(super) fn apply_lists_event(&mut self, ev: DetailListsEvent) {
        let editable = self.layout.editing_tools();
        match ev {
            DetailListsEvent::Save if editable => {
                let prefix = self.i18n.tr("dl-default-name");
                let name =
                    default_list_name(&prefix, self.detail.lists.iter().map(|l| l.name.as_str()));
                if let Some(pl) = self.playlist() {
                    if let Some(o) = self.run_command(pl, Command::detail_list_save(name)) {
                        self.list_selected = o.created_detail_lists.first().copied();
                        self.focus = Focus::Lists;
                    }
                }
            }
            DetailListsEvent::Select(id) => {
                self.list_selected = Some(id);
                self.focus = Focus::Lists;
            }
            // W „Lekcji” nie ma linii na ekranie – wczytanie od razu gra listę.
            DetailListsEvent::Load(id) if !editable => self.load_list(id, true),
            DetailListsEvent::Load(id) => self.load_list(id, false),
            DetailListsEvent::Play(id) => self.load_list(id, true),
            DetailListsEvent::Rename(id) if editable => self.ask_rename_list(id),
            DetailListsEvent::Replace(id) if editable => {
                self.line_command(Command::detail_list_replace(id));
            }
            DetailListsEvent::Remove(id) if editable => {
                self.line_command(Command::detail_list_remove(id));
            }
            DetailListsEvent::Move { id, index } if editable => {
                self.line_command(Command::detail_list_move(id, index));
            }
            _ => {}
        }
    }

    /// Lista zastępuje linię (jeden krok Ctrl+Z); `play` – od razu gra od początku.
    fn load_list(&mut self, id: DetailListId, play: bool) {
        self.list_selected = Some(id);
        let Some(pl) = self.playlist() else {
            return;
        };
        // Sekwencja starej linii się kończy – nowa gra od swojego początku.
        self.ensure_file_loaded();
        if self
            .run_command(pl, Command::detail_list_load(id))
            .is_none()
        {
            return;
        }
        self.focus = Focus::Detail;
        self.detail_closed = false;
        if play {
            self.play_line();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Przejęcie fragmentu z 1.0
    // -----------------------------------------------------------------------------------------

    /// Po wczytaniu nagrania: fragment linii szczegółowej z 1.0 (jeśli dotyczy tego nagrania)
    /// staje się pierwszą częścią linii jego playlisty (bez kroku historii).
    pub(super) fn adopt_legacy_detail(&mut self) {
        let legacy = match self.store.as_ref().map(|s| s.legacy_detail()) {
            Some(Ok(Some(l))) => l,
            _ => return,
        };
        let Some(file) = &self.file else {
            return;
        };
        if legacy.media != file.media.id {
            return;
        }
        let sr = u64::from(file.data.sample_rate().max(1));
        let frame = legacy.at_ms.saturating_mul(sr) / 1000;
        let range = file
            .data
            .segment_index_at(frame.min(file.data.total_frames().saturating_sub(1)))
            .map(|i| file.data.segments()[i].source)
            .and_then(|s| FrameRange::new(s.start, s.end));
        let (media, item) = (file.media.id, file.item);
        let pl: Option<PlaylistId> = match legacy.playlist {
            Some(pl) => Some(pl),
            None => self.ensure_item_for(media, item).map(|(pl, _)| pl),
        };
        let Some(pl) = pl else {
            return;
        };
        let result = self
            .store
            .as_mut()
            .map(|s| s.adopt_legacy_detail(&legacy, pl, range));
        match result {
            Some(Ok(_)) => self.refresh_detail_data(),
            Some(Err(e)) => self.log(&format!("adopt_legacy_detail: {e}")),
            None => {}
        }
    }
}
