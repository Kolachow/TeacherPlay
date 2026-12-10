//! Panel „Zapisane fragmenty” (PLAN.md §13): nazwane kopie linii szczegółowej otwartej
//! playlisty. Przycisk „Zapisz” zapisuje bieżącą linię, dwuklik wczytuje listę do linii,
//! menu: zmień nazwę (też F2), zastąp bieżącymi fragmentami, w górę/w dół, usuń; kolejność
//! także przeciąganiem. Każda zmiana to jedna komenda (`Command::detail_list_*`).
//!
//! W układzie „Lekcja” (`editable = false`) można zaznaczać, odtwarzać i wczytywać listy,
//! ale nie można ich zmieniać.
//!
//! Widget niczego nie zapisuje – zwraca [`DetailListsEvent`]y. Kolory z `Visuals` motywu.

use eframe::egui::{self, pos2, vec2, Rect, Sense, Stroke, TextStyle, Ui};
use tp_i18n::I18n;
use tp_store::{DetailListId, DetailListRecord};

use crate::detail::layout::move_index;
use crate::layout_view::{panel_header, HeaderAction};
use crate::theme::Metrics;

/// Wiersz panelu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailListRow {
    pub id: DetailListId,
    pub name: String,
    /// Liczba części na liście.
    pub parts: usize,
}

impl DetailListRow {
    pub fn of(r: &DetailListRecord) -> Self {
        Self {
            id: r.id,
            name: r.name.clone(),
            parts: r.line.len(),
        }
    }
}

/// Co zrobił użytkownik w panelu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailListsEvent {
    /// „Zapisz”: bieżąca linia jako nowa lista (nazwa domyślna „Fragmenty N”).
    Save,
    /// Klik: zaznacz wiersz (F2 i Delete działają na nim).
    Select(DetailListId),
    /// Dwuklik albo menu „Wczytaj”: lista zastępuje linię szczegółową.
    Load(DetailListId),
    /// Menu „Odtwórz”: wczytaj i odtwórz od początku.
    Play(DetailListId),
    /// Menu albo F2: okno zmiany nazwy.
    Rename(DetailListId),
    /// „Zastąp bieżącymi fragmentami”.
    Replace(DetailListId),
    Remove(DetailListId),
    /// Nowe miejsce (indeks po wyjęciu listy, jak `Command::detail_list_move`).
    Move {
        id: DetailListId,
        index: usize,
    },
}

/// Panel „Zapisane fragmenty”.
pub struct DetailListsPanel<'a> {
    pub rows: &'a [DetailListRow],
    pub selected: Option<DetailListId>,
    /// Linia szczegółowa nie jest pusta (włącza „Zapisz” i „Zastąp…”).
    pub can_save: bool,
    /// Zmiany list dozwolone (nie w „Lekcji”).
    pub editable: bool,
    pub busy: bool,
    pub metrics: Metrics,
    pub i18n: &'a I18n,
}

