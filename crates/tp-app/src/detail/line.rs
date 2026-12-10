//! Linia szczegółowa z wieloma częściami (PLAN.md §13): części z różnych nagrań po kolei,
//! każda z podpisem „nagranie · część · długość” w kolorze nagrania, przerwy między nimi
//! z długością (klik = edycja jak przy pauzach), znacznik **Start** i kursor odtwarzania.
//!
//! Mysz: klik na części = fokus linii, zaznaczenie części i znacznik Start w tym miejscu
//! (PLAY gra od niego); przeciągnięcie części = zmiana kolejności; upuszczenie zaznaczenia
//! z widma ([`SelectionDrag`]) = wstawienie w tym miejscu; PPM = menu (usuń, usuń Start).
//! Części bez nagrania są wyszarzone z opisem „brak nagrania” (przy odtwarzaniu pomijane).
//!
//! Widget niczego nie zapisuje: zwraca [`LineEvent`]y; wywołujący zamienia je na komendy
//! `detail_*` (każda = jeden krok Ctrl+Z). Rozmieszczenie: [`super::layout`].

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Color32, CursorIcon, FontId, Galley, Key, Rect, Sense,
    Stroke, TextFormat, TextStyle, Ui, UiBuilder,
};
use tp_core::{DetailItemId, FrameRange, StartMarker};
use tp_i18n::I18n;

use super::layout::{
    drop_index, frame_in, gap_at, layout_line, move_index, part_at, x_of, LineMetrics, PartSlot,
};
use crate::controls::icons::Icon;
use crate::layout_view::{panel_header, HeaderAction};
use crate::theme::{mix, Metrics, WaveformColors};
use crate::waveform::labels::{
    format_duration, format_edit_value, parse_duration_input, DurationText,
};
use crate::waveform::{hatch, paint_peaks, ColumnCache, PeakColors, SelectionDrag, WaveformData};

/// Najmniejsza szerokość części (px) – da się ją kliknąć i przeciągnąć.
const MIN_PART: f32 = 44.0;
/// Najmniejsza szerokość przerwy (px) – miejsce na jej długość.
const MIN_GAP: f32 = 18.0;
/// Szerokość pola edycji przerwy.
const EDIT_WIDTH: f32 = 64.0;
/// Najmniejsza wysokość pasma części.
const MIN_BAND: f32 = 24.0;
/// Krok zmiany przerwy kółkiem myszy i strzałkami (0,1 s).
pub const GAP_STEP_MS: u32 = 100;
/// Najdłuższa przerwa ustawiana w linii (30 s; limit bazy jest wyższy).
pub const GAP_EDIT_MAX_MS: u32 = 30_000;
/// Przesunięcie kółka (punkty egui) na jeden krok przerwy przy płynnym przewijaniu
/// (touchpad): tyle, ile jeden ząbek kółka (`InputOptions::line_scroll_speed`).
const WHEEL_POINTS_PER_STEP: f32 = 40.0;

/// Przerwa po `steps` krokach [`GAP_STEP_MS`] (ujemne – krócej), liczona od bieżącej
/// wartości `ms` (D1 z `docs/review-faza9b.md`). Pole ogranicza tylko zmiany użytkownika:
/// krok w górę nie wychodzi ponad 30 s ([`GAP_EDIT_MAX_MS`]), a przerwa już dłuższa
/// (z zaznaczonej pauzy, importu, starszych danych) zostaje bez zmian – w górę nic się nie
/// dzieje, w dół skraca się o krok od bieżącej wartości (45 s → 44,9 s), nigdy skokiem do
/// 30 s ani do 0.
pub fn step_gap(ms: u32, steps: i32) -> u32 {
    let delta = i64::from(steps) * i64::from(GAP_STEP_MS);
    let top = i64::from(ms.max(GAP_EDIT_MAX_MS));
    (i64::from(ms) + delta).clamp(0, top) as u32
}

/// Kroki przerwy z ruchu kółka w tej klatce: ząbek kółka (`Line`, `Page`) to jeden krok
/// w swoją stronę; płynne przewijanie (`Point`, touchpad) zbiera się w `acc` do
/// [`WHEEL_POINTS_PER_STEP`], żeby jeden gest nie dawał kroku (i kroku Ctrl+Z) w każdej
/// klatce. Zwraca liczbę kroków (dodatnia – dłużej).
pub fn wheel_steps(events: &[egui::Event], acc: &mut f32) -> i32 {
    let mut steps = 0;
    for e in events {
        let egui::Event::MouseWheel { unit, delta, .. } = e else {
            continue;
        };
        let d = delta.y + delta.x;
        match unit {
            egui::MouseWheelUnit::Point => {
                *acc += d;
                while acc.abs() >= WHEEL_POINTS_PER_STEP {
                    let sign = acc.signum();
                    steps += sign as i32;
                    *acc -= sign * WHEEL_POINTS_PER_STEP;
                }
            }
            egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                if d != 0.0 {
                    steps += d.signum() as i32;
                    *acc = 0.0;
                }
            }
        }
    }
    steps
}

