//! Czas klatki przy zmianie rozmiaru okna (PLAN.md §13, uwaga 8: „maksymalizacja okna i każda
//! zmiana jego rozmiaru nie przywieszają programu”; kryterium: żadna klatka > 100 ms).
//!
//! Całe okno programu (`TeacherPlayApp`) rysowane bez okna systemowego: `egui::Context`
//! przy skali 2,0, 60-minutowe nagranie w trakcie odtwarzania, potem „maksymalizacja”
//! do 3840×2160 px, przywrócenie i przeciąganie krawędzi (każda klatka inny rozmiar).
//! Mierzony jest czas procesora jednej klatki: `App::ui` + teselacja (bez GPU).
//!
//! Test ma `#[ignore]` (generuje ok. 115 MB WAV i gra przez urządzenie domyślne, bardzo
//! cicho); katalog danych i nagranie w katalogu tymczasowym (TEMP = `D:\DevCache\temp`),
//! nigdy w `%APPDATA%\TeacherPlay`:
//! `cargo test -p tp-app --release --test frame_budget -- --ignored --nocapture`

use std::f64::consts::PI;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, RawInput, Rect, ViewportId};
use eframe::App;
use tp_app::app::{TeacherPlayApp, DATA_DIR_ENV};

/// Skala ekranu i rozmiary okna w punktach egui (przy 2,0: 1920×1080 i 3840×2160 px).
const PPP: f32 = 2.0;
const RESTORED: [f32; 2] = [960.0, 540.0];
const MAXIMIZED: [f32; 2] = [1920.0, 1080.0];
/// Budżet klatki z kryterium akceptacji.
const BUDGET: Duration = Duration::from_millis(100);

const SR: u32 = 16_000;
const SECS: u32 = 3_600;

/// WAV mono 16 bit: „mowa” (ton z modulacją, 0,8–4 s) i pauzy (0,4–2,2 s) na przemian,
/// ok. −45 dBFS (pomiar gra na urządzeniu domyślnym).
fn write_wav(path: &Path) {
    let frames = SECS * SR;
    let mut pcm = Vec::with_capacity(frames as usize * 2);
    let mut seed = 0x2545_f491_u32;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed % 1000) / 1000.0
    };
    let mut i = 0u32;
    let mut sound = true;
    while i < frames {
        let len = if sound {
            0.8 + 3.2 * rnd()
        } else {
            0.4 + 1.8 * rnd()
        };
        let n = ((len * f64::from(SR)) as u32).min(frames - i);
        for k in 0..n {
            let t = f64::from(i + k) / f64::from(SR);
            let s = if sound {
                0.006 * (2.0 * PI * 220.0 * t).sin() * (0.6 + 0.4 * (2.0 * PI * 3.0 * t).sin())
            } else {
                0.0
            };
            pcm.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
        }
        i += n;
        sound = !sound;
    }
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SR.to_le_bytes());
    out.extend_from_slice(&(SR * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(&pcm);
    fs::write(path, out).unwrap();
}

fn raw(size: [f32; 2], time: f64, events: Vec<egui::Event>) -> RawInput {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size.into())),
        time: Some(time),
        events,
        ..Default::default()
    };
    raw.viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(PPP);
    raw
}

struct Driver {
    ctx: egui::Context,
    app: TeacherPlayApp,
    frame: eframe::Frame,
    t0: Instant,
}

impl Driver {
    /// Jedna klatka: (czas `ui`, czas teselacji, liczba wierzchołków).
    fn step(&mut self, size: [f32; 2], events: Vec<egui::Event>) -> (Duration, Duration, usize) {
        let input = raw(size, self.t0.elapsed().as_secs_f64(), events);
        let a = Instant::now();
        let out = self
            .ctx
            .run_ui(input, |ui| self.app.ui(ui, &mut self.frame));
        let b = Instant::now();
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let c = Instant::now();
        let vertices = prims
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                _ => 0,
            })
            .sum();
        (b - a, c - b, vertices)
    }
}

#[derive(Default)]
struct Stats {
    frames: Vec<Duration>,
    worst: (Duration, Duration, usize),
}

