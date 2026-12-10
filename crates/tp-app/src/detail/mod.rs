//! Linia szczegółowa (PLAN.md §2 p. 5, §5): jeden fragment (dźwięk albo pauza) na całą
//! szerokość, ze znacznikami i ich opisami.
//!
//! - klik = nowy znacznik (od razu pole opisu), klik w znacznik = przejście do niego,
//! - przeciągnięcie znacznika = przesunięcie (w obrębie fragmentu),
//! - PPM na znaczniku = menu: zmień opis, kolor (z motywu), przejdź, usuń.
//!
//! Podział:
//! - [`anchor`]: który fragment (kotwica czasu, zapis w `session_state.detail`), skala,
//! - [`markers`]: komendy znaczników, opisy, kolory, etykiety, trafianie kliknięciem,
//! - ten moduł: rysowanie i obsługa myszy w egui.
//!
//! Widget niczego nie zapisuje: zwraca [`DetailEvent`]y; wywołujący zamienia je na komendy
//! (`markers::*_command`) i wykonuje przez `store.execute` (cofanie i ponawianie).

pub mod anchor;
pub mod markers;

use eframe::egui::{
    self, pos2, vec2, Align, CursorIcon, Key, Layout, Rect, Response, Sense, Shape, Stroke,
    TextStyle, Ui, UiBuilder,
};
use tp_i18n::I18n;
use tp_store::{Marker, MarkerId};

use crate::theme::WaveformColors;
use crate::waveform::labels::{format_duration, DurationText};
use crate::waveform::{
    hatch, paint_peaks, ColumnCache, DisplaySegment, SegmentState, WaveformData,
};
pub use anchor::{DetailAnchor, FragmentScale};
use markers::{
    clean_label, color_to_rgb, hit_test_marker, layout_marker_labels, markers_in, rgb_to_color,
    MarkerLabelRequest, MarkerLabelSlot,
};

/// Wysokość wiersza etykiet znaczników.
const LABEL_ROW: f32 = 18.0;
/// Liczba wierszy etykiet nad przebiegiem.
const LABEL_ROWS: usize = 2;
const LABEL_PAD: f32 = 4.0;
const LABEL_GAP: f32 = 4.0;
/// Odległość (px) od kreski, w której klik/przeciągnięcie trafia znacznik.
const MARKER_SLOP: f32 = 5.0;
const MIN_WAVE_HEIGHT: f32 = 48.0;
/// Szerokość pola opisu znacznika.
const EDIT_WIDTH: f32 = 180.0;
const SWATCH: f32 = 18.0;

/// Co zrobił użytkownik w linii szczegółowej. Wywołujący wykonuje zdarzenia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailEvent {
    /// Przejdź do ramki źródła (`Player::seek_source`).
    Seek {
        frame: u64,
    },
    /// Nowy znacznik (opis domyślny; potem [`DetailState::edit_label`] dla nowego id).
    AddMarker {
        frame: u64,
    },
    /// Przesunięcie znacznika ([`markers::move_marker_command`]).
    MoveMarker {
        id: MarkerId,
        frame: u64,
    },
    /// Nowy opis i kolor ([`markers::edit_marker_command`]).
    EditMarker {
        id: MarkerId,
        label: String,
        color: Option<u32>,
    },
    RemoveMarker {
        id: MarkerId,
    },
}

struct Drag {
    id: MarkerId,
    frame: u64,
}

struct LabelEditor {
    id: MarkerId,
    text: String,
    initial: String,
    invalid: bool,
    just_opened: bool,
}

/// Stan linii szczegółowej trzymany między klatkami (jeden na okno).
#[derive(Default)]
pub struct DetailState {
    anchor: Option<DetailAnchor>,
    drag: Option<Drag>,
    editor: Option<LabelEditor>,
    /// Znacznik, na którym otwarto menu kontekstowe.
    menu: Option<MarkerId>,
    /// Klik, który zamknął pole opisu, nie dodaje nowego znacznika.
    swallow_click: bool,
    cache: Option<ColumnCache>,
}