/// Wpisana długość przerwy (jak długość pauzy: „1,5”, „1.5 s”, „0:02”); `None`, gdy
/// tekst jest błędny albo przerwa dłuższa niż [`GAP_EDIT_MAX_MS`].
pub fn parse_gap(text: &str) -> Option<u32> {
    parse_duration_input(text)
        .ok()
        .filter(|&ms| ms <= GAP_EDIT_MAX_MS)
}

/// Część do narysowania (dane przygotowuje wywołujący z `DetailEntry`).
pub struct LinePart<'a> {
    pub id: DetailItemId,
    /// „nagranie · część N · 9,4 s” albo „nagranie · brak nagrania”.
    pub caption: String,
    /// Zakres w ramkach źródła nagrania.
    pub range: FrameRange,
    pub len_ms: u64,
    /// Przerwa za częścią (ms).
    pub gap_ms: u32,
    /// Kolor nagrania (z motywu: `WaveformColors::recording_palette`).
    pub color: Color32,
    /// Brak nagrania – wyszarzona, pomijana przy odtwarzaniu.
    pub missing: bool,
    /// Opis części nagrania (uwagi 1.1 pkt 5) – na bloku, skracany „…”, pełny w podpowiedzi.
    pub note: Option<String>,
    /// Widmo nagrania (gdy znane – cache z dysku).
    pub data: Option<&'a WaveformData>,
}

/// Co zrobił użytkownik na linii. Wywołujący wykonuje zdarzenia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineEvent {
    /// Klik gdziekolwiek na linii: fokus (PLAY gra linię).
    Focus,
    /// Klik na części: znacznik Start w tym miejscu (`Command::detail_set_start`).
    SetStart { item: DetailItemId, at: u64 },
    /// Menu: usuń znacznik Start.
    ClearStart,
    /// Przeciągnięcie części (indeks po usunięciu, jak `Command::detail_move`).
    Move { id: DetailItemId, index: usize },
    /// Menu albo Delete: usuń część.
    Remove(DetailItemId),
    /// Nowa długość przerwy za częścią (wpisana, kółko myszy albo strzałki – każda zmiana
    /// to jeden krok Ctrl+Z).
    SetGap { id: DetailItemId, ms: u32 },
    /// „Zapisz fragmenty”: bieżąca linia jako nowa lista w „Zapisanych fragmentach”.
    SaveList,
    /// „Wyczyść”.
    Clear,
    /// „Zamknij” – zwija linię (zawartość zostaje).
    Close,
    /// Upuszczono zaznaczenie z widma w miejscu wstawienia `index`; `group` – tylko ta
    /// wykryta część ([`SelectionDrag::group`]).
    DropSelection { index: usize, group: Option<usize> },
}

struct GapEditor {
    id: DetailItemId,
    text: String,
    initial: String,
    invalid: bool,
    just_opened: bool,
}

/// Stan linii między klatkami (jeden na okno).
#[derive(Default)]
pub struct LineState {
    /// Zaznaczona część (Delete ją usuwa).
    pub selected: Option<DetailItemId>,
    drag: Option<DetailItemId>,
    gap_editor: Option<GapEditor>,
    menu: Option<DetailItemId>,
    caches: HashMap<DetailItemId, Option<ColumnCache>>,
    /// Niepełny krok kółka nad przerwą (płynne przewijanie, [`wheel_steps`]).
    wheel_acc: f32,
}

impl LineState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Przerywa przeciąganie, edycję przerwy i menu.
    pub fn cancel(&mut self) {
        self.drag = None;
        self.gap_editor = None;
        self.menu = None;
    }

    /// Trwa wpisywanie długości przerwy.
    pub fn is_editing(&self) -> bool {
        self.gap_editor.is_some()
    }
}

/// Widget linii szczegółowej. Tworzony co klatkę.
pub struct DetailLineView<'a> {
    pub parts: &'a [LinePart<'a>],
    /// Nagłówek: „Linia szczegółowa · 3 części z 2 nagrań · 20,4 s”.
    pub title: String,
    pub start: Option<StartMarker>,
    /// Grająca część i ramka źródła w niej.
    pub cursor: Option<(DetailItemId, u64)>,
    /// Linia ma fokus (PLAY gra jej części).
    pub focused: bool,
    /// Można zapisać linię jako listę fragmentów (linia niepusta, jest playlista, nie „Lekcja”).
    pub can_save: bool,
    pub colors: &'a WaveformColors,
    pub metrics: Metrics,
    pub i18n: &'a I18n,
}

