//! Pasek znaczników nad widmem (od 1.1). W 1.0 znaczniki z opisami żyły w linii
//! szczegółowej jednego fragmentu; linia przyjmuje teraz wiele części z różnych nagrań,
//! więc opisy znaczników pokazuje wąski pasek tuż nad widmem (nad linijką czasu), w tym
//! samym przybliżeniu co widmo. Zachowanie jak wcześniej:
//!
//! - dwuklik na pustym miejscu = nowy znacznik (od razu pole opisu),
//! - klik w znacznik = przejście do niego, przeciągnięcie = przesunięcie,
//! - PPM na znaczniku = menu: zmień opis, kolor (z motywu), przejdź, usuń.
//!
//! Widget niczego nie zapisuje: zwraca [`MarkerEvent`]y; wywołujący zamienia je na komendy
//! (`markers::*_command`) i wykonuje przez `store.execute` (cofanie i ponawianie).

use eframe::egui::{
    self, pos2, vec2, CursorIcon, Key, Rect, Response, Sense, Shape, Stroke, TextStyle, Ui,
    UiBuilder,
};
use tp_i18n::I18n;
use tp_store::{Marker, MarkerId};

use super::anchor::FragmentScale;
use super::markers::{
    self, clean_label, color_to_rgb, hit_test_marker, layout_marker_labels, markers_in,
    rgb_to_color, MarkerLabelRequest, MarkerLabelSlot,
};
use crate::theme::{Metrics, WaveformColors};
use crate::waveform::TimeView;

/// Odległość (px) od kreski, w której klik/przeciągnięcie trafia znacznik.
const MARKER_SLOP: f32 = 5.0;
/// Szerokość pola opisu znacznika.
const EDIT_WIDTH: f32 = 180.0;
const SWATCH: f32 = 18.0;

/// Co zrobił użytkownik na pasku znaczników. Wywołujący wykonuje zdarzenia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkerEvent {
    /// Przejdź do ramki źródła (`Player::seek_source`).
    Seek {
        frame: u64,
    },
    /// Nowy znacznik (opis domyślny; potem [`MarkerStripState::edit_label`] dla nowego id).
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

/// Stan paska trzymany między klatkami (jeden na okno).
#[derive(Default)]
pub struct MarkerStripState {
    drag: Option<Drag>,
    editor: Option<LabelEditor>,
    /// Znacznik, na którym otwarto menu kontekstowe.
    menu: Option<MarkerId>,
}