impl DetailState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pokazuje fragment zawierający kotwicę (dwuklik / menu widma, przywrócenie sesji).
    pub fn open(&mut self, anchor: DetailAnchor) {
        if self.anchor != Some(anchor) {
            self.cancel();
        }
        self.anchor = Some(anchor);
    }

    pub fn close(&mut self) {
        self.cancel();
        self.anchor = None;
    }

    pub fn anchor(&self) -> Option<DetailAnchor> {
        self.anchor
    }

    /// Przerywa przeciąganie, edycję opisu i menu (np. po zmianie pliku).
    pub fn cancel(&mut self) {
        self.drag = None;
        self.editor = None;
        self.menu = None;
    }

    /// Otwiera pole opisu znacznika (np. zaraz po jego utworzeniu).
    pub fn edit_label(&mut self, id: MarkerId, label: &str) {
        self.menu = None;
        self.editor = Some(LabelEditor {
            id,
            text: label.to_owned(),
            initial: label.to_owned(),
            invalid: false,
            just_opened: true,
        });
    }

    /// Trwa wpisywanie opisu.
    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }
}

/// Wynik jednej klatki.
pub struct DetailOutput {
    pub events: Vec<DetailEvent>,
    /// Pokazywany odcinek (do obramowania na widmie: `Waveform::highlight`).
    pub fragment: Option<DisplaySegment>,
}

/// Widget linii szczegółowej. Tworzony co klatkę.
pub struct DetailLine<'a> {
    data: &'a WaveformData,
    colors: &'a WaveformColors,
    i18n: &'a I18n,
    markers: &'a [Marker],
    cursor: Option<u64>,
}

impl<'a> DetailLine<'a> {
    pub fn new(data: &'a WaveformData, colors: &'a WaveformColors, i18n: &'a I18n) -> Self {
        Self {
            data,
            colors,
            i18n,
            markers: &[],
            cursor: None,
        }
    }

    /// Wszystkie znaczniki pozycji (widget wybiera te z fragmentu).
    pub fn markers(mut self, markers: &'a [Marker]) -> Self {
        self.markers = markers;
        self
    }

    /// Kursor odtwarzania (ramka źródła) – ten sam co na widmie.
    pub fn cursor(mut self, frame: Option<u64>) -> Self {
        self.cursor = frame;
        self
    }

    /// Fragment pokazywany w linii (bez rysowania) – np. do obramowania na widmie.
    pub fn fragment(data: &WaveformData, state: &DetailState) -> Option<DisplaySegment> {
        state
            .anchor
            .and_then(|a| a.resolve(data.segments()))
            .map(|(_, s)| s)
    }

