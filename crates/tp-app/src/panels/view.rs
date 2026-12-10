//! Widgety paneli plików i playlist. Niczego nie zapisują – zwracają zdarzenia,
//! które wykonuje `app.rs` (zmiany playlist zawsze przez `store.execute`).
//! Kolory pochodzą wyłącznie z `Visuals` ustawionych przez motyw.

use eframe::egui::{self, vec2, Align2, RichText, Sense, TextStyle, Ui};
use tp_i18n::I18n;
use tp_store::{DetailListId, FileRef, PlaylistId, PlaylistRecord};

use super::files::{file_menu_state, format_clock, DetailUsage, FileRow, RemovalWarnings};
use super::playlists::playlist_menu_state;
use crate::controls::icons::Icon;
use crate::layout_view::{panel_header, HeaderAction};
use crate::style;

/// Dokąd wysłać plik.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendTarget {
    Playlist(PlaylistId),
    /// Nowa playlista (nazwę poda okno dialogowe).
    New,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilesEvent {
    Add,
    Open { file: FileRef, play: bool },
    SendTo { file: FileRef, target: SendTarget },
    Rename(FileRef),
    Move { index: usize, dir: i32 },
    RemoveFromList(FileRef),
    RemoveFromLibrary(FileRef),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlaylistsEvent {
    SaveAs,
    Import,
    Export(PlaylistId),
    Open(PlaylistId),
    Rename(PlaylistId),
    Move { id: PlaylistId, dir: i32 },
    Delete(PlaylistId),
}

const ROW_PAD: f32 = 8.0;
/// Kolumna ikony wiersza (odtwarzane nagranie, playlista).
const ROW_ICON: f32 = 24.0;

/// Wysokość wiersza listy: 32 pt z makiety, więcej przy większym piśmie.
pub(crate) fn row_height(ui: &Ui) -> f32 {
    (ui.text_style_height(&TextStyle::Body) + 12.0).max(style::ROW_HEIGHT)
}

/// Lewy panel: lista wczytanych plików.
pub struct FilesPanel<'a> {
    pub rows: &'a [FileRow],
    /// Plik otwarty (albo właśnie wczytywany) – wyróżniony.
    pub current: Option<FileRef>,
    pub playlists: &'a [PlaylistRecord],
    pub busy: bool,
    pub i18n: &'a I18n,
}

