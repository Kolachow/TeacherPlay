//! Widget widma (PLAN.md §5, §13): linijka czasu u góry (klik/przeciąganie = przewinięcie
//! i koniec zaznaczenia), przebieg na całą szerokość, pauzy w drugim kolorze, zoom
//! i przewijanie, kursor odtwarzania, znaczniki, a pod spodem długości odcinków z edycją
//! długości pauzy (klik w liczbę) i przyciskiem „×” (pominięcie).
//!
//! Mysz na przebiegu (od 1.1): klik zaznacza część albo pauzę, Ctrl+klik dodaje/usuwa,
//! Shift+klik zaznacza zakres, dwuklik na części odtwarza tylko ją, przeciągnięcie
//! zaznaczonego elementu niesie zaznaczenie do linii szczegółowej ([`SelectionDrag`]),
//! przeciągnięcie w innym miejscu przewija widok.
//!
//! Podział:
//! - [`view`]: mapowanie czas ↔ piksel, zoom, przewijanie (bez egui, testowane),
//! - [`segments`]: [`WaveformData`] – cache widma + odcinki z harmonogramu,
//! - [`labels`]: format/odczyt długości, rozmieszczenie etykiet, trafianie kliknięciem,
//! - [`selection`]: zaznaczenie (klik, Ctrl, Shift), zakresy dla silnika, części do linii,
//! - [`ruler`]: kreski i opisy linijki czasu,
//! - [`edit`]: zdarzenie „zmień pauzę” → `tp_store::Command` (kotwice ramką źródła),
//! - ten moduł: rysowanie i obsługa myszy w egui.
//!
//! Widget niczego nie zapisuje: zwraca [`WaveformEvent`]y, a wywołujący wykonuje je
//! (`Player::seek_source`, `store.execute(..)` przez [`edit::pause_edit_command`]).

pub mod edit;
pub mod labels;
pub mod notes;
pub mod ruler;
pub mod segments;
pub mod selection;
pub mod view;

use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Color32, CursorIcon, Galley, Key, PointerButton, Rect, Response, Sense,
    Shape, Stroke, TextStyle, Ui, UiBuilder,
};
use tp_audio::Bucket;
use tp_core::{PauseAction, Segment};
use tp_i18n::I18n;

use crate::theme::{Metrics, WaveformColors};
use labels::{
    format_duration, format_edit_value, hit_test_labels, layout_labels, parse_duration_input,
    pill_rect, DurationText, LabelHit, LabelMetrics, LabelPart, LabelRequest, LabelSlot,
};
pub use notes::NoteLabel;
pub use segments::{DisplaySegment, SegmentState, WaveformData};
pub use selection::{ClickKind, Selection};
pub use view::TimeView;

/// Ładunek przeciągania (egui `DragAndDrop`): zaznaczenie z widma niesione do linii
/// szczegółowej. Same dane bierze wywołujący z [`WaveformState::selection`]
/// ([`Selection::detail_parts_of`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectionDrag {
    /// Grupa po „Wykryj części”, z której zaczęło się przeciąganie – na linię trafia tylko
    /// ona. `None`: całe zaznaczenie (zwykłe zaznaczenie albo Ctrl+przeciągnięcie).
    pub group: Option<usize>,
}

/// Najmniejszy odstęp opisanych kresek linijki (px).
const RULER_MIN_STEP_PX: f32 = 64.0;

/// Wysokość wiersza etykiet długości pod widmem.
pub const LABEL_ROW_HEIGHT: f32 = 22.0;
/// Pasek poziomego suwaka przewijania pod etykietami (miejsce zarezerwowane zawsze, żeby
/// widmo nie zmieniało wysokości przy przybliżaniu; suwak widać tylko po przybliżeniu).
pub const SCROLL_ROW_HEIGHT: f32 = 12.0;
/// Grubość toru suwaka i najwęższy uchwyt.
const SCROLL_TRACK: f32 = 6.0;
const SCROLL_MIN_THUMB: f32 = 24.0;
/// Bok przycisku „×”.
const SKIP_SIZE: f32 = 13.0;
const LABEL_GAP: f32 = 3.0;
const LABEL_PADDING: f32 = 3.0;
/// Odcinek węższy niż tyle pikseli nie ma etykiety (oszczędza formatowanie tekstu).
const MIN_LABEL_SPACE: f32 = 20.0;
/// Pauza ma etykietę także wtedy, gdy jest węższa od niej (etykieta wychodzi poza pauzę,
/// makieta A); poniżej tej szerokości – w dużym oddaleniu – bez etykiety.
const MIN_PAUSE_LABEL_SPACE: f32 = 4.0;
/// Powiększenie pola trafienia „×”.
const SKIP_SLOP: f32 = 3.0;
/// Szerokość pola edycji długości pauzy.
const EDIT_WIDTH: f32 = 64.0;
/// Szerokość pola opisu części (szerokość części, ale nie mniej i nie więcej niż tyle).
const NOTE_EDIT_MIN: f32 = 200.0;
const NOTE_EDIT_MAX: f32 = 360.0;
/// Po przybliżeniu (Ctrl+kółko) widok nie goni kursora przez tyle sekund; ręczne
/// przewinięcie wyłącza podążanie do PLAY albo przewinięcia ([`WaveformState::resume_follow`]).
const FOLLOW_PAUSE_SECS: f64 = 3.0;
/// Przy przeskoku za kursorem kursor ląduje tyle szerokości od lewej krawędzi.
const FOLLOW_LEAD: f64 = 0.1;
/// Krok zoomu dla [`WaveformState::zoom_in`] / [`WaveformState::zoom_out`] (Ctrl+= / Ctrl+−).
pub const ZOOM_STEP: f64 = 1.5;
/// Odstęp słupków przebiegu (pt) i część odstępu zajęta przez słupek (makieta A).
const BAR_PITCH: f32 = 4.0;
const BAR_FILL: f32 = 0.55;

/// Znacznik pokazywany na widmie jako cienka kreska.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkerTick {
    /// Ramka źródła.
    pub frame: u64,
    /// Własny kolor znacznika (`None` = kolor z motywu).
    pub color: Option<Color32>,
}

/// Proponowany znacznik części w podglądzie auto-podziału (jeszcze niezapisany).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartPreviewTick {
    /// Ramka źródła.
    pub frame: u64,
    /// Opis, np. „Część 2”.
    pub label: String,
}

/// Co zrobił użytkownik. Wywołujący wykonuje zdarzenia; widget nie zmienia danych.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveformEvent {
    /// Klik/przeciąganie na linijce czasu: przejdź do ramki źródła (`Player::seek_source`).
    /// Zaznaczenie jest już usunięte (osobne [`WaveformEvent::SelectionChanged`]).
    Seek { frame: u64 },
    /// Zmiana pauzy: `Some(Skip)` („×”), `Some(Length)` (wpisana długość), `None`
    /// (przywróć oryginał). Zamiana na komendę: [`edit::pause_edit_command`].
    SetPause {
        segment: Segment,
        action: Option<PauseAction>,
    },
    /// Zmieniło się [`WaveformState::selection`] (klik, Ctrl/Shift+klik, linijka, menu).
    SelectionChanged,
    /// Dwuklik na części: odtwórz tylko ją (`Player::play_range_source`).
    PlayPart { segment: Segment },
    /// Menu: odtwórz zaznaczenie (jak PLAY przy zaznaczeniu).
    PlaySelection,
    /// Menu: dodaj zaznaczone części na koniec linii szczegółowej.
    AddToDetail,
    /// Zmienił się zoom lub przewinięcie (do zapisu w `session_state`: [`TimeView::to_ms`]).
    ViewChanged,
    /// Menu „Opisz część…” na części zaczynającej się w `start` (ramka źródła): wywołujący
    /// otwiera pole opisu ([`WaveformState::open_note_editor`]) z bieżącym tekstem.
    DescribePart { start: u64 },
    /// Enter (albo klik obok) w polu opisu: tekst do zapisu w [`WaveformState::take_note`].
    NoteSubmitted,
}

