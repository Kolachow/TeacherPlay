//! Rysowanie trzech układów (PLAN.md §5–6) według [`layouts::plan`]. Każdy obszar to
//! jeden z istniejących widgetów (widmo, linia szczegółowa, pasek, panele) – układy różnią
//! się tylko rozmieszczeniem i stylem, stan (plik, pozycja, zoom, podgląd, historia)
//! należy do okna głównego i przy przełączeniu zostaje bez zmian.

use eframe::egui;
use tp_audio::PlayerStatus;

use super::TeacherPlayApp;
use crate::autosplit::{SplitBar, SplitEvent};
use crate::controls::{Bar, BarEvent, ControlInput};
use crate::detail::play::Focus;
use crate::detail::{markers, DetailLineView, LineEvent, LinePart, MarkerEvent, MarkerStrip};
use crate::layout_view::{self, HeaderAction, LessonHeader};
use crate::layouts::{self, PlanInput, Region, SideTab};
use crate::panels::{
    DetailListsEvent, DetailListsPanel, FilesEvent, FilesPanel, PlaylistsEvent, PlaylistsPanel,
};
use crate::toast::ToastPlace;
use crate::update::{banner::lesson_banner, BannerEvent};
use crate::waveform::{Waveform, WaveformEvent};
use tp_store::Marker;

/// Zdarzenia zebrane z widgetów w tej klatce (stosowane po narysowaniu całości).
#[derive(Default)]
pub(super) struct FrameEvents {
    pub wave: Vec<WaveformEvent>,
    pub markers: Vec<MarkerEvent>,
    pub line: Vec<LineEvent>,
    pub lists: Vec<DetailListsEvent>,
    /// „Pokaż” na pasku zwiniętej linii szczegółowej.
    pub show_detail: bool,
    pub bar: Vec<BarEvent>,
    pub split: Vec<SplitEvent>,
    pub files: Vec<FilesEvent>,
    pub playlists: Vec<PlaylistsEvent>,
    pub open_settings: bool,
    pub banner: Vec<BannerEvent>,
}

/// Dane klatki potrzebne kilku obszarom.
struct Frame<'a> {
    status: &'a PlayerStatus,
    input: &'a ControlInput,
}

impl TeacherPlayApp {
    /// Rysuje bieżący układ; zdarzenia trafiają do `ev`.
    pub(super) fn draw_layout(
        &mut self,
        ui: &mut egui::Ui,
        status: &PlayerStatus,
        input: &ControlInput,
        ev: &mut FrameEvents,
    ) {
        let kind = self.layout;
        let plan_input = PlanInput {
            split_open: self.split.is_some(),
            drawer_open: self.drawer_open,
            detail_closed: self.detail_closed,
        };
        self.toast_place = None;
        let mut frame = Frame { status, input };
        crate::layout_view::show_plan(ui, kind, plan_input, |ui, region| {
            self.draw_region(ui, region, &mut frame, ev)
        });
    }

    fn draw_region(
        &mut self,
        ui: &mut egui::Ui,
        region: Region,
        frame: &mut Frame<'_>,
        ev: &mut FrameEvents,
    ) {
        match region {
            Region::Banner => self.draw_banner(ui, ev),
            Region::LessonHeader => self.draw_lesson_header(ui, frame, ev),
            Region::Files => {
                ev.files = self.files_panel().show(ui);
                // Dymki (uwaga 17): dolna część karty „Wczytane pliki”, pod „+ Dodaj”.
                let card = ui.max_rect();
                let header = layout_view::last_header_bottom(ui.ctx()).unwrap_or(card.top());
                self.toast_place = Some(ToastPlace::files_card(card, header));
            }
            Region::Playlists => ev.playlists = self.playlists_panel().show(ui),
            Region::SideTabs => self.draw_side_tabs(ui, ev),
            Region::Controls => ev.bar = self.bar(frame.input, frame.status).show(ui),
            Region::LessonControls => ev.bar = self.bar(frame.input, frame.status).show_lesson(ui),
            Region::SplitBar => {
                if let Some(split) = &self.split {
                    ev.split = SplitBar {
                        preview: split,
                        i18n: &self.i18n,
                    }
                    .show(ui);
                }
            }
            Region::Waveform => self.draw_waveform(ui, frame, ev),
            Region::Detail => self.draw_detail(ui, frame, ev),
            Region::DetailBar => self.draw_detail_bar(ui, ev),
            Region::DetailLists => ev.lists = self.lists_panel().show(ui),
        }
    }

