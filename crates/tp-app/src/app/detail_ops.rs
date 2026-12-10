//! Zaznaczenie na widmie, linia szczegółowa z wieloma częściami i „Zapisane fragmenty”
//! w oknie głównym (PLAN.md §13): odtwarzanie (zaznaczenie, dwuklik, sekwencja linii),
//! komendy `detail_*` (każda = jeden krok Ctrl+Z), dane do rysowania i przejęcie
//! fragmentu z 1.0.
//!
//! Odtwarzacz ma jedno źródło naraz: nagranie (z zakresami zaznaczenia albo bez) albo
//! sekwencję linii szczegółowej. Gdy gra linia, [`SeqInfo::resume`] pamięta miejsce w
//! otwartym nagraniu; pierwsza czynność na widmie wczytuje nagranie z powrotem w tym
//! miejscu ([`TeacherPlayApp::ensure_file_loaded`]).

use std::collections::HashSet;
use std::path::PathBuf;

use tp_audio::{PlaybackMode, PlaybackState, SeqPos};
use tp_core::{DetailItemId, FrameRange, PlayFrom, Schedule, StartMarker, MAX_GAP_MS};
use tp_store::{
    Command, DetailEntry, DetailListId, MediaId, NewDetailPart, PlaylistId, RecordingState,
};