/// Pole opisu części nad widmem.
struct NoteEditor {
    /// Początek opisywanej części (ramka źródła).
    start: u64,
    text: String,
    just_opened: bool,
}

/// Wynik jednej klatki widgetu.
pub struct WaveformOutput {
    pub response: Response,
    pub events: Vec<WaveformEvent>,
}

struct PauseEditor {
    /// Początek edytowanej pauzy (ramka źródła) – stały, dopóki nie zmieni się segmentacja.
    segment_start: u64,
    text: String,
    initial: String,
    invalid: bool,
    just_opened: bool,
}

/// Kolumny przebiegu z `PeakCache::query` zapamiętane do zmiany zakresu/szerokości.
pub(crate) struct ColumnCache {
    peaks_id: u64,
    range: (u64, u64),
    columns: usize,
    buckets: Vec<Bucket>,
}

/// Stan widgetu trzymany przez wywołującego między klatkami (jeden na widok widma).
pub struct WaveformState {
    /// Widoczny zakres. Można zmieniać z zewnątrz (skróty zoomu, przywracanie sesji).
    pub view: TimeView,
    /// Widok przewija się za kursorem podczas odtwarzania. Wyłącza je ręczne przewinięcie
    /// (kółko, przeciąganie widma, suwak); włącza PLAY i przewinięcie odtwarzania.
    pub follow_playback: bool,
    /// Zaznaczone części i pauzy (stan widoku, zapisywany w sesji).
    pub selection: Selection,
    editor: Option<PauseEditor>,
    /// Początek odcinka, na którym otwarto menu kontekstowe.
    context_segment: Option<u64>,
    cache: Option<ColumnCache>,
    last_user_view_change: f64,
    /// Bieżące przeciąganie po przebiegu niesie zaznaczenie (nie przewija widoku).
    carrying: bool,
    /// Ostatnia ramka wysłana z linijki (przeciąganie nie powtarza tego samego przeskoku).
    ruler_frame: Option<u64>,
    /// Przeciąganie uchwytu suwaka: odległość wskaźnika od lewego brzegu uchwytu.
    scroll_grab: Option<f32>,
    note_editor: Option<NoteEditor>,
    /// Zatwierdzony opis: (początek części, tekst) – odbiera wywołujący.
    submitted_note: Option<(u64, String)>,
}

impl WaveformState {
    pub fn new(data: &WaveformData) -> Self {
        Self {
            view: TimeView::new(data.total_frames(), data.sample_rate()),
            follow_playback: true,
            selection: Selection::default(),
            editor: None,
            context_segment: None,
            cache: None,
            last_user_view_change: f64::NEG_INFINITY,
            carrying: false,
            ruler_frame: None,
            scroll_grab: None,
            note_editor: None,
            submitted_note: None,
        }
    }

    /// Otwiera pole opisu nad częścią zaczynającą się w `start` (F2, „Opisz część…”).
    pub fn open_note_editor(&mut self, start: u64, text: String) {
        self.editor = None;
        self.note_editor = Some(NoteEditor {
            start,
            text,
            just_opened: true,
        });
    }

    /// Trwa wpisywanie opisu części.
    pub fn is_editing_note(&self) -> bool {
        self.note_editor.is_some()
    }

    /// Opis zatwierdzony w polu ([`WaveformEvent::NoteSubmitted`]): (początek części, tekst).
    pub fn take_note(&mut self) -> Option<(u64, String)> {
        self.submitted_note.take()
    }

    /// Widok znów podąża za kursorem (PLAY, przewinięcie odtwarzania, klik na linijce).
    pub fn resume_follow(&mut self) {
        self.follow_playback = true;
        self.last_user_view_change = f64::NEG_INFINITY;
    }

    /// Usuwa zaznaczenie (Esc). `true`, gdy coś było zaznaczone.
    pub fn clear_selection(&mut self) -> bool {
        self.selection.clear()
    }

    /// Trwa wpisywanie długości pauzy (skróty klawiszowe nie powinny działać).
    pub fn is_editing(&self) -> bool {
        self.editor.is_some() || self.note_editor.is_some()
    }

    /// Zamyka pola edycji (długość pauzy, opis części) bez zapisu (np. po zmianie pliku
    /// albo progu ciszy).
    pub fn cancel_edit(&mut self) {
        self.editor = None;
        self.note_editor = None;
    }

    /// Przybliża względem środka widoku (Ctrl+=).
    pub fn zoom_in(&mut self) -> bool {
        self.view.zoom(ZOOM_STEP, 0.5)
    }

    /// Oddala względem środka widoku (Ctrl+−).
    pub fn zoom_out(&mut self) -> bool {
        self.view.zoom(1.0 / ZOOM_STEP, 0.5)
    }
}

/// Widget widma. Tworzony co klatkę: `Waveform::new(..).cursor(..).show(ui, &mut state)`.
pub struct Waveform<'a> {
    data: &'a WaveformData,
    colors: &'a WaveformColors,
    i18n: &'a I18n,
    cursor: Option<u64>,
    playing: bool,
    markers: &'a [MarkerTick],
    notes: &'a [NoteLabel],
    part_preview: &'a [PartPreviewTick],
    highlight: Option<(u64, u64)>,
    height: Option<f32>,
    editable: bool,
    label_scale: f32,
    metrics: Metrics,
    drag_out: bool,
}

impl<'a> Waveform<'a> {
    pub fn new(data: &'a WaveformData, colors: &'a WaveformColors, i18n: &'a I18n) -> Self {
        Self {
            data,
            colors,
            i18n,
            cursor: None,
            playing: false,
            markers: &[],
            notes: &[],
            part_preview: &[],
            highlight: None,
            height: None,
            editable: true,
            label_scale: 1.0,
            metrics: Metrics::default(),
            drag_out: false,
        }
    }