impl FilesPanel<'_> {
    pub fn show(&self, ui: &mut Ui) -> Vec<FilesEvent> {
        let i18n = self.i18n;
        let mut events = Vec::new();
        let add = HeaderAction {
            label: i18n.tr("pnl-add"),
            tip: i18n.tr("pnl-add-tip"),
            enabled: !self.busy,
            // Napis ma już „+” (klucz `pnl-add`), więc bez ikony.
            primary: true,
            icon: None,
        };
        if panel_header(ui, &i18n.tr("pnl-files-title"), &[add]).is_some() {
            events.push(FilesEvent::Add);
        }
        if self.rows.is_empty() {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .min_scrolled_height(0.0)
                .show(ui, |ui| ui.weak(i18n.tr("pnl-files-empty")));
            return events;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .show(ui, |ui| {
                for (index, row) in self.rows.iter().enumerate() {
                    self.row(ui, index, row, &mut events);
                }
            });
        events
    }

    fn row(&self, ui: &mut Ui, index: usize, row: &FileRow, events: &mut Vec<FilesEvent>) {
        let font = TextStyle::Body.resolve(ui.style());
        let height = row_height(ui);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let current = self.current == Some(row.file);
        if ui.is_rect_visible(rect) {
            let visuals = ui.visuals();
            style::paint_row(ui, rect, current, response.hovered());
            let s = style::surface(ui.ctx());
            let text_color = visuals.text_color();
            let weak = visuals.weak_text_color();
            // Nagranie otwarte: ikona odtwarzania w kolorze akcentu (makieta A).
            if current {
                let icon = egui::Rect::from_center_size(
                    egui::pos2(rect.left() + ROW_ICON / 2.0 + 4.0, rect.center().y),
                    vec2(14.0, 14.0),
                );
                Icon::Play.image(14.0).tint(s.accent).paint_at(ui, icon);
            }
            let time = ui.painter().layout_no_wrap(
                format_clock(row.duration_ms),
                font.clone(),
                if current { text_color } else { weak },
            );
            let time_x = rect.right() - ROW_PAD - time.size().x;
            let time_pos = egui::pos2(time_x, rect.center().y - time.size().y / 2.0);
            let name_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + ROW_ICON + 4.0, rect.top()),
                egui::pos2(time_x - ROW_PAD, rect.bottom()),
            );
            let name = if current {
                style::strong_galley(ui, row.name.clone(), font.clone(), text_color)
            } else {
                ui.painter()
                    .layout_no_wrap(row.name.clone(), font.clone(), text_color)
            };
            let name_pos = egui::pos2(name_rect.left(), rect.center().y - name.size().y / 2.0);
            ui.painter()
                .with_clip_rect(name_rect)
                .galley(name_pos, name, text_color);
            ui.painter().galley(time_pos, time, weak);
        }
        let response = response.on_hover_text(&row.name);
        if response.double_clicked() {
            if !self.busy {
                events.push(FilesEvent::Open {
                    file: row.file,
                    play: true,
                });
            }
        } else if response.clicked() && !self.busy && !current {
            events.push(FilesEvent::Open {
                file: row.file,
                play: false,
            });
        }
        let state = file_menu_state(self.rows.len(), index, self.busy);
        let i18n = self.i18n;
        response.context_menu(|ui| {
            if ui
                .add_enabled(state.can_open, egui::Button::new(i18n.tr("pnl-menu-open")))
                .clicked()
            {
                events.push(FilesEvent::Open {
                    file: row.file,
                    play: false,
                });
            }
            ui.add_enabled_ui(state.can_send, |ui| {
                ui.menu_button(i18n.tr("pnl-menu-send"), |ui| {
                    for p in self.playlists {
                        if ui.button(&p.name).clicked() {
                            events.push(FilesEvent::SendTo {
                                file: row.file,
                                target: SendTarget::Playlist(p.id),
                            });
                        }
                    }
                    if !self.playlists.is_empty() {
                        ui.separator();
                    }
                    if ui.button(i18n.tr("pnl-menu-new-playlist")).clicked() {
                        events.push(FilesEvent::SendTo {
                            file: row.file,
                            target: SendTarget::New,
                        });
                    }
                });
            });
            ui.separator();
            if ui
                .add_enabled(
                    state.can_rename,
                    egui::Button::new(i18n.tr("pnl-menu-rename")),
                )
                .clicked()
            {
                events.push(FilesEvent::Rename(row.file));
            }
            if ui
                .add_enabled(state.can_move_up, egui::Button::new(i18n.tr("pnl-menu-up")))
                .clicked()
            {
                events.push(FilesEvent::Move { index, dir: -1 });
            }
            if ui
                .add_enabled(
                    state.can_move_down,
                    egui::Button::new(i18n.tr("pnl-menu-down")),
                )
                .clicked()
            {
                events.push(FilesEvent::Move { index, dir: 1 });
            }
            ui.separator();
            if ui
                .add_enabled(
                    state.can_remove_from_list,
                    egui::Button::new(i18n.tr("pnl-menu-remove-list")),
                )
                .clicked()
            {
                events.push(FilesEvent::RemoveFromList(row.file));
            }
            if ui
                .add_enabled(
                    state.can_remove_from_library,
                    egui::Button::new(i18n.tr("pnl-menu-remove-library")),
                )
                .clicked()
            {
                events.push(FilesEvent::RemoveFromLibrary(row.file));
            }
        });
    }
}

/// Prawy panel: playlisty.
pub struct PlaylistsPanel<'a> {
    pub rows: &'a [PlaylistRecord],
    pub open: Option<PlaylistId>,
    pub busy: bool,
    /// Czy lista plików nie jest pusta (włącza „Zapisz jako…”).
    pub has_files: bool,
    pub i18n: &'a I18n,
}