use super::TeacherPlayApp;
use crate::detail::play::{
    self, default_list_name, len_ms, load_skipping_unreadable, part_number, play_target,
    recording_indices, summarize, Focus, PlayTarget,
};
use crate::detail::recordings::LineRecordings;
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
    /// Bez nagrania albo nagrania nie dało się otworzyć – pomijana przy odtwarzaniu.
    pub missing: bool,
    /// Opis części nagrania (`tp_core::note_for_range`) pokazywany na bloku.
    pub note: Option<String>,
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
    /// Części linii z bazy (podpisy liczone od nowa po zmianie progu ciszy bez zapytań).
    pub entries: Vec<DetailEntry>,
    /// Widma nagrań z linii (z cache widma na dysku, odświeżane – D4).
    pub recordings: LineRecordings,
    /// Nagrania, których ostatnie PLAY linii nie mogło otworzyć (D3) – ich części są
    /// oznaczone i pomijane do następnej próby.
    pub unreadable: HashSet<MediaId>,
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
        self.detail.entries = entries;
        self.rebuild_line_rows();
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

    /// Wiersze linii (podpisy, długości, oznaczenia) z zapamiętanych części – po odświeżeniu
    /// z bazy, po zmianie progu ciszy (numery części) i po próbie odtworzenia.
    pub(super) fn rebuild_line_rows(&mut self) {
        let params = self.silence_params();
        if let Some(store) = self.store.as_ref() {
            self.detail
                .recordings
                .refresh(store, &self.detail.entries, &params);
        }
        let entries = std::mem::take(&mut self.detail.entries);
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
        // Części nagrań, których nie dało się otworzyć, też liczą się jako „do zagrania” –
        // PLAY linii próbuje je otworzyć ponownie (np. po doinstalowaniu kodeka).
        self.detail.playable = entries.iter().any(|e| e.state == RecordingState::Ready);
        self.detail.rows = rows;
        self.detail.entries = entries;
    }

    fn duration_text(&self, ms: u64) -> String {
        match format_duration(ms, self.i18n.language().decimal_separator()) {
            DurationText::Seconds(v) => self.i18n.tr_args("wf-seconds", &[("value", v.into())]),
            DurationText::Clock(v) => v,
        }
    }

    fn line_row(&self, e: &DetailEntry, color_index: usize) -> LineRow {
        let data = e.media.and_then(|m| self.detail.recordings.get(m));
        let sample_rate = data.map(WaveformData::sample_rate).or_else(|| {
            let store = self.store.as_ref()?;
            store
                .media(e.media?)
                .ok()
                .flatten()
                .and_then(|r| r.info.map(|i| i.sample_rate))
        });
        let len_ms = len_ms(e.item.range, sample_rate.unwrap_or(48_000));
        let unreadable = e.media.is_some_and(|m| self.detail.unreadable.contains(&m));
        let missing = e.state != RecordingState::Ready || unreadable;
        let name = e.name.as_str();
        let caption = if e.state != RecordingState::Ready {
            self.i18n
                .tr_args("detail-part-missing", &[("name", name.into())])
        } else if unreadable {
            self.i18n
                .tr_args("detail-part-unreadable", &[("name", name.into())])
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
        let note = data.and_then(|d| self.block_note(d, e));
        LineRow {
            id: e.item.id,
            media: e.media,
            caption,
            range: e.item.range,
            len_ms,
            gap_ms: e.item.gap_after_ms,
            color_index,
            missing,
            note,
        }
    }

    /// Opis części, w której zaczyna się blok (albo pierwszy opis dalej w bloku) – z opisów
    /// pozycji tego nagrania w otwartej playliście i bieżących części widma.
    fn block_note(&self, data: &WaveformData, e: &DetailEntry) -> Option<String> {
        let store = self.store.as_ref()?;
        let notes = store
            .part_notes_for_recording(self.playlist()?, &e.item.recording)
            .ok()?;
        if notes.is_empty() {
            return None;
        }
        let segs: Vec<tp_core::Segment> = data.segments().iter().map(|s| s.source).collect();
        let parts = tp_core::sound_parts(&segs);
        tp_core::note_for_range(&parts, &notes, e.item.range).map(|n| n.text.clone())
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
        // Nagranie, którego nie da się otworzyć, nie blokuje linii (D3): jego części są
        // pomijane jak brakujące i oznaczone; jeden komunikat na całe PLAY.
        let player = &mut self.player;
        let load = load_skipping_unreadable(&plan.segments, |segs| {
            player.load_sequence(segs, SeqPos::Time(0))
        });
        for (i, e) in load.errors.iter().enumerate() {
            let path = load.unreadable.get(i).map(|p| p.display().to_string());
            self.log(&format!(
                "err-open-file: {}: {e}",
                path.as_deref().unwrap_or("-")
            ));
        }
        self.mark_unreadable(&plan.segments, &load.unreadable);
        let unreadable_parts = load.skipped(&plan.segments);
        let names = self.recording_names(&plan.segments, &load.unreadable);
        if load.loaded.is_none() {
            self.seq = None;
            self.reload_file_at(resume);
            self.notice = None;
            self.message = Some(crate::app::user_error(
                &self.i18n,
                "err-open-file",
                Some(&names),
            ));
            return;
        }
        self.seq = Some(SeqInfo {
            items: load.segments.iter().map(|s| s.item).collect(),
            paths: load.segments.iter().map(|s| s.path.clone()).collect(),
            resume,
        });
        self.player.play();
        let skipped = (plan.skipped.len() + unreadable_parts) as i64;
        if unreadable_parts > 0 {
            self.info(self.i18n.tr_args(
                "detail-skipped-unreadable",
                &[("count", skipped.into()), ("names", names.into())],
            ));
        } else if skipped > 0 {
            self.info(
                self.i18n
                    .tr_args("detail-skipped", &[("count", skipped.into())]),
            );
        } else {
            self.message = None;
            self.notice = None;
        }
    }

    /// Zapamiętuje nagrania, których nie dało się otworzyć (oznaczenie części na linii);
    /// każda próba PLAY linii zaczyna od czystej listy.
    fn mark_unreadable(&mut self, plan: &[tp_core::SequenceSegment], paths: &[PathBuf]) {
        let bad_items: HashSet<DetailItemId> = plan
            .iter()
            .filter(|s| paths.contains(&s.path))
            .map(|s| s.item)
            .collect();
        let unreadable: HashSet<MediaId> = self
            .detail
            .entries
            .iter()
            .filter(|e| bad_items.contains(&e.item.id))
            .filter_map(|e| e.media)
            .collect();
        if unreadable != self.detail.unreadable {
            self.detail.unreadable = unreadable;
            self.rebuild_line_rows();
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
        // Nagrania, których nie dało się otworzyć, zostają pominięte (D3); nowe złe
        // nagranie dopisane w trakcie też – bez komunikatu przy każdej zmianie linii.
        let bad = self.unreadable_paths(&plan.segments);
        let segments: Vec<tp_core::SequenceSegment> = plan
            .segments
            .iter()
            .filter(|s| !bad.contains(&s.path))
            .cloned()
            .collect();
        let player = &mut self.player;
        let load = load_skipping_unreadable(&segments, |segs| player.set_sequence(segs));
        if load.loaded.is_none() {
            self.ensure_file_loaded();
            return;
        }
        if !load.unreadable.is_empty() {
            let mut all: Vec<PathBuf> = bad.into_iter().collect();
            all.extend(load.unreadable.iter().cloned());
            self.mark_unreadable(&plan.segments, &all);
        }
        if let Some(seq) = self.seq.as_mut() {
            seq.items = load.segments.iter().map(|s| s.item).collect();
            seq.paths = load.segments.iter().map(|s| s.path.clone()).collect();
        }
    }

    /// Nazwy nagrań (zapamiętane przy dodaniu części) dla plików z biblioteki – do
    /// komunikatu; plik w bibliotece ma nazwę z hasha treści.
    fn recording_names(&self, plan: &[tp_core::SequenceSegment], paths: &[PathBuf]) -> String {
        paths
            .iter()
            .map(|p| {
                plan.iter()
                    .filter(|s| &s.path == p)
                    .find_map(|s| self.detail.entries.iter().find(|e| e.item.id == s.item))
                    .map_or_else(
                        || {
                            p.file_name().map_or_else(
                                || p.display().to_string(),
                                |n| n.to_string_lossy().into_owned(),
                            )
                        },
                        |e| e.name.clone(),
                    )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Pliki nagrań oznaczonych jako nieotwieralne (wśród odcinków planu).
    fn unreadable_paths(&self, plan: &[tp_core::SequenceSegment]) -> HashSet<PathBuf> {
        let bad_items: HashSet<DetailItemId> = self
            .detail
            .entries
            .iter()
            .filter(|e| e.media.is_some_and(|m| self.detail.unreadable.contains(&m)))
            .map(|e| e.item.id)
            .collect();
        plan.iter()
            .filter(|s| bad_items.contains(&s.item))
            .map(|s| s.path.clone())
            .collect()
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
    /// `group`: tylko ta wykryta część (przeciągnięcie jednej grupy po „Wykryj części”).
    pub(super) fn add_selection_to_line(&mut self, index: Option<usize>, group: Option<usize>) {
        let parts = match &self.file {
            Some(f) => {
                let media = f.media.id;
                f.view
                    .selection
                    .detail_parts_of(f.data.segments(), group)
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
            LineEvent::SaveList => self.apply_lists_event(DetailListsEvent::Save),
            LineEvent::Clear => self.line_command(Command::detail_clear()),
            LineEvent::Close => self.detail_closed = true,
            LineEvent::DropSelection { index, group } => {
                self.add_selection_to_line(Some(index), group)
            }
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

    /// F2 według fokusu: na widmie opis jedynej zaznaczonej części (pole nad częścią),
    /// w panelu „Zapisane fragmenty” zmiana nazwy zaznaczonej listy.
    pub(super) fn rename_selected(&mut self) {
        let part = self.file.as_ref().and_then(|f| {
            crate::waveform::notes::single_selected_part(&f.view.selection, f.data.segments())
        });
        match play::f2_target(
            self.focus,
            part.is_some(),
            self.list_selected.is_some(),
            self.layout.editing_tools(),
        ) {
            play::F2Target::DescribePart => {
                if let Some(p) = part {
                    self.open_note_editor(p.start);
                }
            }
            play::F2Target::RenameList => {
                if let Some(id) = self.list_selected {
                    self.ask_rename_list(id);
                }
            }
            play::F2Target::Nothing => {}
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