    /// Promienie i odstępy z motywu.
    pub fn metrics(mut self, metrics: Metrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Przeciągnięcie zaznaczonego elementu niesie zaznaczenie ([`SelectionDrag`]) – gdy
    /// w układzie jest linia szczegółowa.
    pub fn drag_out(mut self, on: bool) -> Self {
        self.drag_out = on;
        self
    }

    /// Kursor odtwarzania (ramka źródła, `Player::source_position`).
    pub fn cursor(mut self, frame: Option<u64>) -> Self {
        self.cursor = frame;
        self
    }

    /// Trwa odtwarzanie (widok podąża za kursorem).
    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    /// Znaczniki jako cienkie kreski na widmie.
    pub fn markers(mut self, markers: &'a [MarkerTick]) -> Self {
        self.markers = markers;
        self
    }

    /// Opisy części: pigułka nad częścią (u góry przebiegu), tekst skracany „…”, pełny
    /// w podpowiedzi; przewija się i przybliża razem z widmem.
    pub fn notes(mut self, notes: &'a [NoteLabel]) -> Self {
        self.notes = notes;
        self
    }

    /// Podgląd auto-podziału: przerywane kreski z opisem „Część N” (bez zapisu w bazie).
    pub fn part_preview(mut self, ticks: &'a [PartPreviewTick]) -> Self {
        self.part_preview = ticks;
        self
    }

    /// Obramowanie fragmentu pokazanego w linii szczegółowej (`[start, end)` w ramkach źródła).
    pub fn highlight(mut self, range: Option<(u64, u64)>) -> Self {
        self.highlight = range;
        self
    }

    /// Wysokość całości (widmo + wiersz etykiet); domyślnie cała dostępna wysokość.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// Edycja pauz („×”, klik w długość) i menu kontekstowe. Wyłączona w układzie „Lekcja”
    /// (zaznaczanie, dwuklik, linijka, przewijanie i zoom działają).
    pub fn editable(mut self, editable: bool) -> Self {
        self.editable = editable;
        self
    }

    /// Powiększenie etykiet długości pod widmem (duże etykiety w układzie „Lekcja”).
    pub fn label_scale(mut self, scale: f32) -> Self {
        self.label_scale = scale.clamp(0.5, 3.0);
        self
    }

    pub fn show(self, ui: &mut Ui, state: &mut WaveformState) -> WaveformOutput {
        let data = self.data;
        if state.view.total_frames() != data.total_frames()
            || state.view.sample_rate() != data.sample_rate().max(1)
        {
            state.view = TimeView::new(data.total_frames(), data.sample_rate());
            state.editor = None;
        }
        if !self.editable {
            state.editor = None;
            state.note_editor = None;
            state.context_segment = None;
        }
        let label_row_height = LABEL_ROW_HEIGHT * self.label_scale;
        let ruler_height = self.metrics.ruler_height;

        let width = ui.available_width().max(50.0);
        let height = self
            .height
            .unwrap_or_else(|| ui.available_height())
            .max(label_row_height + ruler_height + SCROLL_ROW_HEIGHT + 40.0);
        let (outer, response) =
            ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        // Widmo, linijka i etykiety nad paskiem suwaka (ta sama oś czasu).
        let rect = Rect::from_min_max(
            outer.min,
            pos2(outer.max.x, outer.max.y - SCROLL_ROW_HEIGHT),
        );
        let scroll_row = Rect::from_min_max(pos2(outer.min.x, rect.max.y), outer.max);
        let ruler = Rect::from_min_size(rect.min, vec2(width, ruler_height));
        let wave = Rect::from_min_max(
            pos2(rect.min.x, ruler.max.y),
            pos2(rect.max.x, rect.max.y - label_row_height),
        );
        let label_row = Rect::from_min_max(pos2(rect.min.x, wave.max.y), rect.max);
        // Linijka i suwak zgłoszone po całości – mają pierwszeństwo w swoich paskach.
        let ruler_response = ui.interact(
            ruler,
            ui.scope_id().with("tp-wf-ruler"),
            Sense::click_and_drag(),
        );
        let scroll_response = (!state.view.is_full()).then(|| {
            ui.interact(
                scroll_row,
                ui.scope_id().with("tp-wf-scroll"),
                Sense::click_and_drag(),
            )
        });
        let mut events = Vec::new();
        let now = ui.input(|i| i.time);
        state.selection.normalize(data.segments());

        self.handle_ruler(ui, state, &ruler_response, rect, &mut events);
        if let Some(r) = &scroll_response {
            handle_scrollbar(ui, state, r, scroll_row, &mut events);
        }
        self.handle_view_input(ui, state, &response, wave, rect, now, &mut events);

        // Etykiety (potrzebne do trafiania kliknięciem i do rysowania).
        let mut font = TextStyle::Body.resolve(ui.style());
        font.size *= self.label_scale;
        let sep = self.i18n.language().decimal_separator();
        let vis = data.visible_range(state.view.start(), state.view.end());
        let selected = state.selection.indices(data.segments());
        let mut requests = Vec::new();
        let mut galleys: Vec<Arc<Galley>> = Vec::new();
        for i in vis.clone() {
            let seg = &data.segments()[i];
            let (x0, x1) = self.segment_x(state, seg, rect);
            let min_space = if seg.is_pause() {
                MIN_PAUSE_LABEL_SPACE
            } else {
                MIN_LABEL_SPACE
            };
            if x1 - x0 < min_space {
                continue;
            }
            let color = match seg.state {
                _ if selected.binary_search(&i).is_ok() => self.colors.selection_label_fg,
                SegmentState::PauseModified => self.colors.label_modified,
                SegmentState::PauseSkipped => self.colors.label_weak,
                _ => self.colors.label,
            };
            let text = self.duration_text(seg.label_ms(), sep);
            let galley = ui.painter().layout_no_wrap(text, font.clone(), color);
            requests.push(LabelRequest {
                index: i,
                x0,
                x1,
                text_width: galley.size().x,
                with_skip: seg.is_pause() && self.editable,
                pause: seg.is_pause(),
            });
            galleys.push(galley);
        }
        let metrics = LabelMetrics {
            top: label_row.top(),
            height: label_row.height(),
            skip_size: SKIP_SIZE,
            gap: LABEL_GAP,
            padding: LABEL_PADDING,
            left: rect.left(),
            right: rect.right(),
        };
        let slots = layout_labels(&requests, &metrics);

        let hover_hit = response
            .hover_pos()
            .filter(|p| label_row.contains(*p))
            .and_then(|p| hit_test_labels(&slots, p, SKIP_SLOP))
            .filter(|h| self.editable && data.segments()[h.index].is_pause());

        self.handle_clicks(ui, state, &response, wave, label_row, &slots, &mut events);
        let note_rects = self.note_rects(ui, state, wave);
        let hover_note = response
            .hover_pos()
            .and_then(|p| note_rects.iter().find(|(_, r)| r.contains(p)))
            .map(|(i, _)| self.notes[*i].text.clone());
        let response = match hover_note {
            Some(text) if hover_hit.is_none() && !response.dragged() => {
                response.on_hover_text(text)
            }
            _ => self.hover_feedback(ui, response, hover_hit, wave),
        };

        // Rysowanie.
        if let Some(r) = &scroll_response {
            paint_scrollbar(ui, state, r, scroll_row);
        }
        let painter = ui.painter_at(rect);
        self.paint_ruler(ui, state, &painter, ruler, &ruler_response);
        let selected = state.selection.indices(data.segments());
        self.paint_wave(
            ui,
            state,
            &painter,
            wave,
            vis.clone(),
            &selected,
            &note_rects,
        );
        self.paint_labels(
            &painter, state, label_row, &requests, &slots, &galleys, hover_hit, &selected,
        );
        self.pause_editor(ui, state, rect, label_row, &mut events);
        self.note_editor(ui, state, wave, &mut events);
        self.context_menu(&response, state, &mut events);

        WaveformOutput { response, events }
    }

    /// Linijka: klik albo przeciąganie przewija (przeskok kursora) i usuwa zaznaczenie.
    fn handle_ruler(
        &self,
        ui: &Ui,
        state: &mut WaveformState,
        r: &Response,
        rect: Rect,
        events: &mut Vec<WaveformEvent>,
    ) {
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if r.drag_started() || r.clicked() {
            state.editor = None;
            if state.selection.clear() {
                events.push(WaveformEvent::SelectionChanged);
            }
        }
        if !(r.clicked() || r.dragged()) {
            state.ruler_frame = None;
            return;
        }
        let Some(p) = r.interact_pointer_pos() else {
            return;
        };
        let frame = state.view.x_to_frame(p.x, rect.left(), rect.width());
        if state.ruler_frame != Some(frame) || r.clicked() {
            state.ruler_frame = Some(frame);
            state.resume_follow();
            events.push(WaveformEvent::Seek { frame });
        }
    }

    fn paint_ruler(
        &self,
        ui: &Ui,
        state: &WaveformState,
        painter: &egui::Painter,
        ruler: Rect,
        r: &Response,
    ) {
        if ruler.height() < 1.0 {
            return;
        }
        let c = self.colors;
        let v = &state.view;
        painter.rect_filled(ruler, 0.0, if r.hovered() { c.hover } else { c.ruler_bg });
        let sr = f64::from(v.sample_rate().max(1));
        let (s, e) = (v.start() / sr, v.end() / sr);
        let ticks = ruler::ruler_ticks(s, e, ruler.width(), RULER_MIN_STEP_PX);
        let x_of = |secs: f64| v.frame_to_x(secs * sr, ruler.left(), ruler.width());
        let stroke = Stroke::new(1.0, c.ruler_tick);
        for &m in &ticks.minor {
            let x = x_of(m);
            painter.vline(x, (ruler.bottom() - 4.0)..=ruler.bottom(), stroke);
        }
        let font = TextStyle::Small.resolve(ui.style());
        let sep = self.sep();
        for &m in &ticks.major {
            let x = x_of(m);
            painter.vline(x, (ruler.bottom() - 8.0)..=ruler.bottom(), stroke);
            let g = painter.layout_no_wrap(
                ruler::format_ruler(m, ticks.step, sep),
                font.clone(),
                c.ruler_text,
            );
            let pos = pos2(x + 3.0, ruler.center().y - g.size().y / 2.0);
            if pos.x + g.size().x <= ruler.right() {
                painter.galley(pos, g, c.ruler_text);
            }
        }
        if let Some(cur) = self.cursor {
            let f = cur as f64;
            if f >= v.start() && f <= v.end() {
                let x = v.frame_to_x(f, ruler.left(), ruler.width());
                let b = ruler.bottom();
                painter.add(Shape::convex_polygon(
                    vec![pos2(x - 5.0, b - 7.0), pos2(x + 5.0, b - 7.0), pos2(x, b)],
                    c.cursor,
                    Stroke::NONE,
                ));
            }
        }
    }

    fn duration_text(&self, ms: u64, sep: char) -> String {
        match format_duration(ms, sep) {
            DurationText::Seconds(v) => self.i18n.tr_args("wf-seconds", &[("value", v.into())]),
            DurationText::Clock(v) => v,
        }
    }

    /// Widoczna część odcinka w pikselach (przycięta do obszaru).
    fn segment_x(&self, state: &WaveformState, seg: &DisplaySegment, rect: Rect) -> (f32, f32) {
        let v = &state.view;
        let x0 = v
            .frame_to_x(seg.source.start as f64, rect.left(), rect.width())
            .max(rect.left());
        let x1 = v
            .frame_to_x(seg.source.end as f64, rect.left(), rect.width())
            .min(rect.right());
        (x0, x1)
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_view_input(
        &self,
        ui: &mut Ui,
        state: &mut WaveformState,
        response: &Response,
        wave: Rect,
        rect: Rect,
        now: f64,
        events: &mut Vec<WaveformEvent>,
    ) {
        let mut changed = false;
        let mut scrolled = false;
        // Przeciąganie zaczęte na zaznaczonym elemencie niesie zaznaczenie do linii
        // szczegółowej; każde inne przewija widok.
        if response.drag_started_by(PointerButton::Primary) {
            let (origin, ctrl) = ui.input(|i| {
                (
                    i.pointer.press_origin(),
                    i.modifiers.ctrl || i.modifiers.command,
                )
            });
            let segs = self.data.segments();
            let index = origin
                .filter(|p| wave.contains(*p))
                .and_then(|p| {
                    self.data.segment_index_at(state.view.x_to_frame(
                        p.x,
                        rect.left(),
                        rect.width(),
                    ))
                })
                .filter(|&i| state.selection.contains(segs, i));
            state.carrying = self.drag_out && index.is_some();
            if let Some(i) = index.filter(|_| state.carrying) {
                // Wykryta część: tylko ona (w całości); Ctrl+przeciągnięcie – wszystkie.
                let group = if ctrl {
                    None
                } else {
                    state.selection.group_at(segs, i)
                };
                egui::DragAndDrop::set_payload(ui.ctx(), SelectionDrag { group });
            }
        }
        if !response.dragged() {
            state.carrying = false;
        }
        if response.contains_pointer() {
            let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta()));
            if zoom != 1.0 {
                if let Some(p) = response.hover_pos() {
                    changed |=
                        state
                            .view
                            .zoom_at_x(f64::from(zoom), p.x, rect.left(), rect.width());
                }
            } else if scroll != egui::Vec2::ZERO {
                // Kółko (pionowe) i Shift+kółko / gest poziomy przewijają oś czasu.
                scrolled |= state.view.scroll_px(scroll.x + scroll.y, rect.width());
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
        if state.carrying {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if response.dragged_by(PointerButton::Primary) {
            let dx = response.drag_delta().x;
            if dx != 0.0 {
                scrolled |= state.view.scroll_px(dx, rect.width());
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if scrolled {
            // Użytkownik sam przewinął – widok przestaje gonić kursor (do PLAY/przewinięcia).
            state.follow_playback = false;
            events.push(WaveformEvent::ViewChanged);
        }
        if changed {
            state.last_user_view_change = now;
            events.push(WaveformEvent::ViewChanged);
        }
        // Podążanie za kursorem (przeskok o stronę), chyba że użytkownik przewinął sam albo
        // właśnie przybliżał.
        if self.playing
            && state.follow_playback
            && !response.dragged()
            && state.scroll_grab.is_none()
            && now - state.last_user_view_change > FOLLOW_PAUSE_SECS
        {
            if let Some(c) = self.cursor {
                if state.view.ensure_visible(c, FOLLOW_LEAD) {
                    events.push(WaveformEvent::ViewChanged);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_clicks(
        &self,
        ui: &Ui,
        state: &mut WaveformState,
        response: &Response,
        wave: Rect,
        label_row: Rect,
        slots: &[LabelSlot],
        events: &mut Vec<WaveformEvent>,
    ) {
        let data = self.data;
        let full = wave.union(label_row);
        // Pasek suwaka pod etykietami nie zaznacza (nawet gdy suwaka nie widać).
        let pointer = response
            .interact_pointer_pos()
            .filter(|p| p.y <= label_row.bottom());
        let index_at = |state: &WaveformState, p: egui::Pos2| {
            data.segment_index_at(state.view.x_to_frame(p.x, full.left(), full.width()))
        };
        if response.clicked() {
            // Klik obok otwartego pola edycji zatwierdza poprawną wartość.
            if let Some(ev) = self.finish_edit(state) {
                events.push(ev);
            }
            if let Some(p) = pointer {
                let hit = label_row
                    .contains(p)
                    .then(|| hit_test_labels(slots, p, SKIP_SLOP))
                    .flatten()
                    .filter(|h| self.editable && data.segments()[h.index].is_pause());
                match hit {
                    Some(LabelHit {
                        index,
                        part: LabelPart::Skip,
                    }) => {
                        let seg = data.segments()[index];
                        state.editor = None;
                        events.push(WaveformEvent::SetPause {
                            segment: seg.source,
                            action: edit::toggle_skip_action(
                                seg.action,
                                seg.state == SegmentState::PauseSkipped,
                            ),
                        });
                    }
                    Some(LabelHit {
                        index,
                        part: LabelPart::Length,
                    }) => open_editor(state, &data.segments()[index], self.sep()),
                    // Klik na części albo pauzie zaznacza ją (bez przewijania, §13). Drugi
                    // klik dwukliku nie odznacza (dwuklik gra część i zostawia ją zaznaczoną).
                    None if !response.double_clicked() => {
                        if let Some(i) = index_at(state, p) {
                            let kind = ClickKind::from_modifiers(&ui.input(|i| i.modifiers));
                            if state.selection.click(data.segments(), i, kind) {
                                events.push(WaveformEvent::SelectionChanged);
                            }
                        }
                    }
                    None => {}
                }
            }
        }
        if response.double_clicked() {
            if let Some(i) = pointer
                .filter(|p| wave.contains(*p))
                .and_then(|p| index_at(state, p))
            {
                let seg = data.segments()[i];
                if !seg.is_pause() {
                    events.push(WaveformEvent::PlayPart {
                        segment: seg.source,
                    });
                }
            }
        }
        if response.secondary_clicked() && self.editable {
            let index = pointer.and_then(|p| index_at(state, p));
            // PPM na niezaznaczonym elemencie zaznacza tylko jego (jak w menedżerach plików).
            if let Some(i) = index.filter(|&i| !state.selection.contains(data.segments(), i)) {
                if state.selection.click(data.segments(), i, ClickKind::Plain) {
                    events.push(WaveformEvent::SelectionChanged);
                }
            }
            state.context_segment = index.map(|i| data.segments()[i].source.start);
        }
    }

    /// Zamyka pole edycji; zwraca zmianę pauzy, jeśli wpisano inną, poprawną wartość.
    fn finish_edit(&self, state: &mut WaveformState) -> Option<WaveformEvent> {
        let ed = state.editor.take()?;
        let seg = self
            .data
            .segment_index_starting_at(ed.segment_start)
            .map(|i| self.data.segments()[i])
            .filter(|s| s.is_pause())?;
        if ed.text.trim() == ed.initial.trim() {
            return None;
        }
        let ms = parse_duration_input(&ed.text).ok()?;
        Some(WaveformEvent::SetPause {
            segment: seg.source,
            action: edit::length_action(ms, seg.original_ms),
        })
    }

    fn sep(&self) -> char {
        self.i18n.language().decimal_separator()
    }

    fn hover_feedback(
        &self,
        ui: &Ui,
        response: Response,
        hit: Option<LabelHit>,
        wave: Rect,
    ) -> Response {
        let Some(hit) = hit else {
            let over_wave = response.hover_pos().is_some_and(|p| wave.contains(p));
            if over_wave && !response.dragged() {
                return response.on_hover_text(self.i18n.tr("wf-hint-select"));
            }
            return response;
        };
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let seg = &self.data.segments()[hit.index];
        let sep = self.sep();
        let text = match hit.part {
            LabelPart::Skip if seg.state == SegmentState::PauseSkipped => {
                self.i18n.tr("wf-hint-unskip")
            }
            LabelPart::Skip => self.i18n.tr("wf-hint-skip"),
            LabelPart::Length => {
                let mut t = self.i18n.tr("wf-hint-edit-length");
                if seg.state != SegmentState::Pause {
                    t.push('\n');
                    t.push_str(&self.i18n.tr_args(
                        "wf-hint-original-length",
                        &[("value", self.duration_text(seg.original_ms, sep).into())],
                    ));
                }
                t
            }
        };
        response.on_hover_text_at_pointer(text)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_wave(
        &self,
        ui: &Ui,
        state: &mut WaveformState,
        painter: &egui::Painter,
        wave: Rect,
        vis: std::ops::Range<usize>,
        selected: &[usize],
        note_rects: &[(usize, Rect)],
    ) {
        let c = self.colors;
        let data = self.data;
        let segs = data.segments();
        let ppp = ui.ctx().pixels_per_point();
        let px = 1.0 / ppp;
        let m = self.metrics;
        painter.rect_filled(wave, m.corner, c.background);
        // Pasma zaznaczonych elementów w widoku (liczone raz – cache przebiegu niżej).
        let selected_bands: Vec<Rect> = selected
            .iter()
            .filter(|i| vis.contains(*i))
            .map(|&i| {
                let (x0, x1) = self.segment_x(state, &segs[i], wave);
                Rect::from_min_max(pos2(x0, wave.top()), pos2(x1.max(x0 + px), wave.bottom()))
            })
            .collect();

        // Tła pauz.
        for i in vis.clone() {
            let seg = &segs[i];
            if !seg.is_pause() {
                continue;
            }
            let (x0, x1) = self.segment_x(state, seg, wave);
            let band =
                Rect::from_min_max(pos2(x0, wave.top()), pos2(x1.max(x0 + px), wave.bottom()));
            let color = match seg.state {
                SegmentState::PauseModified => c.pause_modified_band,
                SegmentState::PauseSkipped => c.pause_skipped_band,
                _ => c.pause_band,
            };
            // Pauza jako jasne zaokrąglone pole (makieta A).
            painter.rect_filled(band.shrink2(vec2(0.0, 2.0)), m.corner, color);
            if seg.state == SegmentState::PauseSkipped && band.width() >= 3.0 {
                hatch(painter, band, c.pause_skipped_hatch);
            }
        }
        // Zaznaczone części i pauzy: tło pod przebiegiem.
        for band in &selected_bands {
            painter.rect_filled(*band, m.card_corner, c.selection_band);
        }
        painter.hline(wave.x_range(), wave.center().y, Stroke::new(px, c.axis));

        // Przebieg: jedna kolumna na piksel fizyczny, dane z cache (PeakCache::query).
        paint_peaks(
            ppp,
            data,
            PeakColors::of(c),
            &mut state.cache,
            painter,
            wave,
            state.view.query_range(),
        );
        // …i obramowanie (sąsiednie zaznaczone elementy – jedna ramka na każdy).
        for band in &selected_bands {
            painter.rect_stroke(
                band.shrink(m.selection_stroke / 2.0),
                m.card_corner,
                Stroke::new(m.selection_stroke, c.selection_stroke),
                egui::StrokeKind::Inside,
            );
        }

        // Znaczniki i kursor.
        let v = &state.view;
        for m in self.markers {
            let f = m.frame as f64;
            if f >= v.start() && f <= v.end() {
                let x = v.frame_to_x(f, wave.left(), wave.width());
                painter.vline(
                    x,
                    wave.y_range(),
                    Stroke::new(1.0, m.color.unwrap_or(c.marker)),
                );
            }
        }
        self.paint_part_preview(ui, painter, state, wave);
        let v = &state.view;
        if let Some((s, e)) = self.highlight {
            if (e as f64) > v.start() && (s as f64) < v.end() {
                let x0 = v.frame_to_x(s as f64, wave.left(), wave.width());
                let x1 = v.frame_to_x(e as f64, wave.left(), wave.width());
                let r =
                    Rect::from_min_max(pos2(x0, wave.top()), pos2(x1.max(x0 + 2.0), wave.bottom()))
                        .shrink(1.0);
                painter.rect_stroke(
                    r,
                    2.0,
                    Stroke::new(2.0, c.detail_highlight),
                    egui::StrokeKind::Inside,
                );
            }
        }
        self.paint_notes(ui, painter, note_rects);
        if let Some(cur) = self.cursor {
            let f = cur as f64;
            if f >= v.start() && f <= v.end() {
                let x = v.frame_to_x(f, wave.left(), wave.width());
                painter.vline(x, wave.y_range(), Stroke::new(2.0, c.cursor));
                // Główka kursora u góry przebiegu (makieta A).
                painter.circle_filled(pos2(x, wave.top() + 4.0), 4.0, c.cursor);
            }
        }
    }

    /// Wysokość pigułki opisu części.
    fn note_height(ui: &Ui) -> f32 {
        ui.text_style_height(&TextStyle::Small) + 4.0
    }

    /// Miejsca opisów w bieżącym widoku (bez opisów w podglądzie auto-podziału – jego
    /// etykiety stoją w tym samym miejscu – i pod otwartym polem opisu).
    fn note_rects(&self, ui: &Ui, state: &WaveformState, wave: Rect) -> Vec<(usize, Rect)> {
        if !self.part_preview.is_empty() || self.notes.is_empty() {
            return Vec::new();
        }
        let editing = state.note_editor.as_ref().map(|e| e.start);
        notes::note_rects(self.notes, &state.view, wave, Self::note_height(ui))
            .into_iter()
            .filter(|(i, _)| Some(self.notes[*i].start) != editing)
            .collect()
    }

    /// Pigułki opisów: tło i obrys etykiet znaczników z motywu, tekst skracany „…”.
    fn paint_notes(&self, ui: &Ui, painter: &egui::Painter, rects: &[(usize, Rect)]) {
        let c = self.colors;
        let font = TextStyle::Small.resolve(ui.style());
        for (i, r) in rects {
            let mut job = egui::text::LayoutJob::single_section(
                self.notes[*i].text.clone(),
                egui::TextFormat::simple(font.clone(), c.marker_label_fg),
            );
            job.wrap.max_width = (r.width() - 8.0).max(1.0);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let galley = painter.layout_job(job);
            let pill = Rect::from_min_size(r.min, vec2(galley.size().x + 8.0, r.height()));
            painter.rect_filled(pill, self.metrics.pill_corner, c.marker_label_bg);
            painter.rect_stroke(
                pill,
                self.metrics.pill_corner,
                Stroke::new(1.0, c.marker),
                egui::StrokeKind::Inside,
            );
            painter.galley(
                pos2(pill.left() + 4.0, pill.center().y - galley.size().y / 2.0),
                galley,
                c.marker_label_fg,
            );
        }
    }

    /// Pole opisu nad częścią: Enter (albo klik obok) zatwierdza, Esc anuluje, pusty tekst
    /// usuwa opis (decyduje komenda `part_note`).
    fn note_editor(
        &self,
        ui: &mut Ui,
        state: &mut WaveformState,
        wave: Rect,
        events: &mut Vec<WaveformEvent>,
    ) {
        let Some(ed) = state.note_editor.as_mut() else {
            return;
        };
        let Some(seg) = self
            .data
            .segment_index_starting_at(ed.start)
            .map(|i| self.data.segments()[i])
            .filter(|s| !s.is_pause())
        else {
            state.note_editor = None;
            return;
        };
        let v = &state.view;
        let x0 = v
            .frame_to_x(seg.source.start as f64, wave.left(), wave.width())
            .max(wave.left());
        let x1 = v
            .frame_to_x(seg.source.end as f64, wave.left(), wave.width())
            .min(wave.right());
        let width = (x1 - x0)
            .clamp(NOTE_EDIT_MIN, NOTE_EDIT_MAX)
            .min(wave.width());
        let left = ((x0 + x1 - width) / 2.0).clamp(wave.left(), wave.right() - width);
        let height = ui.spacing().interact_size.y;
        let edit_rect = Rect::from_min_size(
            pos2(left, wave.top() + notes::NOTE_INSET),
            vec2(width, height),
        );
        let id = ui.scope_id().with("tp-wf-note-edit");
        let focused = ui.memory(|m| m.has_focus(id));
        let te = egui::TextEdit::singleline(&mut ed.text)
            .id(id)
            .frame(crate::style::text_field_frame(ui, focused))
            .hint_text(self.i18n.tr("wf-note-hint"))
            .char_limit(tp_core::notes::MAX_PART_NOTE_CHARS)
            .desired_width(width - 12.0);
        let out = ui
            .scope_builder(UiBuilder::new().max_rect(edit_rect), |ui| te.show(ui))
            .inner;
        if ed.just_opened {
            ed.just_opened = false;
            out.response.request_focus();
            let mut st = out.state;
            st.cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&ed.text)));
            st.store(ui.ctx(), id);
            return;
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            state.note_editor = None;
            return;
        }
        if out.response.lost_focus() {
            let ed = state.note_editor.take().expect("pole opisu otwarte");
            state.submitted_note = Some((ed.start, ed.text));
            events.push(WaveformEvent::NoteSubmitted);
        }
    }

    /// Kreski podglądu części: przerywana linia i opis u góry (kolejne opisy nie zachodzą
    /// na siebie – gdy brak miejsca, opis jest pomijany, kreska zostaje).
    fn paint_part_preview(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        state: &WaveformState,
        wave: Rect,
    ) {
        if self.part_preview.is_empty() {
            return;
        }
        let c = self.colors;
        let v = &state.view;
        let stroke = Stroke::new(2.0, c.part_preview);
        let font = TextStyle::Small.resolve(ui.style());
        let mut free_from = f32::NEG_INFINITY;
        for t in self.part_preview {
            let f = t.frame as f64;
            if f < v.start() || f > v.end() {
                continue;
            }
            let x = v.frame_to_x(f, wave.left(), wave.width());
            painter.add(Shape::dashed_line(
                &[pos2(x, wave.top()), pos2(x, wave.bottom())],
                stroke,
                6.0,
                4.0,
            ));
            if x < free_from {
                continue;
            }
            let galley = painter.layout_no_wrap(t.label.clone(), font.clone(), c.marker_label_fg);
            let r = Rect::from_min_size(pos2(x + 2.0, wave.top() + 2.0), galley.size())
                .expand2(vec2(3.0, 1.0));
            if r.right() > wave.right() {
                continue;
            }
            painter.rect_filled(r, 2.0, c.marker_label_bg);
            painter.rect_stroke(
                r,
                2.0,
                Stroke::new(1.0, c.part_preview),
                egui::StrokeKind::Inside,
            );
            painter.galley(pos2(x + 2.0, wave.top() + 2.0), galley, c.marker_label_fg);
            free_from = r.right() + 4.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_labels(
        &self,
        painter: &egui::Painter,
        state: &WaveformState,
        label_row: Rect,
        requests: &[LabelRequest],
        slots: &[LabelSlot],
        galleys: &[Arc<Galley>],
        hover: Option<LabelHit>,
        selected: &[usize],
    ) {
        let c = self.colors;
        let editing = state
            .editor
            .as_ref()
            .and_then(|e| self.data.segment_index_starting_at(e.segment_start));
        // Sloty są podciągiem żądań w tej samej kolejności.
        let mut r = 0;
        for slot in slots {
            while requests[r].index != slot.index {
                r += 1;
            }
            let galley = &galleys[r];
            let seg = &self.data.segments()[slot.index];
            let hovered = |part| {
                hover
                    == Some(LabelHit {
                        index: slot.index,
                        part,
                    })
            };
            if editing != Some(slot.index) {
                if selected.binary_search(&slot.index).is_ok() {
                    // Długość zaznaczonego elementu jako „pigułka” w kolorze zaznaczenia.
                    let m = self.metrics;
                    painter.rect_filled(
                        slot.text.expand2(vec2(m.pad, 1.0)),
                        m.pill_corner,
                        c.selection_label_bg,
                    );
                } else if hovered(LabelPart::Length) {
                    painter.rect_filled(slot.text.expand(2.0), 3.0, c.hover);
                } else if seg.is_pause() {
                    // Długość pauzy w obrysowanej „pigułce” (makieta A), razem z „×”.
                    let pill = pill_rect(slot, LABEL_GAP - 0.5);
                    painter.rect(
                        pill,
                        pill.height() / 2.0,
                        c.marker_label_bg,
                        Stroke::new(1.0, c.axis),
                        egui::StrokeKind::Inside,
                    );
                }
                let pos = pos2(
                    slot.text.min.x,
                    label_row.center().y - galley.size().y / 2.0,
                );
                painter.galley(pos, galley.clone(), c.label);
            }
            if let Some(skip) = slot.skip {
                let active = seg.state == SegmentState::PauseSkipped;
                let fg = if active {
                    painter.rect_filled(skip, 3.0, c.skip_button_active);
                    c.skip_button_active_fg
                } else {
                    if hovered(LabelPart::Skip) {
                        painter.rect_filled(skip.expand(1.0), 3.0, c.hover);
                    }
                    c.skip_button
                };
                let k = skip.shrink(3.5);
                let stroke = Stroke::new(1.5, fg);
                painter.line_segment([k.left_top(), k.right_bottom()], stroke);
                painter.line_segment([k.right_top(), k.left_bottom()], stroke);
            }
        }
    }

    fn pause_editor(
        &self,
        ui: &mut Ui,
        state: &mut WaveformState,
        rect: Rect,
        label_row: Rect,
        events: &mut Vec<WaveformEvent>,
    ) {
        let Some(ed) = state.editor.as_mut() else {
            return;
        };
        let Some(index) = self
            .data
            .segment_index_starting_at(ed.segment_start)
            .filter(|&i| self.data.segments()[i].is_pause())
        else {
            state.editor = None;
            return;
        };
        let seg = self.data.segments()[index];
        let v = &state.view;
        let x0 = v
            .frame_to_x(seg.source.start as f64, rect.left(), rect.width())
            .max(rect.left());
        let x1 = v
            .frame_to_x(seg.source.end as f64, rect.left(), rect.width())
            .min(rect.right());
        let half = EDIT_WIDTH / 2.0;
        let cx = ((x0 + x1) / 2.0).clamp(
            rect.left() + half,
            (rect.right() - half).max(rect.left() + half),
        );
        let edit_rect = egui::Rect::from_center_size(
            pos2(cx, label_row.center().y),
            vec2(EDIT_WIDTH, label_row.height()),
        );
        let id = ui.scope_id().with("tp-wf-pause-edit");
        let mut te = egui::TextEdit::singleline(&mut ed.text)
            .id(id)
            .desired_width(EDIT_WIDTH - 8.0)
            .align(egui::Align2::CENTER_CENTER);
        if ed.invalid {
            te = te.text_color(self.colors.edit_error);
        }
        let out = ui
            .scope_builder(UiBuilder::new().max_rect(edit_rect), |ui| te.show(ui))
            .inner;
        if ed.just_opened {
            ed.just_opened = false;
            out.response.request_focus();
            let mut st = out.state;
            st.cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&ed.text)));
            st.store(ui.ctx(), id);
            return;
        }
        if out.response.changed() {
            ed.invalid = false;
        }
        if ed.invalid {
            out.response
                .show_tooltip_text(self.i18n.tr("wf-invalid-length"));
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if escape {
            state.editor = None;
            return;
        }
        if !out.response.lost_focus() {
            return;
        }
        if ed.text.trim() == ed.initial.trim() {
            state.editor = None;
            return;
        }
        match parse_duration_input(&ed.text) {
            Ok(ms) => {
                events.push(WaveformEvent::SetPause {
                    segment: seg.source,
                    action: edit::length_action(ms, seg.original_ms),
                });
                state.editor = None;
            }
            Err(_) if enter => {
                ed.invalid = true;
                out.response.request_focus();
            }
            // Klik obok przy błędnej wartości – rezygnacja bez zmian.
            Err(_) => state.editor = None,
        }
    }

    fn context_menu(
        &self,
        response: &Response,
        state: &mut WaveformState,
        events: &mut Vec<WaveformEvent>,
    ) {
        let Some(index) = state
            .context_segment
            .and_then(|s| self.data.segment_index_starting_at(s))
        else {
            return;
        };
        let seg = self.data.segments()[index];
        let i18n = self.i18n;
        let sep = self.sep();
        response.context_menu(|ui| {
            if !seg.is_pause() && ui.button(i18n.tr("wf-menu-describe")).clicked() {
                events.push(WaveformEvent::DescribePart {
                    start: seg.source.start,
                });
            }
            if seg.is_pause() {
                if seg.state == SegmentState::PauseSkipped {
                    if ui.button(i18n.tr("wf-menu-unskip")).clicked() {
                        events.push(WaveformEvent::SetPause {
                            segment: seg.source,
                            action: None,
                        });
                    }
                } else if ui.button(i18n.tr("wf-menu-skip")).clicked() {
                    events.push(WaveformEvent::SetPause {
                        segment: seg.source,
                        action: Some(PauseAction::Skip),
                    });
                }
                if ui.button(i18n.tr("wf-menu-edit-length")).clicked() {
                    open_editor(state, &seg, sep);
                }
                if seg.state == SegmentState::PauseModified
                    && ui.button(i18n.tr("wf-menu-restore")).clicked()
                {
                    events.push(WaveformEvent::SetPause {
                        segment: seg.source,
                        action: None,
                    });
                }
                ui.separator();
            }
            let parts = state.selection.sound_count(self.data.segments());
            if ui
                .add_enabled(
                    parts > 0 && self.drag_out,
                    egui::Button::new(i18n.tr("wf-menu-add-detail")),
                )
                .clicked()
            {
                events.push(WaveformEvent::AddToDetail);
            }
            if ui.button(i18n.tr("wf-menu-play-selection")).clicked() {
                events.push(WaveformEvent::PlaySelection);
            }
            if ui.button(i18n.tr("wf-menu-clear-selection")).clicked() && state.selection.clear() {
                events.push(WaveformEvent::SelectionChanged);
            }
        });
    }
}

fn open_editor(state: &mut WaveformState, seg: &DisplaySegment, sep: char) {
    if !seg.is_pause() {
        return;
    }
    let text = format_edit_value(seg.label_ms(), sep);
    state.editor = Some(PauseEditor {
        segment_start: seg.source.start,
        initial: text.clone(),
        text,
        invalid: false,
        just_opened: true,
    });
}

/// Tor suwaka w pasku `row` (środek paska, pełna szerokość).
fn scroll_track(row: Rect) -> Rect {
    Rect::from_center_size(row.center(), vec2(row.width(), SCROLL_TRACK))
}

/// Suwak pod widmem: przeciąganie uchwytu przewija, klik na torze przenosi tam uchwyt
/// (środkiem). Ręczne przewinięcie wyłącza podążanie za kursorem.
fn handle_scrollbar(
    ui: &Ui,
    state: &mut WaveformState,
    r: &Response,
    row: Rect,
    events: &mut Vec<WaveformEvent>,
) {
    let track = scroll_track(row);
    let (x0, x1) = state
        .view
        .thumb(track.left(), track.width(), SCROLL_MIN_THUMB);
    let pointer = r.interact_pointer_pos();
    if r.drag_started() {
        if let Some(p) = pointer {
            // Chwyt poza uchwytem: uchwyt skacze pod wskaźnik (środkiem) i jedzie dalej.
            let grab = if p.x >= x0 && p.x <= x1 {
                p.x - x0
            } else {
                (x1 - x0) / 2.0
            };
            state.scroll_grab = Some(grab);
        }
    }
    if !r.dragged() {
        state.scroll_grab = None;
    }
    let target = match (state.scroll_grab, pointer) {
        (Some(grab), Some(p)) if r.dragged() => Some(p.x - grab),
        (_, Some(p)) if r.clicked() && !(p.x >= x0 && p.x <= x1) => Some(p.x - (x1 - x0) / 2.0),
        _ => None,
    };
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Default);
    }
    if let Some(x) = target {
        if state
            .view
            .scroll_to_thumb(x, track.left(), track.width(), SCROLL_MIN_THUMB)
        {
            state.follow_playback = false;
            events.push(WaveformEvent::ViewChanged);
        }
    }
}

/// Tor i uchwyt suwaka (kolory z motywu: ścieżka suwaka i akcent, makieta A).
fn paint_scrollbar(ui: &Ui, state: &WaveformState, r: &Response, row: Rect) {
    let s = crate::style::surface(ui.ctx());
    let track = scroll_track(row);
    let painter = ui.painter_at(row);
    let radius = SCROLL_TRACK / 2.0;
    painter.rect_filled(track, radius, s.rail);
    let (x0, x1) = state
        .view
        .thumb(track.left(), track.width(), SCROLL_MIN_THUMB);
    let thumb = Rect::from_min_max(pos2(x0, track.top()), pos2(x1, track.bottom()));
    let active = r.dragged() || r.hover_pos().is_some_and(|p| thumb.contains(p));
    let color = if active { s.accent_text } else { s.accent };
    painter.rect_filled(thumb, radius, color);
}

/// Kreskowanie ukośne (pauza pominięta), przycięte do prostokąta.
pub(crate) fn hatch(painter: &egui::Painter, rect: Rect, color: Color32) {
    const SPACING: f32 = 7.0;
    let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let stroke = Stroke::new(1.0, color);
    let h = rect.height();
    let mut x = rect.left() - h;
    while x < rect.right() {
        p.line_segment([pos2(x, rect.bottom()), pos2(x + h, rect.top())], stroke);
        x += SPACING;
    }
}

/// Rysuje przebieg zakresu `range` (ramki źródła) w prostokącie `wave`: zaokrąglone słupki
/// co [`BAR_PITCH`] pt (wyrównane do pikseli fizycznych), kolor dźwięku/pauzy według
/// odcinków, RMS w środku. Wspólne dla widma
/// i linii szczegółowej (te same kolory i dane).
/// Kolory przebiegu (dźwięk, jego RMS, pauza) – z motywu; linia szczegółowa podaje kolor
/// nagrania.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PeakColors {
    pub sound: Color32,
    pub sound_rms: Color32,
    pub pause: Color32,
}

impl PeakColors {
    pub(crate) fn of(c: &WaveformColors) -> Self {
        Self {
            sound: c.sound,
            sound_rms: c.sound_rms,
            pause: c.pause,
        }
    }
}

pub(crate) fn paint_peaks(
    ppp: f32,
    data: &WaveformData,
    c: PeakColors,
    cache: &mut Option<ColumnCache>,
    painter: &egui::Painter,
    wave: Rect,
    range: (u64, u64),
) {
    let segs = data.segments();
    // Słupki makiety A: stały odstęp i szerokość w pikselach fizycznych (ostre krawędzie
    // przy 100/150/200%), zaokrąglone końce rysowane z wygładzaniem.
    let pitch_px = (BAR_PITCH * ppp).round().max(2.0);
    let bar_px = (pitch_px * BAR_FILL).round().clamp(1.0, pitch_px - 1.0);
    let columns = ((wave.width() * ppp / pitch_px).floor() as usize).max(1);
    let peaks_id = data.peaks_id();
    let fresh = cache
        .as_ref()
        .is_some_and(|k| k.peaks_id == peaks_id && k.range == range && k.columns == columns);
    if !fresh {
        *cache = Some(ColumnCache {
            peaks_id,
            range,
            columns,
            buckets: data.peaks().query(range.0, range.1, columns),
        });
    }
    let buckets = &cache.as_ref().expect("cache ustawiony wyżej").buckets;
    let frames_per_col = range.1.saturating_sub(range.0) as f64 / columns as f64;
    let mid = wave.center().y;
    let half = (wave.height() / 2.0 - 1.0).max(1.0);
    let bar_w = bar_px / ppp;
    let radius = bar_w / 2.0;
    let left_px = (wave.left() * ppp).round() + ((pitch_px - bar_px) / 2.0).floor();
    let gain = data.gain();
    let mut shapes = Vec::with_capacity(columns * 2);
    let first = data.visible_range(range.0 as f64, range.1 as f64).start;
    let mut j = first.min(segs.len().saturating_sub(1));
    for (col, b) in buckets.iter().enumerate() {
        let center = range.0 as f64 + (col as f64 + 0.5) * frames_per_col;
        while j + 1 < segs.len() && (segs[j].source.end as f64) <= center {
            j += 1;
        }
        let is_pause = segs.get(j).is_some_and(|s| s.is_pause());
        let x = (left_px + col as f32 * pitch_px) / ppp;
        let hi = (b.max * gain).clamp(-1.0, 1.0);
        let lo = (b.min * gain).clamp(-1.0, 1.0);
        // Słupek symetryczny względem osi (połowa rozpiętości szczytów), nie niższy niż
        // kropka o średnicy szerokości słupka.
        let amp = ((hi - lo) / 2.0).max(0.0) * half;
        let bar = |a: f32| {
            let a = a.max(radius);
            Rect::from_min_max(pos2(x, mid - a), pos2(x + bar_w, mid + a))
        };
        let color = if is_pause { c.pause } else { c.sound };
        shapes.push(Shape::rect_filled(bar(amp), radius, color));
        if !is_pause && b.rms > 0.0 {
            let r = (b.rms * gain).min(1.0) * half;
            if r >= 2.0 * radius {
                shapes.push(Shape::rect_filled(bar(r.min(amp)), radius, c.sound_rms));
            }
        }
    }
    painter.extend(shapes);
}
