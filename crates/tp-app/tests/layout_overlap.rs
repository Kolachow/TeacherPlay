//! Układ bez nakładania (Faza 7): widoki egui rysowane bez okna (`egui::Context`
//! z ustawionym `pixels_per_point`) w 6 językach, 3 układach, przy oknie 1300×850 px
//! i skalowaniu 100/150/200% oraz przy minimalnym rozmiarze okna. Sprawdzane na kształtach
//! wyjściowych: teksty nie nachodzą na siebie ani częściowo na przyciski/tła, nie
//! wychodzą poza swój obszar w poziomie, a przyciski „Lekcji” mają co najmniej 48 pt.
//! Czcionka jak w programie: Segoe UI z systemu (`tp_app::fonts`).

use eframe::egui::{
    self, epaint::ClippedShape, pos2, vec2, Color32, Pos2, RawInput, Rect, Shape, ViewportId,
};
use tp_app::controls::bar::{Bar, SilenceControls};
use tp_app::controls::state::ControlInput;
use tp_app::controls::Keymap;
use tp_app::detail::{DetailLineView, LinePart, LineState};
use tp_app::layout_view::{self, HeaderAction, LessonHeader, MIN_WINDOW};
use tp_app::layouts::{LayoutKind, PlanInput, Region, SideTab, LESSON_MIN_BUTTON};
use tp_app::panels::{
    show_dialog, DetailListRow, DetailListsPanel, DetailUsage, Dialog, FileRow, FilesPanel,
    PlaylistsPanel, PromptKind, RemovalWarnings,
};
use tp_app::settings::{ControlSettings, JumpBase, SettingsWindow};
use tp_app::theme::Theme;
use tp_app::toast::{ToastKind, ToastPlace, Toasts, MAX_VISIBLE};
use tp_app::update::{Banner, CheckStatus, UpdateSettings};
use tp_core::{DetailItemId, FrameRange, StartMarker};
use tp_i18n::{I18n, Language};
use tp_launcher::AppVersion;
use tp_store::{DetailListId, FileRef, MediaId, PlaylistId, PlaylistRecord};

/// Rozmiary okna w punktach egui: 1300×850 px przy 100/150/200% i najmniejsze okno.
fn screens() -> Vec<(String, Vec2Ppp)> {
    let mut v: Vec<(String, Vec2Ppp)> = [1.0f32, 1.5, 2.0]
        .into_iter()
        .map(|ppp| {
            (
                format!("1300x850@{}%", (ppp * 100.0) as u32),
                Vec2Ppp {
                    size: vec2(1300.0 / ppp, 850.0 / ppp),
                    ppp,
                },
            )
        })
        .collect();
    for ppp in [1.0f32, 2.0] {
        v.push((
            format!("min@{}%", (ppp * 100.0) as u32),
            Vec2Ppp {
                size: vec2(MIN_WINDOW[0], MIN_WINDOW[1]),
                ppp,
            },
        ));
    }
    v
}

#[derive(Clone, Copy)]
struct Vec2Ppp {
    size: egui::Vec2,
    ppp: f32,
}

fn context(lang: Language) -> (egui::Context, I18n) {
    let ctx = egui::Context::default();
    tp_app::fonts::install(&ctx);
    egui_extras::install_image_loaders(&ctx);
    Theme::base().apply(&ctx);
    (ctx, I18n::new(lang))
}

fn raw_input(screen: Vec2Ppp, frame: u32) -> RawInput {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen.size)),
        time: Some(f64::from(frame) * 0.1),
        ..Default::default()
    };
    raw.viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(screen.ppp);
    raw
}

/// Kilka klatek (rozmiary zapamiętywane z poprzedniej klatki), wynik ostatniej.
fn render(
    ctx: &egui::Context,
    screen: Vec2Ppp,
    mut ui_fn: impl FnMut(&mut egui::Ui),
) -> Vec<ClippedShape> {
    let mut shapes = Vec::new();
    for frame in 0..5 {
        let mut out = ctx.run_ui(raw_input(screen, frame), &mut ui_fn);
        out.textures_delta.clear();
        shapes = out.shapes;
    }
    shapes
}

#[derive(Debug, Clone)]
struct TextBox {
    text: String,
    rect: Rect,
    clip: Rect,
}

fn flatten(shape: &Shape, clip: Rect, texts: &mut Vec<TextBox>, boxes: &mut Vec<Rect>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| flatten(s, clip, texts, boxes)),
        // Każdy wiersz tekstu osobno: po zawiniętym tekście przycisk stoi w ostatnim
        // wierszu, a prostokąt całego tekstu obejmowałby go niesłusznie.
        Shape::Text(t) => {
            for row in t.galley.rows.iter().filter(|r| !r.row.glyphs.is_empty()) {
                let text: String = row.row.glyphs.iter().map(|g| g.chr).collect();
                if text.trim().is_empty() {
                    continue;
                }
                texts.push(TextBox {
                    text,
                    rect: row.rect_without_leading_space().translate(t.pos.to_vec2()),
                    clip,
                });
            }
        }
        // Tła przycisków i wierszy; bez cieni (rozmyte) i obrazów (tekstura).
        Shape::Rect(r)
            if r.fill != Color32::TRANSPARENT && r.blur_width == 0.0 && r.brush.is_none() =>
        {
            let rect = r.rect.intersect(clip);
            if rect.is_positive() {
                boxes.push(rect);
            }
        }
        _ => {}
    }
}