impl PlaylistsPanel<'_> {
    pub fn show(&self, ui: &mut Ui) -> Vec<PlaylistsEvent> {
        let i18n = self.i18n;
        let mut events = Vec::new();
        let exportable = self
            .open
            .and_then(|id| self.rows.iter().find(|p| p.id == id))
            .filter(|p| p.item_count > 0);
        let save_as = HeaderAction {
            label: i18n.tr("pnl-save-as"),
            tip: i18n.tr("pnl-save-as-tip"),
            enabled: !self.busy && self.has_files,
            ..Default::default()
        };
        let import = HeaderAction {
            label: i18n.tr("pnl-import"),
            tip: i18n.tr("pnl-import-tip"),
            enabled: !self.busy,
            ..Default::default()
        };
        let export = HeaderAction {
            label: i18n.tr("pnl-export"),
            tip: i18n.tr("pnl-export-tip"),
            enabled: !self.busy && exportable.is_some(),
            ..Default::default()
        };
        let push = |events: &mut Vec<PlaylistsEvent>, i: usize| match i {
            0 => events.push(PlaylistsEvent::SaveAs),
            1 => events.push(PlaylistsEvent::Import),
            _ => {
                if let Some(p) = exportable {
                    events.push(PlaylistsEvent::Export(p.id));
                }
            }
        };
        // Wysokość stopki (Importuj/Eksportuj) z poprzedniej klatki – zawija się przy
        // wąskim panelu i długich tekstach.
        let footer_id = ui.scope_id().with("tp-playlists-footer");
        let row_h = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let footer_h: f32 = ui
            .ctx()
            .data(|d| d.get_temp(footer_id))
            .unwrap_or(row_h + 8.0);
        // Za mało miejsca na nagłówek, stopkę i dwa wiersze listy: wszystkie przyciski
        // w menu nagłówka, bez stopki.
        let compact = ui.available_height() < 2.0 * row_h + footer_h + 2.0 * row_h + 8.0;
        let header: Vec<HeaderAction> = if compact {
            vec![save_as, import.clone(), export.clone()]
        } else {
            vec![save_as]
        };
        if let Some(i) = panel_header(ui, &i18n.tr("pnl-playlists-title"), &header) {
            push(&mut events, i);
        }
        let list_h = if compact {
            ui.available_height()
        } else {
            (ui.available_height() - footer_h).max(0.0)
        };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .max_height(list_h)
            .show(ui, |ui| {
                if self.rows.is_empty() {
                    ui.weak(i18n.tr("pnl-playlists-empty"));
                }
                for (index, row) in self.rows.iter().enumerate() {
                    self.row(ui, index, row, &mut events);
                }
            });
        if !compact {
            let top = ui.cursor().top();
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (i, a) in [(1, import), (2, export)] {
                    if ui
                        .add_enabled(a.enabled, egui::Button::new(a.label))
                        .on_hover_text(a.tip)
                        .clicked()
                    {
                        push(&mut events, i);
                    }
                }
            });
            let h = ui.cursor().top() - top;
            if (h - footer_h).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(footer_id, h));
                ui.ctx().request_repaint();
            }
        }
        events
    }

    fn row(
        &self,
        ui: &mut Ui,
        index: usize,
        row: &PlaylistRecord,
        events: &mut Vec<PlaylistsEvent>,
    ) {
        let i18n = self.i18n;
        let is_open = self.open == Some(row.id);
        let height = row_height(ui);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        if ui.is_rect_visible(rect) {
            let font = TextStyle::Body.resolve(ui.style());
            let visuals = ui.visuals();
            style::paint_row(ui, rect, is_open, response.hovered());
            let s = style::surface(ui.ctx());
            let color = visuals.text_color();
            let weak = visuals.weak_text_color();
            // Ikona listy (makieta A): akcent dla otwartej playlisty.
            let icon = egui::Rect::from_center_size(
                egui::pos2(rect.left() + ROW_ICON / 2.0 + 4.0, rect.center().y),
                vec2(16.0, 16.0),
            );
            Icon::Menu
                .image(16.0)
                .tint(if is_open { s.accent } else { weak })
                .paint_at(ui, icon);
            let count = ui
                .painter()
                .layout_no_wrap(row.item_count.to_string(), font.clone(), weak);
            let count_x = rect.right() - ROW_PAD - count.size().x;
            let name_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + ROW_ICON + 4.0, rect.top()),
                egui::pos2(count_x - ROW_PAD, rect.bottom()),
            );
            let name = if is_open {
                style::strong_galley(ui, row.name.clone(), font, color)
            } else {
                ui.painter().layout_no_wrap(row.name.clone(), font, color)
            };
            let name_pos = egui::pos2(name_rect.left(), rect.center().y - name.size().y / 2.0);
            ui.painter()
                .with_clip_rect(name_rect)
                .galley(name_pos, name, color);
            ui.painter().galley(
                egui::pos2(count_x, rect.center().y - count.size().y / 2.0),
                count,
                weak,
            );
        }
        let response = response.on_hover_text(&row.name);
        if response.clicked() && !self.busy && !is_open {
            events.push(PlaylistsEvent::Open(row.id));
        }
        let state = playlist_menu_state(self.rows, index, self.busy);
        response.context_menu(|ui| {
            if ui
                .add_enabled(state.can_open, egui::Button::new(i18n.tr("pnl-menu-open")))
                .clicked()
            {
                events.push(PlaylistsEvent::Open(row.id));
            }
            if ui
                .add_enabled(
                    state.can_rename,
                    egui::Button::new(i18n.tr("pnl-menu-rename")),
                )
                .clicked()
            {
                events.push(PlaylistsEvent::Rename(row.id));
            }
            if ui
                .add_enabled(
                    state.can_export,
                    egui::Button::new(i18n.tr("pnl-menu-export")),
                )
                .clicked()
            {
                events.push(PlaylistsEvent::Export(row.id));
            }
            ui.separator();
            if ui
                .add_enabled(state.can_move_up, egui::Button::new(i18n.tr("pnl-menu-up")))
                .clicked()
            {
                events.push(PlaylistsEvent::Move {
                    id: row.id,
                    dir: -1,
                });
            }
            if ui
                .add_enabled(
                    state.can_move_down,
                    egui::Button::new(i18n.tr("pnl-menu-down")),
                )
                .clicked()
            {
                events.push(PlaylistsEvent::Move { id: row.id, dir: 1 });
            }
            ui.separator();
            if ui
                .add_enabled(
                    state.can_delete,
                    egui::Button::new(i18n.tr("pnl-menu-pl-delete")),
                )
                .clicked()
            {
                events.push(PlaylistsEvent::Delete(row.id));
            }
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Okna dialogowe
// ---------------------------------------------------------------------------------------------

/// Do czego służy okno z polem tekstowym.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptKind {
    /// „Zapisz jako…” – nowa playlista z bieżącej listy plików.
    SaveAs,
    /// „Wyślij do playlisty → Nowa…”.
    NewPlaylistFor(FileRef),
    RenamePlaylist(PlaylistId),
    RenameFile(FileRef),
    /// Nowa nazwa zapisanej listy fragmentów.
    RenameDetailList(DetailListId),
}

/// Otwarte okno dialogowe (jedno naraz).
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Prompt {
        kind: PromptKind,
        text: String,
        just_opened: bool,
    },
    DeletePlaylist {
        id: PlaylistId,
        name: String,
        items: usize,
    },
    RemoveMedia {
        file: FileRef,
        name: String,
        /// Skutki usunięcia: czyszczenie historii, części linii i list bez nagrania.
        warnings: RemovalWarnings,
    },
    ExportMode {
        id: PlaylistId,
    },
}