impl DetailListsPanel<'_> {
    pub fn show(&self, ui: &mut Ui) -> Vec<DetailListsEvent> {
        let i18n = self.i18n;
        let mut events = Vec::new();
        let save = HeaderAction {
            label: i18n.tr("dl-save"),
            tip: i18n.tr("dl-save-tip"),
            enabled: self.editable && self.can_save && !self.busy,
        };
        let actions = if self.editable {
            vec![save]
        } else {
            Vec::new()
        };
        if panel_header(ui, &i18n.tr("dl-title"), &actions).is_some() {
            events.push(DetailListsEvent::Save);
        }
        ui.separator();
        let drag_id = ui.scope_id().with("tp-detail-lists-drag");
        egui::ScrollArea::vertical()
            .id_salt("tp-detail-lists-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.rows.is_empty() {
                    ui.add(
                        egui::Label::new(egui::RichText::new(i18n.tr("dl-empty")).weak()).wrap(),
                    );
                }
                let mut rects = Vec::with_capacity(self.rows.len());
                for (index, row) in self.rows.iter().enumerate() {
                    rects.push(self.row(ui, index, row, drag_id, &mut events));
                }
                self.drop_target(ui, drag_id, &rects, &mut events);
            });
        events
    }

    fn row(
        &self,
        ui: &mut Ui,
        index: usize,
        row: &DetailListRow,
        drag_id: egui::Id,
        events: &mut Vec<DetailListsEvent>,
    ) -> Rect {
        let i18n = self.i18n;
        let m = self.metrics;
        let selected = self.selected == Some(row.id);
        let height = ui.text_style_height(&TextStyle::Body) + 2.0 * m.pad;
        let sense = if self.editable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
        if ui.is_rect_visible(rect) {
            let font = TextStyle::Body.resolve(ui.style());
            let visuals = ui.visuals();
            if selected {
                ui.painter()
                    .rect_filled(rect, m.corner, visuals.selection.bg_fill);
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect, m.corner, visuals.widgets.hovered.weak_bg_fill);
            }
            let color = if selected {
                visuals.selection.stroke.color
            } else {
                visuals.text_color()
            };
            let weak = if selected {
                color
            } else {
                visuals.weak_text_color()
            };
            let count = ui
                .painter()
                .layout_no_wrap(row.parts.to_string(), font.clone(), weak);
            let count_x = rect.right() - m.pad - count.size().x;
            let name_rect = Rect::from_min_max(
                pos2(rect.left() + m.pad, rect.top()),
                pos2(count_x - m.pad, rect.bottom()),
            );
            let mut job = egui::text::LayoutJob::single_section(
                row.name.clone(),
                egui::TextFormat::simple(font, color),
            );
            job.wrap.max_width = name_rect.width().max(1.0);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let name = ui.painter().layout_job(job);
            ui.painter().galley(
                pos2(name_rect.left(), rect.center().y - name.size().y / 2.0),
                name,
                color,
            );
            ui.painter().galley(
                pos2(count_x, rect.center().y - count.size().y / 2.0),
                count,
                weak,
            );
        }
        if response.drag_started() && self.editable {
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, Some(row.id)));
        }
        let response = response.on_hover_text(i18n.tr_args(
            "dl-row-tip",
            &[
                ("name", row.name.as_str().into()),
                ("count", (row.parts as i64).into()),
            ],
        ));
        if response.double_clicked() {
            events.push(DetailListsEvent::Load(row.id));
        } else if response.clicked() {
            events.push(DetailListsEvent::Select(row.id));
        }
        let n = self.rows.len();
        let editable = self.editable && !self.busy;
        response.context_menu(|ui| {
            if ui.button(i18n.tr("dl-menu-load")).clicked() {
                events.push(DetailListsEvent::Load(row.id));
            }
            if ui.button(i18n.tr("dl-menu-play")).clicked() {
                events.push(DetailListsEvent::Play(row.id));
            }
            ui.separator();
            if ui
                .add_enabled(editable, egui::Button::new(i18n.tr("dl-menu-rename")))
                .clicked()
            {
                events.push(DetailListsEvent::Rename(row.id));
            }
            if ui
                .add_enabled(
                    editable && self.can_save,
                    egui::Button::new(i18n.tr("dl-menu-replace")),
                )
                .clicked()
            {
                events.push(DetailListsEvent::Replace(row.id));
            }
            ui.separator();
            if ui
                .add_enabled(
                    editable && index > 0,
                    egui::Button::new(i18n.tr("pnl-menu-up")),
                )
                .clicked()
            {
                events.push(DetailListsEvent::Move {
                    id: row.id,
                    index: index - 1,
                });
            }
            if ui
                .add_enabled(
                    editable && index + 1 < n,
                    egui::Button::new(i18n.tr("pnl-menu-down")),
                )
                .clicked()
            {
                events.push(DetailListsEvent::Move {
                    id: row.id,
                    index: index + 1,
                });
            }
            ui.separator();
            if ui
                .add_enabled(editable, egui::Button::new(i18n.tr("dl-menu-remove")))
                .clicked()
            {
                events.push(DetailListsEvent::Remove(row.id));
            }
        });
        rect
    }

    /// Przeciąganie wiersza: kreska w miejscu wstawienia, po puszczeniu – nowe miejsce.
    fn drop_target(
        &self,
        ui: &Ui,
        drag_id: egui::Id,
        rects: &[Rect],
        events: &mut Vec<DetailListsEvent>,
    ) {
        let dragged: Option<DetailListId> = ui.ctx().data(|d| d.get_temp(drag_id)).flatten();
        let Some(id) = dragged else {
            return;
        };
        let (pos, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let drop = pos.map(|p| rects.iter().take_while(|r| r.center().y < p.y).count());
        if down {
            if let (Some(drop), Some(first)) = (drop, rects.first()) {
                let y = rects.get(drop).map_or_else(
                    || rects.last().map_or(first.top(), |r| r.bottom()),
                    |r| r.top(),
                );
                ui.painter().hline(
                    first.x_range(),
                    y,
                    Stroke::new(2.0, ui.visuals().selection.stroke.color),
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            return;
        }
        ui.ctx()
            .data_mut(|d| d.remove::<Option<DetailListId>>(drag_id));
        let from = self.rows.iter().position(|r| r.id == id);
        if let (Some(from), Some(drop)) = (from, drop) {
            if let Some(index) = move_index(from, drop) {
                events.push(DetailListsEvent::Move { id, index });
            }
        }
    }
}