    pub fn show(self, ui: &mut Ui, state: &mut DetailState) -> DetailOutput {
        let mut events = Vec::new();
        let resolved = state.anchor.and_then(|a| a.resolve(self.data.segments()));
        let Some((index, seg)) = resolved else {
            state.cancel();
            ui.label(self.i18n.tr("detail-empty"));
            return DetailOutput {
                events,
                fragment: None,
            };
        };
        // Znaczniki usunięte (cofnięcie) – zamknij to, co ich dotyczyło.
        let exists = |id: MarkerId| self.markers.iter().any(|m| m.id == id);
        if state.drag.as_ref().is_some_and(|d| !exists(d.id)) {
            state.drag = None;
        }
        if state.editor.as_ref().is_some_and(|e| !exists(e.id)) {
            state.editor = None;
        }
        if state.menu.is_some_and(|id| !exists(id)) {
            state.menu = None;
        }

        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(self.title(index, &seg));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button(self.i18n.tr("detail-close")).clicked();
            });
        });
        if close {
            state.close();
            return DetailOutput {
                events,
                fragment: None,
            };
        }

        let width = ui.available_width().max(50.0);
        let height = ui
            .available_height()
            .max(LABEL_ROW * LABEL_ROWS as f32 + MIN_WAVE_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        let labels_rect =
            Rect::from_min_size(rect.min, vec2(rect.width(), LABEL_ROW * LABEL_ROWS as f32));
        let wave = Rect::from_min_max(pos2(rect.left(), labels_rect.bottom()), rect.max);
        let scale = FragmentScale::new(seg.source.start, seg.source.end, rect.left(), rect.width());

        // Znaczniki fragmentu z położeniem (przeciągany – w nowym miejscu).
        let shown: Vec<(&Marker, u64)> = markers_in(self.markers, seg.source.start, seg.source.end)
            .into_iter()
            .map(|m| {
                let at = match &state.drag {
                    Some(d) if d.id == m.id => d.frame,
                    _ => m.at,
                };
                (m, at)
            })
            .collect();
        let positions: Vec<(MarkerId, f32)> = shown
            .iter()
            .map(|&(m, at)| (m.id, scale.frame_to_x(at)))
            .collect();

        // Etykiety.
        let font = TextStyle::Small.resolve(ui.style());
        let galleys: Vec<_> = shown
            .iter()
            .map(|(m, _)| {
                ui.painter().layout_no_wrap(
                    m.label.clone(),
                    font.clone(),
                    self.colors.marker_label_fg,
                )
            })
            .collect();
        let mut order: Vec<usize> = (0..shown.len()).collect();
        order.sort_by(|&a, &b| positions[a].1.total_cmp(&positions[b].1));
        let requests: Vec<MarkerLabelRequest> = order
            .iter()
            .map(|&i| MarkerLabelRequest {
                id: positions[i].0,
                x: positions[i].1,
                width: galleys[i].size().x + 2.0 * LABEL_PAD,
            })
            .collect();
        let slots =
            layout_marker_labels(&requests, rect.left(), rect.right(), LABEL_ROWS, LABEL_GAP);
        let slot_rect = |s: &MarkerLabelSlot| {
            let top = labels_rect.top() + s.row as f32 * LABEL_ROW;
            Rect::from_min_max(pos2(s.x0, top + 1.0), pos2(s.x1, top + LABEL_ROW - 1.0))
        };
        let hit_at = |p: egui::Pos2| -> Option<MarkerId> {
            if labels_rect.contains(p) {
                if let Some(s) = slots.iter().find(|s| slot_rect(s).contains(p)) {
                    return Some(s.id);
                }
            }
            hit_test_marker(&positions, p.x, MARKER_SLOP)
        };

        // Mysz.
        let hover = response.hover_pos().and_then(hit_at);
        if response.drag_started() {
            state.drag = response
                .interact_pointer_pos()
                .and_then(|_| ui.input(|i| i.pointer.press_origin()))
                .and_then(hit_at)
                .and_then(|id| self.markers.iter().find(|m| m.id == id))
                .map(|m| Drag {
                    id: m.id,
                    frame: m.at,
                });
            if state.drag.is_some() {
                state.editor = None;
            }
        }
        if let Some(d) = state.drag.as_mut() {
            if let Some(p) = response.interact_pointer_pos() {
                d.frame = scale.x_to_frame(p.x);
            }
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            if response.drag_stopped() || !response.dragged() {
                let d = state.drag.take().expect("sprawdzone wyżej");
                events.push(DetailEvent::MoveMarker {
                    id: d.id,
                    frame: d.frame,
                });
            }
        } else if response.clicked() && (state.swallow_click || state.editor.is_some()) {
            state.swallow_click = false;
        } else if response.clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                match hit_at(p).and_then(|id| self.markers.iter().find(|m| m.id == id)) {
                    Some(m) => events.push(DetailEvent::Seek { frame: m.at }),
                    None => events.push(DetailEvent::AddMarker {
                        frame: scale.x_to_frame(p.x),
                    }),
                }
            }
        }
        if !ui.input(|i| i.pointer.any_down()) && !response.clicked() {
            state.swallow_click = false;
        }
        if response.secondary_clicked() {
            state.menu = response.interact_pointer_pos().and_then(hit_at);
        }
        let response = if let Some(id) = hover.filter(|_| state.drag.is_none()) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            let label = self
                .markers
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.label.clone())
                .unwrap_or_default();
            response.on_hover_text_at_pointer(format!(
                "{label}\n{}",
                self.i18n.tr("detail-hint-marker")
            ))
        } else if state.drag.is_none() {
            response.on_hover_text(self.i18n.tr("detail-hint"))
        } else {
            response
        };

        // Rysowanie.
        let painter = ui.painter_at(rect);
        let c = self.colors;
        let ppp = ui.ctx().pixels_per_point();
        let band = match seg.state {
            SegmentState::Sound => c.background,
            SegmentState::Pause => c.pause_band,
            SegmentState::PauseModified => c.pause_modified_band,
            SegmentState::PauseSkipped => c.pause_skipped_band,
        };
        painter.rect_filled(wave, 0.0, band);
        if seg.state == SegmentState::PauseSkipped {
            hatch(&painter, wave, c.pause_skipped_hatch);
        }
        painter.hline(
            wave.x_range(),
            wave.center().y,
            Stroke::new(1.0 / ppp, c.axis),
        );
        paint_peaks(
            ppp,
            self.data,
            c,
            &mut state.cache,
            &painter,
            wave,
            (seg.source.start, seg.source.end),
        );
        let dragged = state.drag.as_ref().map(|d| d.id);
        for (i, &(m, _)) in shown.iter().enumerate() {
            let x = positions[i].1;
            let active = dragged == Some(m.id) || hover == Some(m.id) || state.menu == Some(m.id);
            let color = if active {
                c.marker_active
            } else {
                m.color.map(rgb_to_color).unwrap_or(c.marker)
            };
            painter.vline(
                x,
                wave.y_range(),
                Stroke::new(if active { 2.0 } else { 1.5 }, color),
            );
            let t = wave.top();
            painter.add(Shape::convex_polygon(
                vec![pos2(x - 5.0, t), pos2(x + 5.0, t), pos2(x, t + 7.0)],
                color,
                Stroke::NONE,
            ));
            if let Some(s) = slots.iter().find(|s| s.id == m.id) {
                let r = slot_rect(s);
                painter.rect_filled(r, 3.0, c.marker_label_bg);
                painter.rect_stroke(r, 3.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
                let g = &galleys[i];
                painter.galley(
                    pos2(r.left() + LABEL_PAD, r.center().y - g.size().y / 2.0),
                    g.clone(),
                    c.marker_label_fg,
                );
            }
        }
        if let Some(cur) = self.cursor.filter(|&f| scale.contains(f)) {
            painter.vline(
                scale.frame_to_x(cur),
                wave.y_range(),
                Stroke::new(2.0, c.cursor),
            );
        }

        self.label_editor(ui, state, &scale, labels_rect, &mut events);
        self.context_menu(&response, state, &mut events);

        DetailOutput {
            events,
            fragment: Some(seg),
        }
    }

    fn title(&self, index: usize, seg: &DisplaySegment) -> String {
        let kind = match seg.state {
            SegmentState::Sound => "detail-kind-sound",
            SegmentState::Pause | SegmentState::PauseModified => "detail-kind-pause",
            SegmentState::PauseSkipped => "detail-kind-pause-skipped",
        };
        let sep = self.i18n.language().decimal_separator();
        let length = match format_duration(seg.label_ms(), sep) {
            DurationText::Seconds(v) => self.i18n.tr_args("wf-seconds", &[("value", v.into())]),
            DurationText::Clock(v) => v,
        };
        self.i18n.tr_args(
            "detail-title",
            &[
                ("number", (index as i64 + 1).into()),
                ("kind", self.i18n.tr(kind).into()),
                ("length", length.into()),
            ],
        )
    }

    fn label_editor(
        &self,
        ui: &mut Ui,
        state: &mut DetailState,
        scale: &FragmentScale,
        labels_rect: Rect,
        events: &mut Vec<DetailEvent>,
    ) {
        let Some(ed) = state.editor.as_mut() else {
            return;
        };
        let Some(marker) = self.markers.iter().find(|m| m.id == ed.id) else {
            state.editor = None;
            return;
        };
        let width = EDIT_WIDTH.min(labels_rect.width());
        let x0 = scale
            .frame_to_x(marker.at)
            .min(labels_rect.right() - width)
            .max(labels_rect.left());
        let edit_rect = Rect::from_min_size(
            pos2(x0, labels_rect.top()),
            vec2(width, labels_rect.height()),
        );
        let id = ui.scope_id().with("tp-detail-label-edit");
        let mut te = egui::TextEdit::singleline(&mut ed.text)
            .id(id)
            .desired_width(width - 8.0)
            .char_limit(markers::MAX_MARKER_LABEL_CHARS);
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
                .show_tooltip_text(self.i18n.tr("detail-label-empty"));
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if escape {
            state.editor = None;
            return;
        }
        if !out.response.lost_focus() {
            return;
        }
        state.swallow_click = !enter && ui.input(|i| i.pointer.any_down());
        let Some(ed) = state.editor.as_mut() else {
            return;
        };
        if ed.text.trim() == ed.initial.trim() {
            state.editor = None;
            return;
        }
        match clean_label(&ed.text) {
            Some(label) => {
                events.push(DetailEvent::EditMarker {
                    id: marker.id,
                    label,
                    color: marker.color,
                });
                state.editor = None;
            }
            None if enter => {
                ed.invalid = true;
                out.response.request_focus();
            }
            // Klik obok przy pustym opisie – bez zmian.
            None => state.editor = None,
        }
    }

    fn context_menu(
        &self,
        response: &Response,
        state: &mut DetailState,
        events: &mut Vec<DetailEvent>,
    ) {
        let Some(marker) = state
            .menu
            .and_then(|id| self.markers.iter().find(|m| m.id == id))
        else {
            return;
        };
        let i18n = self.i18n;
        let c = self.colors;
        let mut edit = false;
        let open = response.context_menu(|ui| {
            ui.label(egui::RichText::new(&marker.label).strong());
            ui.separator();
            if ui.button(i18n.tr("detail-menu-edit-label")).clicked() {
                edit = true;
            }
            ui.label(i18n.tr("detail-menu-color"));
            ui.horizontal(|ui| {
                let swatch = |ui: &mut Ui, color: egui::Color32, selected: bool, tip: String| {
                    let stroke = if selected {
                        Stroke::new(2.0, ui.visuals().strong_text_color())
                    } else {
                        Stroke::NONE
                    };
                    ui.add(
                        egui::Button::new("")
                            .fill(color)
                            .stroke(stroke)
                            .min_size(vec2(SWATCH, SWATCH)),
                    )
                    .on_hover_text(tip)
                    .clicked()
                };
                if swatch(
                    ui,
                    c.marker,
                    marker.color.is_none(),
                    i18n.tr("detail-color-default"),
                ) && marker.color.is_some()
                {
                    events.push(DetailEvent::EditMarker {
                        id: marker.id,
                        label: marker.label.clone(),
                        color: None,
                    });
                }
                for &col in &c.marker_palette {
                    let rgb = color_to_rgb(col);
                    if swatch(
                        ui,
                        col,
                        marker.color == Some(rgb),
                        i18n.tr("detail-color-pick"),
                    ) && marker.color != Some(rgb)
                    {
                        events.push(DetailEvent::EditMarker {
                            id: marker.id,
                            label: marker.label.clone(),
                            color: Some(rgb),
                        });
                    }
                }
            });
            ui.separator();
            if ui.button(i18n.tr("detail-menu-seek")).clicked() {
                events.push(DetailEvent::Seek { frame: marker.at });
            }
            if ui.button(i18n.tr("detail-menu-delete")).clicked() {
                events.push(DetailEvent::RemoveMarker { id: marker.id });
            }
        });
        if edit {
            let label = marker.label.clone();
            state.edit_label(marker.id, &label);
        } else if open.is_none() {
            state.menu = None;
        }
    }
}
