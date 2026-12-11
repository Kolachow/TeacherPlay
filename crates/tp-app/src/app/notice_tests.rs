//! Uwagi 15 i 16 (PLAN.md §13): krótkie komunikaty idą do dymka, nie na pasek pod widmem;
//! przycisk „Wyczyść” linii szczegółowej czyści ją jednym krokiem Ctrl+Z.
//!
//! Prawdziwa aplikacja na danych w katalogu tymczasowym (`TEACHERPLAY_DATA_DIR`); jedyny
//! test w bibliotece, który tworzy [`TeacherPlayApp`], więc zmienna procesu nie wpływa na
//! inne testy.

use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, Pos2, Rect, ViewportId};
use eframe::App as _;
use tp_core::FrameRange;
use tp_store::{Command, ExportReport, ImportReport, NewDetailPart};

use super::*;
use crate::toast::ToastKind;

const SIZE: [f32; 2] = [1280.0, 900.0];

fn write_wav(path: &std::path::Path) {
    // 4 s: na zmianę 0,75 s tonu i 0,25 s ciszy, mono 16 bit, 22 050 Hz.
    let rate = 22_050u32;
    let mut data = Vec::new();
    for i in 0..rate * 4 {
        let in_sec = (i % rate) as f32 / rate as f32;
        let v = if in_sec < 0.75 {
            ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 8000.0) as i16
        } else {
            0
        };
        data.extend_from_slice(&v.to_le_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    std::fs::write(path, out).unwrap();
}

struct Driver {
    ctx: egui::Context,
    app: TeacherPlayApp,
    frame: eframe::Frame,
    t0: Instant,
}

impl Driver {
    fn step(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE.into())),
            time: Some(self.t0.elapsed().as_secs_f64()),
            events,
            ..Default::default()
        };
        raw.viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(1.0);
        let mut out = self.ctx.run_ui(raw, |ui| self.app.ui(ui, &mut self.frame));
        out.textures_delta.clear();
        out
    }

    /// Ostatni komunikat dymka (widoczny albo czekający na miejsce w stosie): tekst
    /// i rodzaj; pasek pod widmem bez komunikatu.
    fn toast(&self) -> (String, ToastKind) {
        assert_eq!(self.app.message, None, "komunikat trafił na pasek");
        let (t, k) = *self
            .app
            .toasts
            .pending(Instant::now())
            .last()
            .expect("brak dymka");
        (t.to_owned(), k)
    }

    /// Prostokąt przycisku o nazwie `label` z drzewa AccessKit (nazwa dla czytników).
    fn button(&mut self, label: &str) -> Option<(Rect, bool)> {
        let out = self.step(Vec::new());
        let update = out.platform_output.accesskit_update?;
        update.nodes.iter().find_map(|(_, n)| {
            (n.role() == egui::accesskit::Role::Button && n.label() == Some(label)).then(|| {
                let b = n.bounds().expect("granice przycisku");
                (
                    Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    ),
                    !n.is_disabled(),
                )
            })
        })
    }

    fn click(&mut self, at: Pos2) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.step(vec![egui::Event::PointerMoved(at)]);
        self.step(vec![press(true)]);
        self.step(vec![press(false)]);
        self.step(Vec::new());
    }

    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        let ev = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.step(vec![ev(true)]);
        self.step(vec![ev(false)]);
        self.step(Vec::new());
    }
}