impl Dialog {
    pub fn prompt(kind: PromptKind, text: impl Into<String>) -> Self {
        Dialog::Prompt {
            kind,
            text: text.into(),
            just_opened: true,
        }
    }
}

/// Odpowiedź użytkownika na okno.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogResult {
    Pending,
    Cancelled,
    Prompt {
        kind: PromptKind,
        text: String,
    },
    DeletePlaylist(PlaylistId),
    RemoveMedia {
        file: FileRef,
        clear_history: bool,
    },
    Export {
        id: PlaylistId,
        with_recordings: bool,
    },
}

/// Ostrzeżenie w oknie „Usuń z biblioteki”: gdzie linie szczegółowe i zapisane listy
/// używają nagrania (`None` – nigdzie).
pub fn detail_usage_text(i18n: &I18n, usage: DetailUsage) -> Option<String> {
    let lines = ("lines", (usage.lines as i64).into());
    let lists = ("lists", (usage.lists as i64).into());
    match (usage.lines, usage.lists) {
        (0, 0) => None,
        (_, 0) => Some(i18n.tr_args("pnl-dlg-remove-in-line", &[lines])),
        (0, _) => Some(i18n.tr_args("pnl-dlg-remove-in-lists", &[lists])),
        _ => Some(i18n.tr_args("pnl-dlg-remove-in-line-lists", &[lines, lists])),
    }
}

/// Przycisk potwierdzenia: „Usuń mimo to”, gdy części linii lub list stracą nagranie.
pub fn remove_confirm_key(warnings: &RemovalWarnings) -> &'static str {
    if warnings.detail.is_empty() {
        "pnl-dlg-remove-confirm"
    } else {
        "pnl-dlg-remove-anyway"
    }
}