fn elided(shapes: &[ClippedShape]) -> Vec<String> {
    fn walk(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            Shape::Text(t) if t.galley.elided => out.push(t.galley.job.text.clone()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// Część wspólna większa niż `eps` w obu osiach.
fn overlaps(a: Rect, b: Rect, eps: f32) -> bool {
    let i = a.intersect(b);
    i.width() > eps && i.height() > eps
}

/// Zwraca opisy problemów: nakładające się teksty, tekst częściowo na wypełnionym
/// prostokącie (przycisk, tło wiersza) i tekst ucięty w poziomie przez swój obszar.
fn check_shapes(shapes: &[ClippedShape], screen: Rect) -> Vec<String> {
    let mut texts = Vec::new();
    let mut boxes = Vec::new();
    for s in shapes {
        flatten(
            &s.shape,
            s.clip_rect.intersect(screen),
            &mut texts,
            &mut boxes,
        );
    }
    // Duże tła (panele, okna) nie są przyciskami.
    boxes.retain(|b| b.area() < screen.area() * 0.2);
    let visible: Vec<(TextBox, Rect)> = texts
        .into_iter()
        .filter_map(|t| {
            let v = t.rect.intersect(t.clip);
            v.is_positive().then_some((t, v))
        })
        .collect();
    let mut problems = Vec::new();
    for (t, v) in &visible {
        if t.rect.left() < t.clip.left() - 1.0 || t.rect.right() > t.clip.right() + 1.0 {
            problems.push(format!(
                "tekst ucięty w poziomie: {:?} {:?} w {:?}",
                t.text, t.rect, t.clip
            ));
        }
        for b in &boxes {
            let inside = b.expand(1.0).contains_rect(*v);
            if overlaps(*v, *b, 1.0) && !inside {
                problems.push(format!(
                    "tekst {:?} {:?} częściowo na prostokącie {:?}",
                    t.text, v, b
                ));
            }
        }
    }
    for (i, (a, va)) in visible.iter().enumerate() {
        for (b, vb) in &visible[i + 1..] {
            if overlaps(*va, *vb, 1.0) {
                problems.push(format!(
                    "teksty nachodzą: {:?} {:?} i {:?} {:?}",
                    a.text, va, b.text, vb
                ));
            }
        }
    }
    problems
}

fn v(s: &str) -> AppVersion {
    s.parse().unwrap()
}

struct Data {
    rows: Vec<FileRow>,
    playlists: Vec<PlaylistRecord>,
    keymap: Keymap,
    input: ControlInput,
    lists: Vec<DetailListRow>,
}

/// Części linii szczegółowej: długie nazwy, brak nagrania, różne kolory nagrań.
fn line_parts<'a>(i18n: &I18n, theme: &'a Theme) -> Vec<LinePart<'a>> {
    let palette = &theme.waveform.recording_palette;
    (0..4)
        .map(|i| {
            let missing = i == 2;
            let name = format!("lekcja {} – dialog w sklepie.mp3", i + 1);
            let caption = if missing {
                i18n.tr_args("detail-part-missing", &[("name", name.as_str().into())])
            } else {
                i18n.tr_args(
                    "detail-part-caption",
                    &[
                        ("name", name.as_str().into()),
                        ("number", (i as i64 + 2).into()),
                        ("length", "9,4 s".into()),
                    ],
                )
            };
            LinePart {
                id: DetailItemId(i as i64 + 1),
                caption,
                range: FrameRange::new(0, 48_000 * (3 + i as u64)).unwrap(),
                len_ms: 3_000 + 1_000 * i as u64,
                gap_ms: if i == 1 { 0 } else { 600 },
                color: palette[i % palette.len()],
                missing,
                // Opis części na bloku (długi – skracany „…”).
                note: (i == 0).then(|| "Dialog w sklepie: pytanie o cenę i odpowiedź".into()),
                data: None,
            }
        })
        .collect()
}

fn data() -> Data {
    let rows = (1..=3)
        .map(|i| FileRow {
            file: FileRef {
                media: MediaId(i),
                item: None,
            },
            name: format!("lekcja {i}.mp3"),
            duration_ms: Some(65_000 * i as u64),
            is_item: false,
        })
        .collect();
    let playlists = (1..=2)
        .map(|i| PlaylistRecord {
            id: PlaylistId(i),
            name: format!("Klasa {i}"),
            position: i,
            item_count: 3,
            created_at: 0,
            updated_at: 0,
        })
        .collect();
    Data {
        rows,
        playlists,
        lists: (1..=3)
            .map(|i| DetailListRow {
                id: DetailListId(i),
                name: format!("Fragmenty {i} – zadanie z podręcznika, strona 12"),
                parts: 3 * i as usize,
            })
            .collect(),
        keymap: Keymap::default(),
        input: ControlInput {
            has_file: true,
            tempo: 1.0,
            in_pause: true,
            has_prev_file: true,
            has_next_file: true,
            ..Default::default()
        },
    }
}

fn banners() -> Vec<Banner> {
    vec![
        Banner::Updated {
            version: v("1.3.0"),
            previous: v("1.2.0"),
            can_roll_back: true,
        },
        Banner::Available {
            version: v("2.0.0"),
            failed_before: true,
            by_admin: false,
        },
    ]
}

/// Cały układ z prawdziwymi widgetami (widmo – puste miejsce). `detail_closed` – linia
/// szczegółowa zwinięta do paska, a w panelu bocznym zakładka „Zapisane fragmenty”.
fn draw_layout(
    ui: &mut egui::Ui,
    kind: LayoutKind,
    drawer_open: bool,
    detail_closed: bool,
    d: &Data,
    i18n: &I18n,
) {
    let banners = banners();
    let input = PlanInput {
        split_open: false,
        drawer_open,
        detail_closed,
    };
    let theme = Theme::base();
    let parts = line_parts(i18n, &theme);
    let mut line_state = LineState::new();
    line_state.selected = Some(DetailItemId(2));
    let line_title = i18n.tr_args(
        "detail-title-line",
        &[
            ("parts", 4i64.into()),
            ("recordings", 4i64.into()),
            ("length", "1:05".into()),
        ],
    );
    let lists = DetailListsPanel {
        rows: &d.lists,
        selected: Some(DetailListId(2)),
        can_save: true,
        editable: kind.editing_tools(),
        busy: false,
        metrics: theme.metrics,
        i18n,
    };
    let bar = Bar {
        input: &d.input,
        keymap: &d.keymap,
        i18n,
        silence: SilenceControls {
            offset_db: -30.0,
            min_silence_ms: 700,
        },
        message: None,
        time: Some(("1:16,4".into(), "12:41".into())),
    };
    let files = FilesPanel {
        rows: &d.rows,
        current: Some(d.rows[0].file),
        playlists: &d.playlists,
        busy: false,
        i18n,
    };
    let playlists = PlaylistsPanel {
        rows: &d.playlists,
        open: Some(PlaylistId(1)),
        busy: false,
        has_files: true,
        i18n,
    };
    let mut tab = if detail_closed {
        SideTab::DetailLists
    } else {
        SideTab::Playlists
    };
    layout_view::show_plan(ui, kind, input, |ui, region| {
        RECTS.with(|r| r.borrow_mut().push((region, ui.max_rect())));
        match region {
            Region::Banner => {
                layout_view::banner_bar(ui, &banners, Some("Klasa 1  ·  lekcja 1.mp3"), i18n);
            }
            Region::LessonHeader => {
                LessonHeader {
                    list: "Klasa 1",
                    file: Some("lekcja 1.mp3"),
                    time: Some("1:12 / 4:05".into()),
                    drawer_open,
                    banner: banners.get(1),
                    i18n,
                }
                .show(ui);
                let width = layout_view::panel_size(kind, Region::SideTabs).1.unwrap();
                let window = ui.ctx().content_rect();
                let header = ui.min_rect();
                PLACES.with(|p| {
                    p.borrow_mut().push((
                        region,
                        header.bottom(),
                        ToastPlace::lesson(header, width, window),
                    ))
                });
            }
            Region::Files => {
                files.show(ui);
                let card = ui.max_rect();
                let header = layout_view::last_header_bottom(ui.ctx()).unwrap();
                PLACES.with(|p| {
                    p.borrow_mut()
                        .push((region, header, ToastPlace::files_card(card, header)))
                });
            }
            Region::Playlists => {
                playlists.show(ui);
            }
            Region::SideTabs => {
                layout_view::side_tabs(ui, &mut tab, i18n);
                if tab == SideTab::DetailLists {
                    lists.show(ui);
                } else {
                    playlists.show(ui);
                }
                let panel = ui.max_rect();
                let header = layout_view::last_header_bottom(ui.ctx()).unwrap();
                PLACES.with(|p| {
                    p.borrow_mut()
                        .push((region, header, ToastPlace::side_panel(panel, header)))
                });
            }
            Region::DetailLists => {
                lists.show(ui);
            }
            Region::Detail => {
                DetailLineView {
                    parts: &parts,
                    title: line_title.clone(),
                    start: Some(StartMarker {
                        item: DetailItemId(1),
                        at: 48_000,
                    }),
                    cursor: Some((DetailItemId(4), 96_000)),
                    focused: true,
                    can_save: true,
                    colors: &theme.waveform,
                    metrics: theme.metrics,
                    i18n,
                }
                .show(ui, &mut line_state);
            }
            Region::DetailBar => {
                let show = HeaderAction {
                    label: i18n.tr("detail-show"),
                    tip: i18n.tr("detail-show-tip"),
                    enabled: true,
                    ..Default::default()
                };
                layout_view::panel_header(ui, &line_title, &[show], i18n);
            }
            Region::Controls => {
                bar.show(ui);
            }
            Region::LessonControls => {
                bar.show_lesson(ui);
            }
            Region::SplitBar | Region::Waveform => {
                ui.allocate_space(ui.available_size());
            }
        }
    });
}

thread_local! {
    /// Wnętrza kart obszarów z ostatniej klatki – do szukania granic paneli.
    static RECTS: std::cell::RefCell<Vec<(Region, Rect)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    /// Miejsca dymków z ostatniej klatki jak w programie (`app::views`): obszar, dół
    /// nagłówka nad nim i miejsce (ostatnie wygrywa – szuflada po nagłówku „Lekcji”).
    static PLACES: std::cell::RefCell<Vec<(Region, f32, ToastPlace)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn screen_rect(s: Vec2Ppp) -> Rect {
    Rect::from_min_size(Pos2::ZERO, s.size)
}

#[test]
fn uklady_bez_nakladania_6_jezykow() {
    let d = data();
    let mut failures = Vec::new();
    for lang in Language::ALL {
        for kind in LayoutKind::ALL {
            for (name, screen) in screens() {
                // Linia szczegółowa otwarta / zwinięta (wtedy w szufladzie „Zapisane fragmenty”).
                for closed in [false, true] {
                    let (ctx, i18n) = context(lang);
                    let shapes = render(&ctx, screen, |ui| {
                        draw_layout(ui, kind, true, closed, &d, &i18n)
                    });
                    // Teksty skrócone „…” (informacyjnie, `--nocapture`): kandydaci do
                    // krótszego tłumaczenia.
                    for t in elided(&shapes) {
                        println!("skrócony: {lang:?} {kind:?} {name}: {t:?}");
                    }
                    for p in check_shapes(&shapes, screen_rect(screen)) {
                        failures.push(format!("{lang:?} {kind:?} {name} closed={closed}: {p}"));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problemów:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Przyciski „Lekcji” (prostokąty przycisków na dole okna) mają co najmniej 48 pt.
#[test]
fn przyciski_lekcji_min_48() {
    let d = data();
    for lang in Language::ALL {
        for (name, screen) in screens() {
            let (ctx, i18n) = context(lang);
            let shapes = render(&ctx, screen, |ui| {
                draw_layout(ui, LayoutKind::Lesson, false, false, &d, &i18n)
            });
            let mut texts = Vec::new();
            let mut boxes = Vec::new();
            for s in &shapes {
                flatten(&s.shape, s.clip_rect, &mut texts, &mut boxes);
            }
            // Wiersz(e) dużych przycisków: wypełnione prostokąty w dolnej części okna.
            let bottom = screen.size.y * 0.5;
            let buttons: Vec<&Rect> = boxes
                .iter()
                .filter(|b| b.top() > bottom && b.area() < screen.size.x * screen.size.y * 0.2)
                .collect();
            assert!(buttons.len() >= 6, "{lang:?} {name}: {buttons:?}");
            for b in buttons {
                assert!(
                    b.width() >= LESSON_MIN_BUTTON - 0.5 && b.height() >= LESSON_MIN_BUTTON - 0.5,
                    "{lang:?} {name}: przycisk {b:?}"
                );
                assert!(
                    screen_rect(screen).contains_rect(*b),
                    "{lang:?} {name}: poza oknem {b:?}"
                );
            }
        }
    }
}

fn settings_updates() -> UpdateSettings {
    UpdateSettings {
        managed: true,
        version: "1.2.0".into(),
        auto: true,
        auto_locked: true,
        roll_back_to: Some("1.1.0".into()),
        restart_ready: true,
        // Najdłuższy wynik „Sprawdź aktualizacje teraz”.
        check: Some(CheckStatus::Available {
            version: "1.3.0".into(),
            reason: tp_update::BlockReason::PinnedByAdmin,
        }),
    }
}

/// Okno 1280×720 px przy 100/150/200% (punkty egui = piksele / skala), nie mniejsze niż
/// najmniejsze okno programu ([`MIN_WINDOW`] – przy 200% okno ma co najmniej 800 px wysokości).
fn settings_screens() -> Vec<(String, Vec2Ppp)> {
    [1.0f32, 1.5, 2.0]
        .into_iter()
        .map(|ppp| {
            (
                format!("1280x720@{}%", (ppp * 100.0) as u32),
                Vec2Ppp {
                    size: vec2(
                        (1280.0 / ppp).max(MIN_WINDOW[0]),
                        (720.0 / ppp).max(MIN_WINDOW[1]),
                    ),
                    ppp,
                },
            )
        })
        .collect()
}

/// Uwagi autora 1.1 pkt 6: po otwarciu Ustawień wszystkie ustawienia są widoczne naraz –
/// bez przewijania i zwijania – przy oknie od 1280×720 px i 100/150/200%, w 6 językach;
/// nic nie nachodzi i okno mieści się na ekranie. Przy mniejszym oknie (1300×850 px przy
/// 200% i okno minimalne) okno mieści się na ekranie, a treść może się przewijać.
#[test]
fn ustawienia_mieszcza_sie_w_oknie() {
    let keymap = Keymap::default();
    let updates = settings_updates();
    let mut failures = Vec::new();
    let all_screens = settings_screens()
        .into_iter()
        .map(|s| (s, true))
        .chain(screens().into_iter().map(|s| (s, false)));
    for lang in Language::ALL {
        for ((name, screen), must_fit) in all_screens.clone() {
            let (ctx, i18n) = context(lang);
            let mut win = SettingsWindow::default();
            win.toggle();
            let theme = Theme::base();
            let controls = ControlSettings {
                keymap: &keymap,
                jump_base: JumpBase::default(),
            };
            let shapes = render(&ctx, screen, |ui| {
                win.show(
                    ui.ctx(),
                    LayoutKind::Classic,
                    &theme,
                    &i18n,
                    &updates,
                    &controls,
                );
            });
            let area = screen_rect(screen);
            for p in check_shapes(&shapes, area) {
                failures.push(format!("{lang:?} {name}: {p}"));
            }
            // Okno w całości na ekranie.
            let bounds = shapes
                .iter()
                .filter(|s| s.clip_rect.is_finite())
                .map(|s| s.shape.visual_bounding_rect().intersect(s.clip_rect))
                .filter(|r| r.is_finite() && r.is_positive())
                .fold(Rect::NOTHING, |a, b| a.union(b));
            if !area.expand(1.0).contains_rect(bounds) {
                failures.push(format!("{lang:?} {name}: okno poza ekranem {bounds:?}"));
            }
            if !must_fit {
                continue;
            }
            // Każde ustawienie widoczne w całości (bez przewijania): początek każdego
            // tekstu w wierszu, który nie jest ucięty przez obszar przewijania.
            let mut texts = Vec::new();
            let mut boxes = Vec::new();
            for s in &shapes {
                flatten(&s.shape, s.clip_rect, &mut texts, &mut boxes);
            }
            let visible: Vec<&TextBox> = texts
                .iter()
                .filter(|t| t.clip.expand(0.5).contains_rect(t.rect))
                .collect();
            let needed = [
                i18n.tr("set-appearance"),
                i18n.tr("set-layout"),
                i18n.tr("set-mode"),
                i18n.tr("set-theme"),
                i18n.tr("set-language"),
                i18n.tr("set-controls"),
                i18n.tr("set-jump"),
                i18n.tr("set-remote-edit"),
                i18n.tr("set-updates"),
                i18n.tr_args("set-version", &[("version", "1.2.0".into())]),
                i18n.tr("upd-check-now"),
                i18n.tr("set-auto-update"),
                i18n.tr_args("set-roll-back", &[("version", "1.1.0".into())]),
                i18n.tr("upd-restart"),
                i18n.tr("about-title"),
                i18n.tr("about-license-text"),
                i18n.tr("about-notices"),
                i18n.tr("about-repository"),
            ];
            for n in needed {
                let head: String = n.chars().filter(|c| !c.is_whitespace()).take(8).collect();
                let found = visible.iter().any(|t| {
                    let row: String = t.text.chars().filter(|c| !c.is_whitespace()).collect();
                    row.starts_with(&head)
                });
                if !found {
                    failures.push(format!(
                        "{lang:?} {name}: niewidoczne bez przewijania: {n:?}"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problemów:\n{}",
        failures.join("\n").lines().count(),
        failures.join("\n")
    );
}

/// Okno „Klawisze pilota” (z Ustawień): tabela 25 akcji bez nakładania, na ekranie.
#[test]
fn klawisze_pilota_bez_nakladania() {
    let keymap = Keymap::default();
    let mut failures = Vec::new();
    for lang in Language::ALL {
        for (name, screen) in screens() {
            let (ctx, i18n) = context(lang);
            let mut win = SettingsWindow::default();
            win.expand_remote_keys();
            let controls = ControlSettings {
                keymap: &keymap,
                jump_base: JumpBase::default(),
            };
            let shapes = render(&ctx, screen, |ui| {
                let mut events = Vec::new();
                win.show_remote_keys(ui.ctx(), &i18n, &controls, &mut events);
            });
            for p in check_shapes(&shapes, screen_rect(screen)) {
                failures.push(format!("{lang:?} {name}: {p}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problemów:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// „O programie” w najwęższym oknie ustawień (240 pt) i szerszym, w 6 językach, przy
/// 100/150/200%: logo i teksty bez nakładania i ucięcia.
#[test]
fn o_programie_bez_nakladania() {
    let mut failures = Vec::new();
    for lang in Language::ALL {
        for ppp in [1.0f32, 1.5, 2.0] {
            for width in [240.0f32, 560.0] {
                let screen = Vec2Ppp {
                    size: vec2(1300.0 / ppp, 850.0 / ppp),
                    ppp,
                };
                let (ctx, i18n) = context(lang);
                let theme = Theme::base();
                let mut links = 0;
                let shapes = render(&ctx, screen, |ui| {
                    ui.allocate_ui(vec2(width, 600.0), |ui| {
                        ui.set_max_width(width);
                        let mut events = Vec::new();
                        tp_app::settings::about_section(ui, &theme, &i18n, &mut events);
                        links = ui.min_rect().width() as i32;
                    });
                });
                let area = screen_rect(screen);
                for p in check_shapes(&shapes, area) {
                    failures.push(format!("{lang:?} {ppp} {width}: {p}"));
                }
                // Wszystko w kolumnie o zadanej szerokości.
                if links as f32 > width + 1.0 {
                    failures.push(format!("{lang:?} {ppp} {width}: szerokość {links}"));
                }
                let texts: String = {
                    let mut t = Vec::new();
                    let mut b = Vec::new();
                    for s in &shapes {
                        flatten(&s.shape, s.clip_rect, &mut t, &mut b);
                    }
                    t.into_iter().map(|t| t.text).collect()
                };
                for needed in [
                    "Mariusz Kolasi",
                    "GPL-3.0-or-later",
                    env!("CARGO_PKG_VERSION"),
                ] {
                    if !texts.contains(needed) {
                        failures.push(format!("{lang:?} {ppp} {width}: brak {needed:?}"));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problemów:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn okna_dialogowe_bez_nakladania() {
    let dialogs = || {
        vec![
            Dialog::prompt(
                PromptKind::RenameFile(FileRef {
                    media: MediaId(1),
                    item: None,
                }),
                "lekcja 1",
            ),
            Dialog::prompt(PromptKind::SaveAs, ""),
            Dialog::prompt(
                PromptKind::RenameDetailList(DetailListId(1)),
                "Fragmenty 1 – zadanie z podręcznika",
            ),
            Dialog::DeletePlaylist {
                id: PlaylistId(1),
                name: "Klasa 1".into(),
                items: 12,
            },
            Dialog::RemoveMedia {
                file: FileRef {
                    media: MediaId(1),
                    item: None,
                },
                name: "lekcja 1.mp3".into(),
                warnings: RemovalWarnings {
                    clears_history: true,
                    detail: DetailUsage { lines: 2, lists: 3 },
                },
            },
            Dialog::ExportMode { id: PlaylistId(1) },
        ]
    };
    let mut failures = Vec::new();
    for lang in Language::ALL {
        for (name, screen) in screens() {
            for mut dialog in dialogs() {
                let (ctx, i18n) = context(lang);
                let shapes = render(&ctx, screen, |ui| {
                    show_dialog(ui.ctx(), &mut dialog, &i18n);
                });
                for p in check_shapes(&shapes, screen_rect(screen)) {
                    failures.push(format!("{lang:?} {name} {dialog:?}: {p}"));
                }
            }
            let (ctx, i18n) = context(lang);
            let shapes = render(&ctx, screen, |ui| {
                tp_app::update::view::show_confirm(ui.ctx(), &v("1.1.0"), &i18n);
            });
            for p in check_shapes(&shapes, screen_rect(screen)) {
                failures.push(format!("{lang:?} {name} potwierdzenie: {p}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problemów:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Jedna klatka z wejściem `events`; zwraca kształty i obszary kart.
fn frame_with(
    ctx: &egui::Context,
    screen: Vec2Ppp,
    frame: u32,
    events: Vec<egui::Event>,
    ui_fn: &mut dyn FnMut(&mut egui::Ui),
) -> (Vec<ClippedShape>, Vec<(Region, Rect)>) {
    RECTS.with(|r| r.borrow_mut().clear());
    let mut raw = raw_input(screen, frame);
    raw.events = events;
    let mut out = ctx.run_ui(raw, ui_fn);
    out.textures_delta.clear();
    (out.shapes, RECTS.with(|r| r.borrow().clone()))
}

fn region_rect(rects: &[(Region, Rect)], region: Region) -> Rect {
    rects
        .iter()
        .find(|(r, _)| *r == region)
        .map(|(_, rect)| *rect)
        .unwrap_or_else(|| panic!("brak obszaru {region:?}"))
}

/// Granica dwóch kart obok siebie: środek odstępu między nimi, w połowie wysokości.
fn boundary(rects: &[(Region, Rect)], left: Region, right: Region) -> Pos2 {
    let (l, r) = (region_rect(rects, left), region_rect(rects, right));
    let top = l.top().max(r.top());
    let bottom = l.bottom().min(r.bottom());
    pos2((l.right() + r.left()) / 2.0, (top + bottom) / 2.0)
}

/// Przeciąga myszą z `from` do `to`; zwraca numer następnej klatki.
fn drag(
    ctx: &egui::Context,
    screen: Vec2Ppp,
    mut frame: u32,
    from: Pos2,
    to: Pos2,
    ui_fn: &mut dyn FnMut(&mut egui::Ui),
) -> u32 {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let mid = pos2((from.x + to.x) / 2.0, from.y);
    for events in [
        vec![egui::Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![egui::Event::PointerMoved(mid)],
        vec![egui::Event::PointerMoved(to)],
        vec![egui::Event::PointerMoved(to)],
        vec![button(to, false)],
        vec![egui::Event::PointerGone],
    ] {
        frame_with(ctx, screen, frame, events, ui_fn);
        frame += 1;
    }
    frame
}

/// Uwaga 14: obie granice w „Klasycznym” (pliki | zapisane fragmenty | playlisty)
/// przeciągnięte do skrajnych położeń – bez nakładania, panele nie węższe od minimum;
/// granica „Playlist” naprawdę się przesuwa.
#[test]
fn granice_paneli_w_skrajnych_polozeniach() {
    let d = data();
    let mut failures = Vec::new();
    for lang in Language::ALL {
        for (name, screen) in screens() {
            let right_end = screen.size.x;
            for (pl_to, dl_to) in [
                (0.0, 0.0),
                (0.0, right_end),
                (right_end, 0.0),
                (right_end, right_end),
            ] {
                let (ctx, i18n) = context(lang);
                let mut ui_fn = |ui: &mut egui::Ui| {
                    draw_layout(ui, LayoutKind::Classic, true, false, &d, &i18n)
                };
                let mut f = 0;
                let mut rects = Vec::new();
                for _ in 0..4 {
                    rects = frame_with(&ctx, screen, f, Vec::new(), &mut ui_fn).1;
                    f += 1;
                }
                let before = region_rect(&rects, Region::Playlists).width();
                let from = boundary(&rects, Region::DetailLists, Region::Playlists);
                f = drag(&ctx, screen, f, from, pos2(pl_to, from.y), &mut ui_fn);
                let rects = frame_with(&ctx, screen, f, Vec::new(), &mut ui_fn).1;
                f += 1;
                let after = region_rect(&rects, Region::Playlists).width();
                let moved_ok = if pl_to == 0.0 {
                    after >= before - 0.5
                } else {
                    after <= before + 0.5
                };
                if !moved_ok {
                    failures.push(format!("{lang:?} {name}: playlisty {before} -> {after}"));
                }
                if name == "1300x850@100%" && (after - before).abs() < 20.0 {
                    failures.push(format!(
                        "{lang:?} {name}: granica playlist się nie przesuwa ({before} -> {after})"
                    ));
                }
                let from = boundary(&rects, Region::Files, Region::DetailLists);
                f = drag(&ctx, screen, f, from, pos2(dl_to, from.y), &mut ui_fn);
                let mut shapes = Vec::new();
                let mut rects = Vec::new();
                for _ in 0..3 {
                    (shapes, rects) = frame_with(&ctx, screen, f, Vec::new(), &mut ui_fn);
                    f += 1;
                }
                let case = format!("{lang:?} {name} playlisty→{pl_to} fragmenty→{dl_to}");
                for p in check_shapes(&shapes, screen_rect(screen)) {
                    failures.push(format!("{case}: {p}"));
                }
                // Każdy panel ma sensowną szerokość i leży w oknie.
                for region in [Region::Files, Region::DetailLists, Region::Playlists] {
                    let r = region_rect(&rects, region);
                    if r.width() < 60.0 || r.right() > screen.size.x + 0.5 {
                        failures.push(format!("{case}: {region:?} {r:?}"));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problemów:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn sprawdzenie_wykrywa_nakladanie() {
    // Kontrola samego testu: dwa teksty w tym samym miejscu muszą zostać wykryte.
    let (ctx, _) = context(Language::Pl);
    let screen = Vec2Ppp {
        size: vec2(400.0, 300.0),
        ppp: 1.0,
    };
    let shapes = render(&ctx, screen, |ui| {
        let p = ui.painter();
        let font = egui::FontId::proportional(14.0);
        p.text(
            pos2(10.0, 10.0),
            egui::Align2::LEFT_TOP,
            "Wiedergabelisten",
            font.clone(),
            Color32::BLACK,
        );
        p.text(
            pos2(40.0, 12.0),
            egui::Align2::LEFT_TOP,
            "Importieren",
            font,
            Color32::BLACK,
        );
    });
    assert!(!check_shapes(&shapes, screen_rect(screen)).is_empty());
}

/// Uwaga 17: jeden dymek i stos 3 dymków (z długim tekstem i błędem) w 6 językach,
/// 3 układach, przy 1300×850 px i 100/150/200% oraz w najmniejszym oknie. W „Klasycznym”
/// dymek leży w karcie „Wczytane pliki” (u dołu, pod nagłówkiem) i nie nachodzi na
/// „+ Dodaj”; stos, który nie mieści się w karcie, schodzi od nagłówka w dół. W każdym
/// układzie pod nagłówkiem (górny rząd okna) i w całości w oknie.
#[test]
fn dymki_na_wysokosci_wczytanych_plikow() {
    let d = data();
    let mut failures = Vec::new();
    for lang in Language::ALL {
        for kind in LayoutKind::ALL {
            for drawer in [false, true] {
                if drawer && kind != LayoutKind::Lesson {
                    continue;
                }
                for ((name, screen), count) in screens()
                    .into_iter()
                    .flat_map(|s| [(s.clone(), 1), (s, MAX_VISIBLE)])
                {
                    let (ctx, i18n) = context(lang);
                    let mut toasts = Toasts::default();
                    let now = std::time::Instant::now();
                    toasts.show(i18n.tr("pnl-queued"), ToastKind::Info, now);
                    if count > 1 {
                        toasts.show(
                            "Nagranie „lekcja 1 – dialog w sklepie.mp3” jest użyte w playlistach: \
                         Klasa 1, Klasa 2, Klasa 3",
                            ToastKind::Info,
                            now,
                        );
                        toasts.show(i18n.tr("err-files-skipped"), ToastKind::Error, now);
                    }
                    let mut rects = Vec::new();
                    let mut places = Vec::new();
                    let shapes = render(&ctx, screen, |ui| {
                        PLACES.with(|p| p.borrow_mut().clear());
                        draw_layout(ui, kind, drawer, false, &d, &i18n);
                        places = PLACES.with(|p| p.borrow().clone());
                        let place = places.last().expect("miejsce dymków").2;
                        rects = toasts.paint(ui.ctx(), place, now);
                    });
                    let case = format!("{lang:?} {kind:?} szuflada={drawer} {name} dymki={count}");
                    let (region, header, place) = *places.last().unwrap();
                    let expected = match kind {
                        LayoutKind::Classic => Region::Files,
                        LayoutKind::Studio => Region::SideTabs,
                        LayoutKind::Lesson if drawer => Region::SideTabs,
                        LayoutKind::Lesson => Region::LessonHeader,
                    };
                    if region != expected {
                        failures.push(format!("{case}: miejsce z {region:?}"));
                    }
                    if rects.len() != count {
                        failures.push(format!("{case}: {} dymków", rects.len()));
                    }
                    let window = screen_rect(screen);
                    // „+ Dodaj”: tło przycisku z napisem (albo sam napis).
                    let mut texts = Vec::new();
                    let mut boxes = Vec::new();
                    for s in &shapes {
                        flatten(&s.shape, s.clip_rect, &mut texts, &mut boxes);
                    }
                    let add = i18n.tr("pnl-add");
                    let add_rect = texts.iter().find(|t| t.text.trim() == add.trim()).map(|t| {
                        // Najmniejsze tło wokół napisu (bez tła karty i okna).
                        boxes
                            .iter()
                            .filter(|b| b.expand(0.5).contains_rect(t.rect))
                            .min_by(|a, b| a.area().total_cmp(&b.area()))
                            .copied()
                            .filter(|b| b.width() < t.rect.width() + 80.0)
                            .unwrap_or(t.rect)
                    });
                    if kind == LayoutKind::Classic && add_rect.is_none() {
                        failures.push(format!("{case}: brak „+ Dodaj”"));
                    }
                    let fits =
                        rects.last().unwrap().bottom() - rects[0].top() <= place.area.height();
                    for (i, r) in rects.iter().enumerate() {
                        if !window.contains_rect(*r) {
                            failures.push(format!("{case}: dymek {i} poza oknem {r:?}"));
                        }
                        if r.top() < header {
                            failures.push(format!(
                                "{case}: dymek {i} {r:?} na nagłówku (dół {header})"
                            ));
                        }
                        if let Some(a) = add_rect.filter(|a| a.intersects(*r)) {
                            failures.push(format!("{case}: dymek {i} {r:?} na „+ Dodaj” {a:?}"));
                        }
                        if kind == LayoutKind::Classic
                            && fits
                            && !place.area.expand(0.5).contains_rect(*r)
                        {
                            failures.push(format!(
                                "{case}: dymek {i} {r:?} poza kartą plików {:?}",
                                place.area
                            ));
                        }
                        if let Some(next) = rects.get(i + 1) {
                            if r.intersects(*next) {
                                failures.push(format!("{case}: dymki {i} i {} nachodzą", i + 1));
                            }
                        }
                    }
                    // Przy zwykłym oknie dymek mieści się w karcie plików, u jej dołu.
                    if kind == LayoutKind::Classic
                        && count == 1
                        && name.starts_with("1300x850@100")
                        && !fits
                    {
                        failures.push(format!(
                            "{case}: dymek nie mieści się w karcie {:?}: {rects:?}",
                            place.area
                        ));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} problemów:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