impl DetailLineView<'_> {
    pub fn show(self, ui: &mut Ui, state: &mut LineState) -> Vec<LineEvent> {
        let i18n = self.i18n;
        let mut events = Vec::new();
        let exists = |id: DetailItemId| self.parts.iter().any(|p| p.id == id);
        if state.selected.is_some_and(|id| !exists(id)) {
            state.selected = None;
        }
        if state.drag.is_some_and(|id| !exists(id)) {
            state.drag = None;
        }
        if state.gap_editor.as_ref().is_some_and(|e| !exists(e.id)) {
            state.gap_editor = None;
        }
        state.caches.retain(|id, _| exists(*id));

        // Przyciski graficzne z podpowiedzią (uwagi autora 1.1 pkt 2).
        let actions = [
            HeaderAction {
                label: i18n.tr("dl-save"),
                tip: i18n.tr("dl-save-tip"),
                enabled: self.can_save,
                icon: Some(Icon::Save),
                icon_only: true,
                ..Default::default()
            },
            // Gumka z napisem „Wyczyść” (uwaga 16): sama ikona była za mało widoczna,
            // zwłaszcza wygaszona przy pustej linii. Przy pustej linii nieaktywna, ale widoczna.
            HeaderAction {
                label: i18n.tr("detail-clear"),
                tip: i18n.tr("detail-clear-tip"),
                enabled: !self.parts.is_empty(),
                icon: Some(Icon::Clear),
                icon_only: false,
                ..Default::default()
            },
            HeaderAction {
                label: i18n.tr("detail-close"),
                tip: i18n.tr("detail-close-tip"),
                enabled: true,
                icon: Some(Icon::Close),
                icon_only: true,
                ..Default::default()
            },
        ];
        match panel_header(ui, &self.title, &actions, i18n) {
            Some(0) => events.push(LineEvent::SaveList),
            Some(1) => events.push(LineEvent::Clear),
            Some(_) => events.push(LineEvent::Close),
            None => {}
        }
        // Przy bardzo niskim panelu sam pasek części (bez podpisów), żeby nic nie wyszło
        // poza kartę; podpisy wracają, gdy jest na nie miejsce.
        let height = ui.available_height().max(MIN_BAND);
        let avail = ui.available_width().max(50.0);
        let lens: Vec<u64> = self.parts.iter().map(|p| p.len_ms).collect();
        let gaps: Vec<u32> = self.parts.iter().map(|p| p.gap_ms).collect();
        let (slots, content_w) = layout_line(
            &lens,
            &gaps,
            &LineMetrics {
                width: avail,
                min_part: MIN_PART,
                min_gap: MIN_GAP,
            },
        );
        egui::ScrollArea::horizontal()
            .id_salt("tp-detail-line-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.body(ui, state, &slots, content_w, height, &mut events);
            });
        events
    }

    #[allow(clippy::too_many_arguments)]
    fn body(
        &self,
        ui: &mut Ui,
        state: &mut LineState,
        slots: &[PartSlot],
        content_w: f32,
        height: f32,
        events: &mut Vec<LineEvent>,
    ) {
        let c = self.colors;
        let m = self.metrics;
        let (rect, response) =
            ui.allocate_exact_size(vec2(content_w, height), Sense::click_and_drag());
        let cap_h = if height >= 2.0 * m.caption_height + MIN_BAND {
            m.caption_height
        } else {
            0.0
        };
        let caption_row = Rect::from_min_size(rect.min, vec2(rect.width(), cap_h));
        let gap_row = Rect::from_min_max(pos2(rect.left(), rect.bottom() - cap_h), rect.max);
        let band = Rect::from_min_max(
            pos2(rect.left(), caption_row.bottom() + m.gap / 2.0),
            pos2(rect.right(), gap_row.top() - m.gap / 2.0),
        );
        let abs = |s: &PartSlot| (rect.left() + s.x0, rect.left() + s.x1);
        let part_rect = |s: &PartSlot| {
            let (x0, x1) = abs(s);
            Rect::from_min_max(pos2(x0 + 1.0, band.top()), pos2(x1 - 1.0, band.bottom()))
        };
        let rel = |x: f32| x - rect.left();

        // Upuszczenie zaznaczenia z widma.
        let carrying = response.dnd_hover_payload::<SelectionDrag>().is_some();
        let mut indicator: Option<usize> = None;
        if carrying {
            indicator = response.hover_pos().map(|p| drop_index(slots, rel(p.x)));
        }
        if let Some(drag) = response.dnd_release_payload::<SelectionDrag>() {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                events.push(LineEvent::Focus);
                events.push(LineEvent::DropSelection {
                    index: drop_index(slots, rel(p.x)),
                    group: drag.group,
                });
            }
        }

        // Przeciąganie części (zmiana kolejności).
        if response.drag_started_by(egui::PointerButton::Primary) {
            state.drag = ui
                .input(|i| i.pointer.press_origin())
                .filter(|p| band.contains(*p))
                .and_then(|p| part_at(slots, rel(p.x)))
                .map(|i| self.parts[i].id);
            if state.drag.is_some() {
                state.gap_editor = None;
            }
        }
        if let Some(id) = state.drag {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let x = response.interact_pointer_pos().map(|p| rel(p.x));
            indicator = x.map(|x| drop_index(slots, x));
            if response.drag_stopped() || !response.dragged() {
                state.drag = None;
                let from = self.parts.iter().position(|p| p.id == id);
                if let (Some(from), Some(drop)) = (from, indicator) {
                    if let Some(index) = move_index(from, drop) {
                        events.push(LineEvent::Move { id, index });
                    }
                }
                indicator = None;
            }
        }

        // Klik: fokus, edycja przerwy albo zaznaczenie części i Start.
        if response.clicked() {
            events.push(LineEvent::Focus);
            if let Some(p) = response.interact_pointer_pos() {
                let x = rel(p.x);
                if gap_row.contains(p) || !band.contains(p) {
                    if let Some(i) = gap_at(slots, x).filter(|_| gap_row.contains(p)) {
                        let part = &self.parts[i];
                        let text = format_edit_value(u64::from(part.gap_ms), self.sep());
                        state.gap_editor = Some(GapEditor {
                            id: part.id,
                            initial: text.clone(),
                            text,
                            invalid: false,
                            just_opened: true,
                        });
                    }
                } else if let Some(i) = part_at(slots, x) {
                    let part = &self.parts[i];
                    state.selected = Some(part.id);
                    if !part.missing {
                        events.push(LineEvent::SetStart {
                            item: part.id,
                            at: frame_in(&slots[i], part.range.start, part.range.end, x),
                        });
                    }
                }
            }
        }
        if response.secondary_clicked() {
            events.push(LineEvent::Focus);
            state.menu = response
                .interact_pointer_pos()
                .and_then(|p| part_at(slots, rel(p.x)))
                .map(|i| self.parts[i].id);
            state.selected = state.menu.or(state.selected);
        }
        // Przerwa pod kursorem: kółko myszy zmienia ją o 0,1 s (jeden krok Ctrl+Z na ząbek).
        let hovered_gap = response
            .hover_pos()
            .filter(|p| cap_h > 0.0 && gap_row.contains(*p))
            .and_then(|p| gap_at(slots, rel(p.x)))
            .filter(|_| state.drag.is_none() && !carrying);
        if hovered_gap.is_none() {
            state.wheel_acc = 0.0;
        }
        if let Some(i) = hovered_gap {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            // Ząbki kółka w tej klatce (zdarzenia, nie wygładzone przewijanie); kółko zmienia
            // przerwę zamiast przewijać linię. Jeden krok na klatkę (jeden krok Ctrl+Z).
            let wheel = ui.input_mut(|i| {
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                wheel_steps(&i.events, &mut state.wheel_acc)
            });
            if wheel != 0 {
                let part = &self.parts[i];
                let ms = step_gap(part.gap_ms, wheel.signum());
                if ms != part.gap_ms {
                    events.push(LineEvent::SetGap { id: part.id, ms });
                    if let Some(ed) = state.gap_editor.as_mut().filter(|e| e.id == part.id) {
                        ed.text = format_edit_value(u64::from(ms), self.sep());
                        ed.initial = ed.text.clone();
                        ed.invalid = false;
                    }
                }
            }
        }
        let hovered_note = response
            .hover_pos()
            .filter(|p| band.contains(*p))
            .and_then(|p| part_at(slots, rel(p.x)))
            .and_then(|i| self.parts[i].note.clone());
        let hover_text = if hovered_gap.is_some() {
            Some(self.i18n.tr("detail-gap-tip"))
        } else if let Some(note) = hovered_note {
            Some(format!("{note}\n{}", self.i18n.tr("detail-hint-line")))
        } else if self.parts.is_empty() {
            None
        } else {
            Some(self.i18n.tr("detail-hint-line"))
        };
        let response = match hover_text {
            Some(t) if state.drag.is_none() && !carrying => response.on_hover_text(t),
            _ => response,
        };

        // Rysowanie.
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, m.card_corner, c.background);
        if self.focused || carrying {
            painter.rect_stroke(
                rect.shrink(0.5),
                m.card_corner,
                Stroke::new(1.0, c.selection_stroke),
                egui::StrokeKind::Inside,
            );
        }
        if self.parts.is_empty() {
            let font = TextStyle::Body.resolve(ui.style());
            let g = wrapped(
                &painter,
                self.i18n.tr("detail-empty-line"),
                font,
                c.label_weak,
                (rect.width() - 2.0 * m.pad).max(10.0),
            );
            painter.galley(rect.center() - g.size() / 2.0, g, c.label_weak);
        }
        let ppp = ui.ctx().pixels_per_point();
        let small = TextStyle::Small.resolve(ui.style());
        let sep = self.sep();
        for (part, slot) in self.parts.iter().zip(slots) {
            let r = part_rect(slot);
            let selected = state.selected == Some(part.id);
            // Pasmo części: tło w kolorze nagrania, przebieg, obramowanie zaznaczenia.
            if part.missing {
                painter.rect_filled(r, m.card_corner, c.pause_skipped_band);
                hatch(&painter, r, c.pause_skipped_hatch);
            } else {
                painter.rect_filled(r, m.card_corner, mix(c.background, part.color, 0.14));
                if let Some(data) = part.data {
                    let cache = state.caches.entry(part.id).or_default();
                    paint_peaks(
                        ppp,
                        data,
                        PeakColors {
                            sound: part.color,
                            sound_rms: mix(part.color, c.background, 0.35),
                            pause: c.pause,
                        },
                        cache,
                        &painter.with_clip_rect(r),
                        r.shrink2(vec2(0.0, 2.0)),
                        (part.range.start, part.range.end),
                    );
                }
            }
            if selected || state.drag == Some(part.id) {
                painter.rect_stroke(
                    r,
                    m.card_corner,
                    Stroke::new(m.selection_stroke, c.selection_stroke),
                    egui::StrokeKind::Inside,
                );
            }
            // Opis części na bloku: pigułka na dole pasma, tekst skracany „…”; omija
            // pigułkę znacznika Start (zajmuje większy wolny odcinek obok niej).
            if let Some(note) = part.note.as_deref() {
                let h = small.size + 4.0;
                let y0 = r.bottom() - h - 2.0;
                let mut span = (r.left() + m.pad, r.right() - m.pad);
                if let Some(sp) = self
                    .start
                    .filter(|s| s.item == part.id)
                    .and_then(|s| {
                        let x = x_of(slot, part.range.start, part.range.end, s.at) + rect.left();
                        self.start_pill(&painter, r, x, &small)
                    })
                    .filter(|sp| sp.bottom() > y0)
                {
                    let left = (span.0, sp.left() - m.gap);
                    let right = (sp.right() + m.gap, span.1);
                    span = if left.1 - left.0 >= right.1 - right.0 {
                        left
                    } else {
                        right
                    };
                }
                let max_w = span.1 - span.0;
                if max_w > 16.0 && r.height() >= h + 4.0 {
                    let g = elided(
                        &painter,
                        note.to_owned(),
                        small.clone(),
                        c.marker_label_fg,
                        max_w - 8.0,
                    );
                    let pill = Rect::from_min_size(pos2(span.0, y0), vec2(g.size().x + 8.0, h));
                    painter.rect_filled(pill, m.pill_corner, c.marker_label_bg);
                    painter.galley(
                        pos2(pill.left() + 4.0, pill.center().y - g.size().y / 2.0),
                        g,
                        c.marker_label_fg,
                    );
                }
            }
            // Podpis nad częścią: kropka w kolorze nagrania i tekst skracany „…”.
            let (x0, x1) = abs(slot);
            let captions = cap_h > 0.0;
            let dot_r = 4.0;
            let cy = caption_row.center().y;
            let text_x = x0 + 2.0 * dot_r + m.gap;
            let max_w = x1 - text_x - m.gap;
            if captions {
                painter.circle_filled(
                    pos2(x0 + dot_r + 1.0, cy),
                    dot_r,
                    if part.missing {
                        c.label_weak
                    } else {
                        part.color
                    },
                );
            }
            if captions && max_w > 12.0 {
                let color = if part.missing { c.label_weak } else { c.label };
                let g = elided(&painter, part.caption.clone(), small.clone(), color, max_w);
                painter.galley(pos2(text_x, cy - g.size().y / 2.0), g, color);
            }
            // Przerwa za częścią: długość pod spodem (klik = edycja).
            if let Some((g0, g1)) = slot.gap {
                let editing = state.gap_editor.as_ref().is_some_and(|e| e.id == part.id);
                if !editing && captions {
                    // Długość w „pigułce” – widać, że można ją kliknąć i zmienić kółkiem.
                    let text = self.duration_text(u64::from(part.gap_ms), sep);
                    let g = painter.layout_no_wrap(text, small.clone(), c.label);
                    let cx = rect.left() + (g0 + g1) / 2.0;
                    let pill = Rect::from_center_size(
                        pos2(cx, gap_row.center().y),
                        g.size() + vec2(2.0 * m.pad, 2.0),
                    );
                    let hovered = hovered_gap.is_some_and(|h| self.parts[h].id == part.id);
                    let fill = mix(c.background, c.label_weak, if hovered { 0.3 } else { 0.14 });
                    painter.rect_filled(pill, m.pill_corner, fill);
                    painter.galley(pill.center() - g.size() / 2.0, g, c.label);
                }
            }
            // Znacznik Start.
            if let Some(s) = self.start.filter(|s| s.item == part.id) {
                let x = x_of(slot, part.range.start, part.range.end, s.at) + rect.left();
                self.paint_start(&painter, r, x, &small);
            }
            // Kursor odtwarzania.
            if let Some((_, f)) = self.cursor.filter(|(id, _)| *id == part.id) {
                let x = x_of(slot, part.range.start, part.range.end, f) + rect.left();
                painter.vline(x, r.y_range(), Stroke::new(2.0, c.cursor));
            }
        }
        if let Some(index) = indicator {
            let x = match (
                index.checked_sub(1).and_then(|i| slots.get(i)),
                slots.get(index),
            ) {
                (Some(prev), _) => prev.gap.map_or(prev.x1 + 2.0, |(a, b)| (a + b) / 2.0),
                (None, Some(first)) => first.x0 + 2.0,
                (None, None) => 2.0,
            } + rect.left();
            painter.vline(x, band.y_range(), Stroke::new(3.0, c.drop_indicator));
        }

        self.gap_editor(ui, state, rect, slots, gap_row, events);
        self.context_menu(&response, state, events);
    }

    /// Pigułka „Start” w części `part` przy `x` (`None`, gdy się nie mieści).
    fn start_pill(
        &self,
        painter: &egui::Painter,
        part: Rect,
        x: f32,
        font: &FontId,
    ) -> Option<Rect> {
        let m = self.metrics;
        let g = painter.layout_no_wrap(
            self.i18n.tr("detail-start"),
            font.clone(),
            self.colors.start_marker_fg,
        );
        let size = g.size() + vec2(2.0 * m.pad, 2.0);
        if size.x > part.width() - 2.0 || size.y > part.height() - 2.0 {
            return None;
        }
        let left = x.clamp(part.left() + 1.0, part.right() - size.x - 1.0);
        Some(Rect::from_min_size(pos2(left, part.top() + 1.0), size))
    }

    fn paint_start(&self, painter: &egui::Painter, part: Rect, x: f32, font: &FontId) {
        let c = self.colors;
        let m = self.metrics;
        painter.vline(x, part.y_range(), Stroke::new(2.0, c.start_marker));
        let Some(pill) = self.start_pill(painter, part, x, font) else {
            return;
        };
        let g = painter.layout_no_wrap(
            self.i18n.tr("detail-start"),
            font.clone(),
            c.start_marker_fg,
        );
        painter.rect_filled(pill, m.pill_corner, c.start_marker);
        painter.galley(pill.min + vec2(m.pad, 1.0), g, c.start_marker_fg);
    }

    fn duration_text(&self, ms: u64, sep: char) -> String {
        match format_duration(ms, sep) {
            DurationText::Seconds(v) => self.i18n.tr_args("wf-seconds", &[("value", v.into())]),
            DurationText::Clock(v) => v,
        }
    }

    fn sep(&self) -> char {
        self.i18n.language().decimal_separator()
    }

    fn gap_editor(
        &self,
        ui: &mut Ui,
        state: &mut LineState,
        rect: Rect,
        slots: &[PartSlot],
        gap_row: Rect,
        events: &mut Vec<LineEvent>,
    ) {
        let Some(ed) = state.gap_editor.as_mut() else {
            return;
        };
        let Some((g0, g1)) = self
            .parts
            .iter()
            .position(|p| p.id == ed.id)
            .and_then(|i| slots[i].gap)
        else {
            state.gap_editor = None;
            return;
        };
        let cx = rect.left() + (g0 + g1) / 2.0;
        let edit_rect = Rect::from_center_size(
            pos2(cx, gap_row.center().y),
            vec2(EDIT_WIDTH, gap_row.height()),
        );
        let id = ui.scope_id().with("tp-detail-gap-edit");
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
        // Strzałki ↑/↓ w polu: ±0,1 s od razu (jeden krok Ctrl+Z na naciśnięcie).
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        if (up || down) && out.response.has_focus() {
            // Od wpisanej wartości, jeśli poprawna (do 30 s); inaczej od bieżącej przerwy
            // części – także dłuższej niż 30 s, której strzałka nie psuje (D1).
            let current = self.parts.iter().find(|p| p.id == ed.id).map(|p| p.gap_ms);
            let base = parse_gap(&ed.text)
                .or(current)
                .or_else(|| parse_gap(&ed.initial))
                .unwrap_or(0);
            let ms = step_gap(base, if up { 1 } else { -1 });
            ed.text = format_edit_value(u64::from(ms), self.sep());
            ed.initial = ed.text.clone();
            ed.invalid = false;
            if self
                .parts
                .iter()
                .find(|p| p.id == ed.id)
                .is_some_and(|p| p.gap_ms != ms)
            {
                events.push(LineEvent::SetGap { id: ed.id, ms });
            }
            return;
        }
        if ed.invalid {
            out.response
                .show_tooltip_text(self.i18n.tr("detail-gap-invalid"));
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if escape {
            state.gap_editor = None;
            return;
        }
        if !out.response.lost_focus() {
            return;
        }
        if ed.text.trim() == ed.initial.trim() {
            state.gap_editor = None;
            return;
        }
        match parse_gap(&ed.text) {
            Some(ms) => {
                events.push(LineEvent::SetGap { id: ed.id, ms });
                state.gap_editor = None;
            }
            None if enter => {
                ed.invalid = true;
                out.response.request_focus();
            }
            None => state.gap_editor = None,
        }
    }

    fn context_menu(
        &self,
        response: &egui::Response,
        state: &mut LineState,
        events: &mut Vec<LineEvent>,
    ) {
        let Some(id) = state
            .menu
            .filter(|id| self.parts.iter().any(|p| p.id == *id))
        else {
            state.menu = None;
            return;
        };
        let i18n = self.i18n;
        let has_start = self.start.is_some();
        let open = response.context_menu(|ui| {
            if ui.button(i18n.tr("detail-menu-remove-part")).clicked() {
                events.push(LineEvent::Remove(id));
            }
            if ui
                .add_enabled(
                    has_start,
                    egui::Button::new(i18n.tr("detail-menu-clear-start")),
                )
                .clicked()
            {
                events.push(LineEvent::ClearStart);
            }
        });
        if open.is_none() {
            state.menu = None;
        }
    }
}