    fn lists_panel(&self) -> DetailListsPanel<'_> {
        DetailListsPanel {
            rows: &self.detail.lists,
            selected: self.list_selected,
            can_save: !self.detail.rows.is_empty() && self.playlist().is_some(),
            editable: self.layout.editing_tools(),
            busy: self.busy(),
            metrics: self.theme.metrics,
            i18n: &self.i18n,
        }
    }

    fn bar<'a>(&'a self, input: &'a ControlInput, status: &PlayerStatus) -> Bar<'a> {
        let time = (self.file.is_some() && status.duration > 0).then(|| {
            layouts::bar_time(
                status.position,
                status.duration,
                status.sample_rate,
                self.i18n.language().decimal_separator(),
            )
        });
        Bar {
            input,
            keymap: &self.keymap,
            i18n: &self.i18n,
            silence: self.silence_controls(),
            message: self.message.as_deref(),
            time,
        }
    }

    fn files_panel(&self) -> FilesPanel<'_> {
        FilesPanel {
            rows: &self.rows,
            current: self.current_ref(),
            playlists: &self.playlist_rows,
            busy: self.busy(),
            i18n: &self.i18n,
        }
    }

    fn playlists_panel(&self) -> PlaylistsPanel<'_> {
        PlaylistsPanel {
            rows: &self.playlist_rows,
            open: self.session.open_playlist,
            busy: self.busy(),
            has_files: !self.rows.is_empty(),
            i18n: &self.i18n,
        }
    }

    /// Baner aktualizacji (wiersze komunikatów z „×”) i przycisk „Ustawienia” po prawej.
    fn draw_banner(&self, ui: &mut egui::Ui, ev: &mut FrameEvents) {
        let banners = self.update.banners();
        // Kontekst jak w makiecie: „playlista · nagranie” (dane, bez nowych tekstów).
        let playlist = self
            .session
            .open_playlist
            .and_then(|id| self.playlist_rows.iter().find(|p| p.id == id))
            .map(|p| p.name.clone());
        let context: Vec<String> = playlist.into_iter().chain(self.current_name()).collect();
        let context = (!context.is_empty()).then(|| context.join("  ·  "));
        let (open, events) = layout_view::banner_bar(ui, &banners, context.as_deref(), &self.i18n);
        ev.open_settings |= open;
        ev.banner = events;
    }

    /// Pliki i playlisty w jednym panelu z zakładkami (Studio, szuflada „Lekcji”).
    fn draw_side_tabs(&mut self, ui: &mut egui::Ui, ev: &mut FrameEvents) {
        layout_view::side_tabs(ui, &mut self.side_tab, &self.i18n);
        match self.side_tab {
            SideTab::Files => ev.files = self.files_panel().show(ui),
            SideTab::DetailLists => ev.lists = self.lists_panel().show(ui),
            SideTab::Playlists => ev.playlists = self.playlists_panel().show(ui),
        }
        // Dymki (uwaga 17): w panelu z listami, od góry pod nagłówkiem zakładki.
        let panel = ui.max_rect();
        let header = layout_view::last_header_bottom(ui.ctx()).unwrap_or(panel.top());
        self.toast_place = Some(ToastPlace::side_panel(panel, header));
    }

    /// Nagłówek „Lekcji”: [☰ playlista] · nazwa pliku · pozycja / długość · Ustawienia.
    fn draw_lesson_header(&mut self, ui: &mut egui::Ui, frame: &Frame<'_>, ev: &mut FrameEvents) {
        let list = self
            .session
            .open_playlist
            .and_then(|id| self.playlist_rows.iter().find(|p| p.id == id))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| self.i18n.tr("pnl-files-title"));
        let file = self.current_name();
        let time = (file.is_some() && self.file.is_some()).then(|| {
            let s = frame.status;
            layouts::lesson_time(s.position, s.duration, s.sample_rate)
        });
        // Lekcja nie jest przerywana: jeden komunikat wymagający decyzji, małym
        // tekstem; postęp i błędy pobierania widać w innych układach.
        let banners = self.update.banners();
        let out = LessonHeader {
            list: &list,
            file: file.as_deref(),
            time,
            drawer_open: self.drawer_open,
            banner: lesson_banner(&banners),
            i18n: &self.i18n,
        }
        .show(ui);
        if out.toggle_drawer {
            self.drawer_open = !self.drawer_open;
        }
        ev.open_settings |= out.open_settings;
        ev.banner.extend(out.banner);
        // Dymki (uwaga 17) bez szuflady: pod nagłówkiem, po lewej – tam, gdzie otwiera się
        // szuflada z listą plików (otwarta szuflada zmienia miejsce w `draw_side_tabs`).
        let width = layout_view::panel_size(self.layout, Region::SideTabs)
            .1
            .unwrap_or(0.0);
        let window = ui.ctx().content_rect();
        self.toast_place = Some(ToastPlace::lesson(ui.min_rect(), width, window));
    }

    /// Nazwa otwartego (albo wczytywanego) pliku – jak w panelu plików.
    pub(super) fn current_name(&self) -> Option<String> {
        let current = self.current_ref()?;
        if let Some(row) = self.rows.iter().find(|r| r.file == current) {
            return Some(row.name.clone());
        }
        match (&self.file, &self.loading) {
            (Some(f), _) => Some(f.media.original_name.clone()),
            (None, Some(l)) => Some(l.name.clone()),
            _ => None,
        }
    }

    /// Linia szczegółowa: części z różnych nagrań, przerwy, znacznik Start, kursor.
    fn draw_detail(&mut self, ui: &mut egui::Ui, frame: &mut Frame<'_>, ev: &mut FrameEvents) {
        let palette = &self.theme.waveform.recording_palette;
        let color = |i: usize| match palette.len() {
            0 => self.theme.waveform.sound,
            n => palette[i % n],
        };
        let parts: Vec<LinePart<'_>> = self
            .detail
            .rows
            .iter()
            .map(|r| LinePart {
                id: r.id,
                caption: r.caption.clone(),
                range: r.range,
                len_ms: r.len_ms,
                gap_ms: r.gap_ms,
                color: color(r.color_index),
                missing: r.missing,
                note: r.note.clone(),
                data: r.media.and_then(|m| self.detail.recordings.get(m)),
            })
            .collect();
        ev.line = DetailLineView {
            parts: &parts,
            title: self.detail.title.clone(),
            start: self.detail.start,
            cursor: self.line_cursor(frame.status),
            focused: self.focus == Focus::Detail,
            can_save: self.layout.editing_tools()
                && !self.detail.rows.is_empty()
                && self.playlist().is_some()
                && !self.busy(),
            colors: &self.theme.waveform,
            metrics: self.theme.metrics,
            i18n: &self.i18n,
        }
        .show(ui, &mut self.line);
    }

    /// Zwinięta linia szczegółowa: tytuł (liczba części, długość) i „Pokaż”.
    fn draw_detail_bar(&mut self, ui: &mut egui::Ui, ev: &mut FrameEvents) {
        let show = HeaderAction {
            label: self.i18n.tr("detail-show"),
            tip: self.i18n.tr("detail-show-tip"),
            enabled: true,
            ..Default::default()
        };
        if layout_view::panel_header(ui, &self.detail.title, &[show], &self.i18n).is_some() {
            ev.show_detail = true;
        }
    }

    /// Obramowanie na widmie: zaznaczona część linii, gdy pochodzi z otwartego nagrania.
    fn line_highlight(&self) -> Option<(u64, u64)> {
        let file = self.file.as_ref()?;
        let id = self.line.selected?;
        let row = self.detail.rows.iter().find(|r| r.id == id)?;
        (row.media == Some(file.media.id)).then_some((row.range.start, row.range.end))
    }

    fn draw_waveform(&mut self, ui: &mut egui::Ui, frame: &Frame<'_>, ev: &mut FrameEvents) {
        let style = self.layout.waveform_style();
        let editing = self.layout.editing_tools();
        let cursor = self.wave_cursor(frame.status);
        let highlight = self.line_highlight();
        if let Some(file) = self.file.as_mut() {
            // W podglądzie auto-podziału stare znaczniki części są rysowane w nowym
            // miejscu (kreski podglądu), a nie w starym. Bez narzędzi edycji („Lekcja”)
            // podgląd jest ukryty, ale nie zamknięty – wraca po przełączeniu układu.
            let (ticks, preview) = match self.split.as_ref().filter(|_| editing) {
                Some(split) => {
                    let replaced = split.plan.replaced_markers();
                    let kept: Vec<Marker> = file
                        .markers
                        .iter()
                        .filter(|m| !replaced.contains(&m.id))
                        .cloned()
                        .collect();
                    (markers::marker_ticks(&kept), split.plan.preview_ticks())
                }
                None => (markers::marker_ticks(&file.markers), Vec::new()),
            };
            // Znaczniki z opisami (w 1.0 na linii jednego fragmentu): pasek nad widmem w tym
            // samym przybliżeniu; w „Lekcji” zostają same kreski na widmie.
            if editing {
                ev.markers = MarkerStrip {
                    colors: &self.theme.waveform,
                    metrics: self.theme.metrics,
                    i18n: &self.i18n,
                    markers: &file.markers,
                    view: &file.view.view,
                }
                .show(ui, &mut self.marker_strip);
            }
            let out = Waveform::new(&file.data, &self.theme.waveform, &self.i18n)
                .cursor(cursor)
                .playing(frame.input.playing)
                .markers(&ticks)
                .notes(&file.note_labels)
                .part_preview(&preview)
                .highlight(highlight)
                .metrics(self.theme.metrics)
                .drag_out(editing)
                .editable(style.editable)
                .label_scale(style.label_scale)
                .show(ui, &mut file.view);
            ev.wave = out.events;
        } else if let Some(loading) = &self.loading {
            ui.centered_and_justified(|ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        self.i18n
                            .tr_args("app-analyzing", &[("name", loading.name.as_str().into())]),
                    );
                });
            });
        } else {
            ui.centered_and_justified(|ui| {
                ui.label(self.i18n.tr("app-empty-hint"));
            });
        }
    }
}