/// Rysuje okno (modalne w sensie logiki: skróty klawiszowe są wtedy wyłączone).
pub fn show_dialog(ctx: &egui::Context, dialog: &mut Dialog, i18n: &I18n) -> DialogResult {
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut result = DialogResult::Pending;
    let title = match dialog {
        Dialog::Prompt { kind, .. } => i18n.tr(match kind {
            PromptKind::SaveAs => "pnl-dlg-saveas-title",
            PromptKind::NewPlaylistFor(_) => "pnl-dlg-newpl-title",
            PromptKind::RenamePlaylist(_) => "pnl-dlg-rename-pl-title",
            PromptKind::RenameFile(_) => "pnl-dlg-rename-file-title",
            PromptKind::RenameDetailList(_) => "dl-dlg-rename-title",
        }),
        Dialog::DeletePlaylist { .. } => i18n.tr("pnl-dlg-delete-title"),
        Dialog::RemoveMedia { .. } => i18n.tr("pnl-dlg-remove-title"),
        Dialog::ExportMode { .. } => i18n.tr("pnl-dlg-export-title"),
    };
    // Szerokość okna ograniczona ekranem – długie teksty zawijają się (DE, FR, 200%).
    let screen = ctx.content_rect();
    let max_w = (screen.width() - 48.0).clamp(200.0, 480.0);
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .max_width(max_w)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_min_width(320.0_f32.min(max_w));
            match dialog {
                Dialog::Prompt {
                    kind,
                    text,
                    just_opened,
                } => {
                    let allow_empty = matches!(kind, PromptKind::RenameFile(_));
                    if matches!(kind, PromptKind::RenameFile(_)) {
                        ui.weak(i18n.tr("pnl-dlg-rename-file-hint"));
                    }
                    let edit = ui.add(
                        egui::TextEdit::singleline(text)
                            .desired_width(f32::INFINITY)
                            .char_limit(tp_store::MAX_PLAYLIST_NAME_CHARS),
                    );
                    if *just_opened {
                        edit.request_focus();
                        *just_opened = false;
                    }
                    let valid = allow_empty || !text.trim().is_empty();
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let ok = ui
                            .add_enabled(valid, egui::Button::new(i18n.tr("pnl-dlg-ok")))
                            .clicked();
                        if ok || (enter && valid) {
                            result = DialogResult::Prompt {
                                kind: kind.clone(),
                                text: text.clone(),
                            };
                        }
                        if ui.button(i18n.tr("pnl-dlg-cancel")).clicked() {
                            result = DialogResult::Cancelled;
                        }
                    });
                }
                Dialog::DeletePlaylist { id, name, items } => {
                    ui.label(i18n.tr_args(
                        "pnl-dlg-delete-text",
                        &[
                            ("name", name.as_str().into()),
                            ("count", (*items as i64).into()),
                        ],
                    ));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let del = RichText::new(i18n.tr("pnl-dlg-delete-confirm"))
                            .color(ui.visuals().error_fg_color);
                        if ui.button(del).clicked() {
                            result = DialogResult::DeletePlaylist(*id);
                        }
                        if ui.button(i18n.tr("pnl-dlg-cancel")).clicked() {
                            result = DialogResult::Cancelled;
                        }
                    });
                }
                Dialog::RemoveMedia {
                    file,
                    name,
                    warnings,
                } => {
                    ui.label(
                        i18n.tr_args("pnl-dlg-remove-text", &[("name", name.as_str().into())]),
                    );
                    if let Some(text) = detail_usage_text(i18n, warnings.detail) {
                        ui.add_space(4.0);
                        ui.colored_label(ui.visuals().warn_fg_color, text);
                    }
                    if warnings.clears_history {
                        ui.add_space(4.0);
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            i18n.tr("pnl-dlg-remove-history"),
                        );
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let del = RichText::new(i18n.tr(remove_confirm_key(warnings)))
                            .color(ui.visuals().error_fg_color);
                        if ui.button(del).clicked() {
                            result = DialogResult::RemoveMedia {
                                file: *file,
                                clear_history: warnings.clears_history,
                            };
                        }
                        if ui.button(i18n.tr("pnl-dlg-cancel")).clicked() {
                            result = DialogResult::Cancelled;
                        }
                    });
                }
                Dialog::ExportMode { id } => {
                    ui.label(i18n.tr("pnl-dlg-export-text"));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(i18n.tr("pnl-dlg-export-mods")).clicked() {
                            result = DialogResult::Export {
                                id: *id,
                                with_recordings: false,
                            };
                        }
                        if ui.button(i18n.tr("pnl-dlg-export-full")).clicked() {
                            result = DialogResult::Export {
                                id: *id,
                                with_recordings: true,
                            };
                        }
                        if ui.button(i18n.tr("pnl-dlg-cancel")).clicked() {
                            result = DialogResult::Cancelled;
                        }
                    });
                }
            }
        });
    if result == DialogResult::Pending && escape {
        result = DialogResult::Cancelled;
    }
    result
}