/// Tekst w jednym wierszu, skracany „…” do `max_w`.
fn elided(
    painter: &egui::Painter,
    text: String,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text, TextFormat::simple(font, color));
    job.wrap.max_width = max_w;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

/// Tekst zawijany do `max_w`.
fn wrapped(
    painter: &egui::Painter,
    text: String,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text, TextFormat::simple(font, color));
    job.wrap.max_width = max_w;
    painter.layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn przerwa_krokami_po_0_1_s_w_zakresie_0_30_s() {
        assert_eq!(step_gap(600, 1), 700);
        assert_eq!(step_gap(600, -1), 500);
        assert_eq!(step_gap(50, -1), 0);
        assert_eq!(step_gap(0, -3), 0);
        assert_eq!(step_gap(29_950, 1), GAP_EDIT_MAX_MS);
        assert_eq!(step_gap(GAP_EDIT_MAX_MS, 1), GAP_EDIT_MAX_MS);
    }

    #[test]
    fn wpisana_przerwa() {
        assert_eq!(parse_gap("1,5"), Some(1500));
        assert_eq!(parse_gap("0"), Some(0));
        assert_eq!(parse_gap("30"), Some(30_000));
        assert_eq!(parse_gap("30,1"), None);
        assert_eq!(parse_gap("abc"), None);
    }

    /// D1: przerwa dłuższa niż 30 s (zaznaczona pauza, import) – krok w górę jej nie
    /// zmienia (ani nie skraca do 30 s), krok w dół skraca o 0,1 s od bieżącej wartości.
    #[test]
    fn przerwa_ponad_30_s_nie_jest_psuta_krokiem() {
        assert_eq!(step_gap(45_000, 1), 45_000);
        assert_eq!(step_gap(45_000, 5), 45_000);
        assert_eq!(step_gap(45_000, -1), 44_900);
        assert_eq!(step_gap(30_050, 1), 30_050);
        assert_eq!(step_gap(30_050, -1), 29_950);
        assert_eq!(step_gap(600_000, -1), 599_900);
    }

    fn wheel(unit: egui::MouseWheelUnit, y: f32) -> egui::Event {
        egui::Event::MouseWheel {
            unit,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Ząbek kółka = jeden krok; touchpad (punkty) zbiera ruch do pełnego kroku, więc
    /// gest w wielu klatkach nie daje kroku w każdej klatce.
    #[test]
    fn kolko_i_touchpad_krokami() {
        use egui::MouseWheelUnit::{Line, Point};
        let mut acc = 0.0;
        assert_eq!(wheel_steps(&[wheel(Line, 1.0)], &mut acc), 1);
        assert_eq!(wheel_steps(&[wheel(Line, -3.0)], &mut acc), -1);
        assert_eq!(wheel_steps(&[egui::Event::PointerGone], &mut acc), 0);
        let mut steps = 0;
        for _ in 0..10 {
            steps += wheel_steps(&[wheel(Point, 6.0)], &mut acc);
        }
        assert_eq!(steps, 1, "60 punktów to jeden krok");
        assert!((acc - 20.0).abs() < 1e-3, "{acc}");
        assert_eq!(wheel_steps(&[wheel(Point, -30.0)], &mut acc), 0);
        assert_eq!(wheel_steps(&[wheel(Point, -40.0)], &mut acc), -1);
    }

    /// D1 w prawdziwym polu edycji: przerwa 45 s, strzałka ↑ jej nie zmienia (wcześniej
    /// 0,1 s), strzałka ↓ daje 44,9 s.
    #[test]
    fn strzalki_w_polu_przy_przerwie_ponad_30_s() {
        let theme = crate::theme::Theme::base();
        let i18n = I18n::new(tp_i18n::Language::Pl);
        let id = DetailItemId(7);
        let mut gap_ms = 45_000;
        let mut state = LineState::new();
        state.gap_editor = Some(GapEditor {
            id,
            text: "45".into(),
            initial: "45".into(),
            invalid: false,
            just_opened: true,
        });
        let ctx = egui::Context::default();
        let frame = |key: Option<Key>, gap_ms: u32, state: &mut LineState| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 260.0))),
                ..Default::default()
            };
            if let Some(key) = key {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut events = Vec::new();
            let mut out = ctx.run_ui(input, |ui| {
                let part = |id, gap_ms| LinePart {
                    id,
                    caption: "nagranie · część · 2,0 s".into(),
                    range: FrameRange {
                        start: 0,
                        end: 96_000,
                    },
                    len_ms: 2_000,
                    gap_ms,
                    color: theme.waveform.sound,
                    missing: false,
                    note: None,
                    data: None,
                };
                // Przerwa jest widoczna (i edytowalna) między częściami.
                let parts = [part(id, gap_ms), part(DetailItemId(8), 0)];
                events = DetailLineView {
                    parts: &parts,
                    title: "Linia".into(),
                    start: None,
                    cursor: None,
                    focused: true,
                    can_save: false,
                    colors: &theme.waveform,
                    metrics: theme.metrics,
                    i18n: &i18n,
                }
                .show(ui, state);
            });
            out.textures_delta.clear();
            events
        };
        assert!(frame(None, gap_ms, &mut state).is_empty());
        assert!(frame(None, gap_ms, &mut state).is_empty());
        let ev = frame(Some(Key::ArrowUp), gap_ms, &mut state);
        assert!(
            !ev.iter().any(|e| matches!(e, LineEvent::SetGap { .. })),
            "↑ zmienił przerwę 45 s: {ev:?}"
        );
        let ed = state.gap_editor.as_ref().expect("pole otwarte");
        assert_eq!(parse_duration_input(&ed.text).ok(), Some(45_000));
        let ev = frame(Some(Key::ArrowDown), gap_ms, &mut state);
        assert!(
            ev.contains(&LineEvent::SetGap { id, ms: 44_900 }),
            "↓: {ev:?}"
        );
        gap_ms = 44_900;
        let ev = frame(Some(Key::ArrowUp), gap_ms, &mut state);
        assert!(
            !ev.iter().any(|e| matches!(e, LineEvent::SetGap { .. })),
            "↑ zmienił przerwę 44,9 s: {ev:?}"
        );
    }
}