impl MarkerStripState {
    pub fn new() -> Self {
        Self::default()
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

/// Pasek znaczników w widocznym zakresie widma. Tworzony co klatkę.
pub struct MarkerStrip<'a> {
    pub colors: &'a WaveformColors,
    pub metrics: Metrics,
    pub i18n: &'a I18n,
    pub markers: &'a [Marker],
    /// Widok widma (ten sam zakres i szerokość co przebieg).
    pub view: &'a TimeView,
}

impl MarkerStrip<'_> {
    pub fn show(self, ui: &mut Ui, state: &mut MarkerStripState) -> Vec<MarkerEvent> {
        let mut events = Vec::new();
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
        let m = self.metrics;
        let width = ui.available_width().max(50.0);
        let (rect, response) =
            ui.allocate_exact_size(vec2(width, m.caption_height), Sense::click_and_drag());
        let v = self.view;
        let scale = FragmentScale::new(
            v.start().max(0.0) as u64,
            v.end().ceil() as u64,
            rect.left(),
            rect.width(),
        );

        // Znaczniki w widoku z położeniem (przeciągany – w nowym miejscu).
        let shown: Vec<(&Marker, u64)> = markers_in(self.markers, scale.start, scale.end)
            .into_iter()
            .map(|mk| {
                let at = match &state.drag {
                    Some(d) if d.id == mk.id => d.frame,
                    _ => mk.at,
                };
                (mk, at)
            })
            .collect();
        let positions: Vec<(MarkerId, f32)> = shown
            .iter()
            .map(|&(mk, at)| (mk.id, scale.frame_to_x(at)))
            .collect();
        let font = TextStyle::Small.resolve(ui.style());
        let galleys: Vec<_> = shown
            .iter()
            .map(|(mk, _)| {
                ui.painter().layout_no_wrap(
                    mk.label.clone(),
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
                width: galleys[i].size().x + 2.0 * m.pad,
            })
            .collect();
        let slots = layout_marker_labels(&requests, rect.left(), rect.right(), 1, m.gap);
        let slot_rect = |s: &MarkerLabelSlot| {
            Rect::from_min_max(
                pos2(s.x0, rect.top() + 1.0),
                pos2(s.x1, rect.bottom() - 1.0),
            )
        };
        let hit_at = |p: egui::Pos2| -> Option<MarkerId> {
            if let Some(s) = slots.iter().find(|s| slot_rect(s).contains(p)) {
                return Some(s.id);
            }
            hit_test_marker(&positions, p.x, MARKER_SLOP)
        };

        // Mysz.
        let hover = response.hover_pos().and_then(hit_at);
        if response.drag_started() {
            state.drag = ui
                .input(|i| i.pointer.press_origin())
                .and_then(hit_at)
                .and_then(|id| self.markers.iter().find(|mk| mk.id == id))
                .map(|mk| Drag {
                    id: mk.id,
                    frame: mk.at,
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
                events.push(MarkerEvent::MoveMarker {
                    id: d.id,
                    frame: d.frame,
                });
            }
        } else if response.double_clicked() {
            if let Some(p) = response
                .interact_pointer_pos()
                .filter(|p| hit_at(*p).is_none())
            {
                events.push(MarkerEvent::AddMarker {
                    frame: scale.x_to_frame(p.x),
                });
            }
        } else if response.clicked() && state.editor.is_none() {
            let target = response
                .interact_pointer_pos()
                .and_then(hit_at)
                .and_then(|id| self.markers.iter().find(|mk| mk.id == id));
            if let Some(mk) = target {
                events.push(MarkerEvent::Seek { frame: mk.at });
            }
        }
        if response.secondary_clicked() {
            state.menu = response.interact_pointer_pos().and_then(hit_at);
        }
        let response = if let Some(id) = hover.filter(|_| state.drag.is_none()) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            let label = self
                .markers
                .iter()
                .find(|mk| mk.id == id)
                .map(|mk| mk.label.clone())
                .unwrap_or_default();
            response.on_hover_text_at_pointer(format!(
                "{label}\n{}",
                self.i18n.tr("detail-hint-marker")
            ))
        } else if state.drag.is_none() {
            response.on_hover_text(self.i18n.tr("mk-hint-add"))
        } else {
            response
        };

        // Rysowanie.
        let painter = ui.painter_at(rect);
        let c = self.colors;
        painter.rect_filled(rect, 0.0, c.background);
        let dragged = state.drag.as_ref().map(|d| d.id);
        for (i, &(mk, _)) in shown.iter().enumerate() {
            let x = positions[i].1;
            let active =
                dragged == Some(mk.id) || hover == Some(mk.id) || state.menu == Some(mk.id);
            let color = if active {
                c.marker_active
            } else {
                mk.color.map(rgb_to_color).unwrap_or(c.marker)
            };
            let b = rect.bottom();
            painter.add(Shape::convex_polygon(
                vec![pos2(x - 5.0, b - 7.0), pos2(x + 5.0, b - 7.0), pos2(x, b)],
                color,
                Stroke::NONE,
            ));
            if let Some(s) = slots.iter().find(|s| s.id == mk.id) {
                let r = slot_rect(s);
                painter.rect_filled(r, m.corner, c.marker_label_bg);
                painter.rect_stroke(
                    r,
                    m.corner,
                    Stroke::new(1.0, color),
                    egui::StrokeKind::Inside,
                );
                let g = &galleys[i];
                painter.galley(
                    pos2(r.left() + m.pad, r.center().y - g.size().y / 2.0),
                    g.clone(),
                    c.marker_label_fg,
                );
            }
        }

        self.label_editor(ui, state, &scale, rect, &mut events);
        self.context_menu(&response, state, &mut events);
        events
    }

    fn label_editor(
        &self,
        ui: &mut Ui,
        state: &mut MarkerStripState,
        scale: &FragmentScale,
        rect: Rect,
        events: &mut Vec<MarkerEvent>,
    ) {
        let Some(ed) = state.editor.as_mut() else {
            return;
        };
        let Some(marker) = self.markers.iter().find(|mk| mk.id == ed.id) else {
            state.editor = None;
            return;
        };
        let width = EDIT_WIDTH.min(rect.width());
        let x0 = scale
            .frame_to_x(marker.at)
            .min(rect.right() - width)
            .max(rect.left());
        let edit_rect = Rect::from_min_size(pos2(x0, rect.top()), vec2(width, rect.height()));
        let id = ui.scope_id().with("tp-marker-label-edit");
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
        if ed.text.trim() == ed.initial.trim() {
            state.editor = None;
            return;
        }
        match clean_label(&ed.text) {
            Some(label) => {
                events.push(MarkerEvent::EditMarker {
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
        state: &mut MarkerStripState,
        events: &mut Vec<MarkerEvent>,
    ) {
        let Some(marker) = state
            .menu
            .and_then(|id| self.markers.iter().find(|mk| mk.id == id))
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
            ui.horizontal_wrapped(|ui| {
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
                    events.push(MarkerEvent::EditMarker {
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
                        events.push(MarkerEvent::EditMarker {
                            id: marker.id,
                            label: marker.label.clone(),
                            color: Some(rgb),
                        });
                    }
                }
            });
            ui.separator();
            if ui.button(i18n.tr("detail-menu-seek")).clicked() {
                events.push(MarkerEvent::Seek { frame: marker.at });
            }
            if ui.button(i18n.tr("detail-menu-delete")).clicked() {
                events.push(MarkerEvent::RemoveMarker { id: marker.id });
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