#[test]
fn komunikaty_w_dymku_i_czyszczenie_linii() {
    let tmp = tempfile::Builder::new()
        .prefix("tp-notice-toasts")
        .tempdir()
        .unwrap();
    let wav = tmp.path().join("lekcja.wav");
    write_wav(&wav);
    std::env::set_var(DATA_DIR_ENV, tmp.path().join("data"));

    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let app = TeacherPlayApp::new(&ctx, Some(wav.clone()));
    let mut d = Driver {
        ctx,
        app,
        frame: eframe::Frame::_new_kittest(),
        t0: Instant::now(),
    };
    let deadline = Instant::now() + Duration::from_secs(120);
    while !d.app.probe().0 {
        assert!(Instant::now() < deadline, "nagranie się nie wczytało");
        d.step(Vec::new());
        std::thread::sleep(Duration::from_millis(20));
    }
    d.step(Vec::new());
    let tr = |d: &Driver, key: &str| d.app.i18n.tr(key);

    // „Nic do odtworzenia” i „brak zaznaczonych części” (linia pusta, nic nie zaznaczone).
    d.app.ensure_item().expect("playlista i pozycja");
    d.app.play_line();
    assert_eq!(
        d.toast(),
        (tr(&d, "detail-nothing-to-play"), ToastKind::Info)
    );
    d.app.add_selection_to_line(None, None);
    assert_eq!(
        d.toast(),
        (tr(&d, "detail-no-parts-selected"), ToastKind::Info)
    );
    // Oba widoczne naraz – żaden nie zniknął niezauważony.
    assert_eq!(d.app.toasts.visible(Instant::now()).len(), 2);

    // Pliki w kolejce, gdy trwa inne zadanie.
    let (tx, rx) = mpsc::channel();
    d.app.job = Some(Job { rx });
    d.app.add_paths(vec![wav.clone()], false);
    assert_eq!(d.toast(), (tr(&d, "pnl-queued"), ToastKind::Info));
    d.app.queue.take();
    d.app.job = None;
    drop(tx);

    // Pominięte pliki: dymek błędu.
    d.app.apply_job_result(JobResult::Added {
        media: Vec::new(),
        error: None,
        skipped: 3,
        open: false,
    });
    let (text, kind) = d.toast();
    assert_eq!(kind, ToastKind::Error);
    assert!(text.contains('3'), "{text}");

    // „Zapisz jako…” (D2): części czekające na brakujące nagrania – dymek informacyjny;
    // pliki z listy, których nie dodano – dymek błędu; pełna kopia bez uwag – bez dymka.
    let shown = d.app.toasts.pending(Instant::now()).len();
    d.app.report_save_as(&tp_store::DuplicateReport::default());
    assert_eq!(d.app.toasts.pending(Instant::now()).len(), shown);
    d.app.report_save_as(&tp_store::DuplicateReport {
        missing_recordings: 4,
        ..Default::default()
    });
    assert_eq!(
        d.toast(),
        (
            d.app
                .i18n
                .tr_args("pl-copy-missing-recordings", &[("count", 4i64.into())]),
            ToastKind::Info
        )
    );
    assert!(d.toast().0.contains('4'));
    d.app.report_save_as(&tp_store::DuplicateReport {
        files_not_added: 2,
        ..Default::default()
    });
    let (text, kind) = d.toast();
    assert_eq!(kind, ToastKind::Error);
    assert!(text.contains('2'), "{text}");

    // Raport eksportu.
    d.app.apply_job_result(JobResult::Exported(Ok((
        "Lekcja".into(),
        ExportReport {
            items: 1,
            detail_items: 0,
            detail_lists: 0,
            part_notes: 0,
            recordings_included: 0,
            recordings_missing: vec!["abc".into()],
        },
    ))));
    let (text, kind) = d.toast();
    assert_eq!(kind, ToastKind::Info);
    assert!(text.contains("Lekcja"), "{text}");

    // Raport importu (otwiera zaimportowaną playlistę).
    let (pl, _) = d.app.ensure_item().unwrap();
    d.app.apply_job_result(JobResult::Imported(Ok(ImportReport {
        playlist: pl,
        name: "Import".into(),
        items: 1,
        detail_items: 0,
        detail_lists: 0,
        part_notes: 0,
        recordings_added: 0,
        recordings_present: 1,
        missing: Vec::new(),
        warnings: Vec::new(),
    })));
    let (text, kind) = d.toast();
    assert_eq!(kind, ToastKind::Info);
    assert!(text.contains("Import"), "{text}");

    // Podział na części: zastosowany, aktualny, nieaktualny.
    d.app.open_split_preview();
    assert!(d.app.split.is_some(), "brak podglądu podziału");
    d.app.apply_split();
    assert_eq!(d.toast().1, ToastKind::Info);
    d.app.open_split_preview();
    d.app.apply_split();
    assert_eq!(d.toast(), (tr(&d, "split-up-to-date"), ToastKind::Info));
    d.app.open_split_preview();
    if let Some(s) = d.app.split.as_mut() {
        s.plan.parts.pop();
    }
    d.app.apply_split();
    assert_eq!(d.toast(), (tr(&d, "split-stale"), ToastKind::Info));
    // Nieaktualny podział: podgląd zostaje otwarty (stan widoczny dalej, nie tylko w dymku).
    assert!(d.app.split.is_some());
    d.app.split = None;

    // Przycisk „Wyczyść”: widoczny i nieaktywny przy pustej linii.
    let clear = tr(&d, "detail-clear");
    let (_, enabled) = d.button(&clear).expect("brak przycisku „Wyczyść” na linii");
    assert!(!enabled, "przy pustej linii przycisk nieaktywny");
    let media = d.app.file.as_ref().unwrap().media.id;
    let (pl, _) = d.app.ensure_item().unwrap();
    let parts = vec![
        NewDetailPart::new(media, FrameRange::new(0, 11_025).unwrap()),
        NewDetailPart::new(media, FrameRange::new(22_050, 33_075).unwrap()),
    ];
    d.app
        .run_command(pl, Command::detail_add_parts(parts, None));
    d.step(Vec::new());
    assert_eq!(d.app.detail.rows.len(), 2);
    let (rect, enabled) = d.button(&clear).expect("brak przycisku „Wyczyść”");
    assert!(enabled);
    d.click(rect.center());
    assert!(d.app.detail.rows.is_empty(), "klik nie wyczyścił linii");
    // Ctrl+Z przywraca całą linię jednym krokiem.
    d.click(pos2(SIZE[0] - 4.0, SIZE[1] - 4.0));
    d.key(egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(d.app.detail.rows.len(), 2, "Ctrl+Z nie przywrócił linii");
    // Z klawiatury: Tab do przycisku i Enter.
    let mut reached = false;
    for _ in 0..80 {
        d.key(egui::Key::Tab, egui::Modifiers::NONE);
        let (rect, _) = d.button(&clear).unwrap();
        if d.ctx.memory(|m| m.focused()).is_some_and(|id| {
            d.ctx
                .read_response(id)
                .is_some_and(|r| r.rect.intersects(rect.shrink(1.0)))
        }) {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab nie dochodzi do przycisku „Wyczyść”");
    d.key(egui::Key::Enter, egui::Modifiers::NONE);
    assert!(d.app.detail.rows.is_empty(), "Enter nie wyczyścił linii");

    // Usuwanie nagrania, do którego odwołuje się historia cofania (bez czyszczenia
    // historii): nic nie jest usuwane, dymek błędu.
    let file = d.app.session.files.panel[0];
    d.app.player.unload();
    d.app.file = None;
    d.app.remove_from_list(file);
    let file = FileRef {
        media: file.media,
        item: None,
    };
    d.app.session.files.panel.push(file);
    d.app.remove_from_library(file, false);
    assert_eq!(
        d.toast(),
        (tr(&d, ops::HISTORY_REFERENCES_MEDIA_KEY), ToastKind::Error)
    );
    assert!(d.app.session.files.panel.contains(&file));

    // Brakujący plik nagrania: dymek błędu zamiast paska.
    let path = {
        let store = d.app.store.as_ref().unwrap();
        let m = store.media(file.media).unwrap().unwrap();
        store.media_path(&m)
    };
    std::fs::remove_file(&path).unwrap();
    d.app.open_ref(file, false, false);
    let (text, kind) = d.toast();
    assert_eq!(kind, ToastKind::Error);
    assert!(text.contains("lekcja.wav"), "{text}");
    d.app.store = None;
}