impl Stats {
    fn add(&mut self, s: (Duration, Duration, usize)) {
        let total = s.0 + s.1;
        if total > self.worst.0 + self.worst.1 {
            self.worst = s;
        }
        self.frames.push(total);
    }

    fn report(&self, name: &str) -> Duration {
        let mut v = self.frames.clone();
        v.sort();
        let med = v[v.len() / 2];
        let max = *v.last().unwrap();
        println!(
            "FRAME|{name}|klatek {}|mediana {:.1} ms|maks. {:.1} ms (ui {:.1} ms, teselacja {:.1} ms, {} wierzch.)",
            v.len(),
            med.as_secs_f64() * 1e3,
            max.as_secs_f64() * 1e3,
            self.worst.0.as_secs_f64() * 1e3,
            self.worst.1.as_secs_f64() * 1e3,
            self.worst.2,
        );
        max
    }
}

#[test]
#[ignore = "pomiar: 60 min nagrania, gra na urządzeniu domyślnym (bardzo cicho)"]
fn klatki_przy_maksymalizacji_i_przeciaganiu_krawedzi() {
    let tmp = tempfile::Builder::new()
        .prefix("tp-frame-budget")
        .tempdir()
        .unwrap();
    let wav = tmp.path().join("lekcja-60min.wav");
    write_wav(&wav);
    let data = tmp.path().join("data");
    // Jedyny test w tym pliku – zmienna procesu nie wpływa na inne testy.
    std::env::set_var(DATA_DIR_ENV, &data);

    let ctx = egui::Context::default();
    let app = TeacherPlayApp::new(&ctx, Some(wav.clone()));
    let mut d = Driver {
        ctx,
        app,
        frame: eframe::Frame::_new_kittest(),
        t0: Instant::now(),
    };
    // Wczytanie (import, dekodowanie, widmo, detekcja ciszy w tle).
    let deadline = Instant::now() + Duration::from_secs(300);
    while !d.app.probe().0 {
        assert!(Instant::now() < deadline, "nagranie się nie wczytało");
        d.step(RESTORED, Vec::new());
        std::thread::sleep(Duration::from_millis(20));
    }
    for _ in 0..5 {
        d.step(RESTORED, Vec::new());
    }
    let space = |pressed| egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    d.step(RESTORED, vec![space(true)]);
    d.step(RESTORED, vec![space(false)]);
    for _ in 0..30 {
        d.step(RESTORED, Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(d.app.probe().1, "odtwarzanie nie ruszyło");

    let mut worst = Duration::ZERO;
    let mut phase = |d: &mut Driver, name: &str, sizes: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut s = Stats::default();
        for size in sizes {
            s.add(d.step(size, Vec::new()));
        }
        worst = worst.max(s.report(name));
    };
    phase(
        &mut d,
        "spoczynek-1920x1080px",
        &mut std::iter::repeat_n(RESTORED, 60),
    );
    phase(
        &mut d,
        "maksymalizacja-3840x2160px",
        &mut std::iter::repeat_n(MAXIMIZED, 60),
    );
    phase(
        &mut d,
        "przywrocenie",
        &mut std::iter::repeat_n(RESTORED, 30),
    );
    // Przeciąganie prawej i dolnej krawędzi: co klatkę inny rozmiar, tam i z powrotem.
    let drag = (0..240).map(|i| {
        let k = if i < 120 { i } else { 240 - i } as f32 / 120.0;
        [
            RESTORED[0] + (MAXIMIZED[0] - RESTORED[0]) * k,
            RESTORED[1] + (MAXIMIZED[1] - RESTORED[1]) * k,
        ]
    });
    phase(
        &mut d,
        "przeciaganie-krawedzi",
        &mut drag.collect::<Vec<_>>().into_iter(),
    );
    phase(
        &mut d,
        "maksymalizacja-2",
        &mut std::iter::repeat_n(MAXIMIZED, 30),
    );
    assert!(d.app.probe().1, "odtwarzanie przerwane");
    d.step(MAXIMIZED, vec![space(true)]);
    drop(d);
    std::env::remove_var(DATA_DIR_ENV);
    assert!(
        worst <= BUDGET,
        "najdłuższa klatka {:.1} ms > {} ms",
        worst.as_secs_f64() * 1e3,
        BUDGET.as_millis()
    );
}
