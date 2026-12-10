//! Odtwarzanie wybranych zakresów (dwuklik na części, zaznaczenie części i pauz): koniec
//! dokładnie w punkcie końca przy każdym tempie, brak próbek z niezaznaczonych miejsc,
//! przejścia bez przerwy i trzasku, stan odtwarzacza po końcu zakresów.

mod common;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use common::{dominant, longest_quiet, max_step, render_all, render_with, sine_at, tone_amp};
use tp_audio::engine::{
    OutputKind, PlaybackMode, PlaybackState, Player, PlayerConfig, PlayerEvent, RangePlan,
    Renderer, VirtualClock,
};
use tp_audio::MemoryStream;
use tp_core::schedule::{PauseAction, PauseOverride, Schedule};
use tp_core::silence::{Segment, SegmentKind};

const SR: u32 = 44_100;
const TIMEOUT: Duration = Duration::from_secs(10);

/// Części (S) i pauzy (P) z różnymi tonami, żeby w wyjściu było widać, co zagrało.
/// Ton pauzy zamiast ciszy – silnik nie patrzy na treść, a test widzi, czy pauza zagrała.
const PIECES: [(SegmentKind, f64, f64, f64); 7] = [
    (SegmentKind::Sound, 0.0, 1.0, 300.0),  // S0
    (SegmentKind::Pause, 1.0, 1.5, 2500.0), // P0
    (SegmentKind::Sound, 1.5, 2.5, 700.0),  // S1
    (SegmentKind::Pause, 2.5, 3.0, 3500.0), // P1
    (SegmentKind::Sound, 3.0, 4.0, 1100.0), // S2
    (SegmentKind::Pause, 4.0, 4.5, 4500.0), // P2
    (SegmentKind::Sound, 4.5, 5.5, 1900.0), // S3
];
const AMP: f64 = 0.5;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn frames(s: f64) -> u64 {
    (s * f64::from(SR)).round() as u64
}

fn segments() -> Vec<Segment> {
    PIECES
        .iter()
        .map(|&(kind, a, b, _)| Segment {
            kind,
            start: frames(a),
            end: frames(b),
        })
        .collect()
}

/// Materiał; części spoza `keep` (indeksy w `PIECES`) zastąpione głośnym szumem, gdy
/// `noise_elsewhere`.
fn material(keep: &[usize], noise_elsewhere: bool) -> Vec<f32> {
    let total = frames(PIECES[PIECES.len() - 1].2) as usize;
    let mut v = vec![0.0f32; total];
    let mut seed = 0x1234_5678u32;
    for (i, &(_, a, b, f)) in PIECES.iter().enumerate() {
        let (a, b) = (frames(a) as usize, frames(b) as usize);
        if noise_elsewhere && !keep.contains(&i) {
            for x in &mut v[a..b] {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *x = (f64::from(seed >> 8) / f64::from(1u32 << 24) * 1.8 - 0.9) as f32;
            }
        } else {
            for (x, s) in v[a..b].iter_mut().zip(sine_at(f, SR, a, b - a, AMP)) {
                *x = s;
            }
        }
    }
    v
}

/// Harmonogram z wydłużoną pauzą P0 (0,5 → 0,8 s: 0,3 s wstawionej ciszy).
fn schedule() -> Schedule {
    let segs = segments();
    let ov = [PauseOverride::for_segment(
        &segs[1],
        PauseAction::Length { ms: 800 },
    )];
    Schedule::from_segments(&segs, SR, frames(5.5), &ov)
}

/// Zakresy harmonogramu dla części o indeksach `idx`.
fn ranges_of(s: &Schedule, idx: &[usize]) -> Vec<(u64, u64)> {
    idx.iter()
        .map(|&i| (s.segments()[i].start, s.segments()[i].end()))
        .collect()
}

fn render_ranges(samples: Vec<f32>, idx: &[usize], tempo: f64) -> (Vec<f32>, RangePlan, Renderer) {
    let s = schedule();
    let plan = RangePlan::new(&ranges_of(&s, idx), s.len()).expect("plan");
    let mut r = Renderer::new(Box::new(MemoryStream::new(samples, SR, 1)), Arc::new(s));
    r.set_tempo(tempo);
    r.set_ranges(Some(Arc::new(plan.clone())), 0);
    let out = render_all(&mut r).swap_remove(0);
    (out, plan, r)
}

const ALL_FREQS: [f64; 7] = [300.0, 2500.0, 700.0, 3500.0, 1100.0, 4500.0, 1900.0];

#[test]
fn koniec_zakresu_dokladnie_przy_kazdym_tempie() {
    // Dwuklik na S2 (1100 Hz): za nią P2 (4500 Hz) i S3 (1900 Hz).
    for tempo in [0.25, 1.0, 2.0] {
        let (out, plan, r) = render_ranges(material(&[], false), &[4], tempo);
        // Ta sama część, a za nią (i wszędzie poza nią) głośny szum: wyjście ma być identyczne
        // bit w bit – nic zza końca ani sprzed początku nie trafia do wyjścia.
        let (noisy, _, _) = render_ranges(material(&[4], true), &[4], tempo);
        assert_eq!(
            out, noisy,
            "tempo {tempo}: wyjście zależy od dźwięku poza zakresem"
        );

        let expected = plan.len() as f64 / tempo;
        let diff = out.len() as f64 - expected;
        eprintln!(
            "tempo {tempo}: wyjście {} ramek, oczekiwane {expected:.2}, różnica {diff:+.2}; \
             pozycja końca {:.2} / {}",
            out.len(),
            r.position(),
            plan.len()
        );
        assert!(
            (0.0..1.0).contains(&diff),
            "tempo {tempo}: długość {}",
            out.len()
        );
        assert!(r.is_finished());
        assert!(r.position() >= plan.len() as f64);
        // Ostatnie próbki wyciszone do zera (bez trzasku), tuż przed końcem pełny dźwięk.
        let tail = &out[out.len() - 8..];
        assert!(
            tail.iter().all(|v| v.abs() < 0.02),
            "tempo {tempo}: {tail:?}"
        );
        let near = (0.05 / tempo * f64::from(SR)) as usize;
        let win = (0.02 / tempo * f64::from(SR)) as usize;
        let before = &out[out.len() - near - win..out.len() - near];
        let a = tone_amp(before, SR, 1100.0);
        assert!(a > 0.25, "tempo {tempo}: przed końcem {a:.3}");
        // Ostatnie 30 ms (czasu nagrania): tylko 1100 Hz, nic z P2 ani S3.
        let last = &out[out.len() - (0.03 / tempo * f64::from(SR)) as usize..];
        let own = tone_amp(last, SR, 1100.0);
        for f in [4500.0, 1900.0] {
            let other = tone_amp(last, SR, f);
            assert!(
                other < own * 0.01 + 1e-4,
                "tempo {tempo}: {f} Hz {other:.5} vs {own:.4}"
            );
        }
    }
}

#[test]
fn kontrola_bez_zakresu_slychac_dalszy_ciag() {
    // Ta sama sytuacja bez trybu zakresów: za S2 gra P2 – test widmowy to wykrywa.
    let s = schedule();
    let start = s.segments()[4].start;
    let mut r = Renderer::new(
        Box::new(MemoryStream::new(material(&[], false), SR, 1)),
        Arc::new(s.clone()),
    );
    r.seek(start);
    let len = (s.segments()[5].end() - start) as usize;
    let out = render_with(&mut r, 512, len, |_, _| {}).0.swap_remove(0);
    let last = &out[out.len() - frames(0.1) as usize..];
    assert!(tone_amp(last, SR, 4500.0) > 0.4);
}

#[test]
fn zaznaczone_czesci_i_pauzy_na_przemian() {
    // Zaznaczone: S0, P0 (wydłużona), S2, S3. Niezaznaczone: S1, P1, P2.
    let idx = [0, 1, 4, 6];
    for tempo in [0.5, 1.0, 2.0] {
        let (out, plan, _) = render_ranges(material(&[], false), &idx, tempo);
        let (noisy, _, _) = render_ranges(material(&idx, true), &idx, tempo);
        assert_eq!(out, noisy, "tempo {tempo}: słychać niezaznaczone miejsca");

        // Kolejność i długości: S0 1 s, P0 0,5 s tonu + 0,3 s ciszy, S2 1 s, S3 1 s.
        assert_eq!(plan.len(), frames(3.8));
        let expected = plan.len() as f64 / tempo;
        assert!(
            (out.len() as f64 - expected).abs() < 1.0,
            "tempo {tempo}: {} vs {expected}",
            out.len()
        );
        let at = |plan_s: f64| {
            let c = (plan_s / tempo * f64::from(SR)) as usize;
            let h = (0.03 / tempo * f64::from(SR)) as usize;
            &out[c - h..c + h]
        };
        for (t, f) in [(0.5, 300.0), (1.25, 2500.0), (2.3, 1100.0), (3.3, 1900.0)] {
            assert_eq!(dominant(at(t), SR, &ALL_FREQS), f, "tempo {tempo}, {t} s");
        }
        // Wstawiona cisza wydłużonej pauzy (1,55–1,75 s planu).
        let q = at(1.65);
        assert!(
            q.iter().all(|v| v.abs() < 1e-3),
            "tempo {tempo}: cisza pauzy"
        );

        // S2 → S3 (odznaczona pauza P2 między nimi): bez przerwy i bez trzasku.
        let j = (2.8 / tempo * f64::from(SR)) as usize;
        let w = (0.03 / tempo * f64::from(SR)) as usize;
        let around = &out[j - w..j + w];
        let gap = longest_quiet(around, (0.0015 * f64::from(SR)) as usize, 0.05);
        let gap_ms = gap as f64 * 1000.0 / f64::from(SR);
        let steady = max_step(at(3.3));
        let step = max_step(around);
        eprintln!(
            "tempo {tempo}: przejście S2→S3 – cisza {gap_ms:.2} ms, skok {step:.4} \
             (ustalony {steady:.4})"
        );
        assert!(
            gap_ms * tempo < 4.0,
            "tempo {tempo}: przerwa {gap_ms:.2} ms"
        );
        // Trzask = skok rzędu amplitudy (≈ 3,7 × ustalony); przenikanie stretchera daje ≤ 1,2 ×.
        assert!(
            step <= steady * 1.5,
            "tempo {tempo}: trzask {step} vs {steady}"
        );
        assert!(out[out.len() - 4..].iter().all(|v| v.abs() < 0.02));
    }
}

#[test]
fn zaznaczenie_konczy_sie_pauza() {
    // P0 (pauza), S2, P2 (pauza na końcu): stop dokładnie na końcu P2, bez S3.
    let idx = [1, 4, 5];
    for tempo in [0.5, 1.0, 2.0] {
        let (out, plan, _) = render_ranges(material(&[], false), &idx, tempo);
        let (noisy, _, _) = render_ranges(material(&idx, true), &idx, tempo);
        assert_eq!(out, noisy, "tempo {tempo}");
        assert_eq!(plan.end(), schedule().segments()[5].end());
        assert!((out.len() as f64 - plan.len() as f64 / tempo).abs() < 1.0);
        let last = &out[out.len() - (0.1 / tempo * f64::from(SR)) as usize..];
        assert_eq!(dominant(last, SR, &ALL_FREQS), 4500.0);
    }
}

// --- Odtwarzacz na urządzeniu wirtualnym -------------------------------------------------

fn player() -> Player {
    Player::with_config(PlayerConfig {
        output: OutputKind::Virtual {
            channels: 2,
            sample_rate: None,
            period_frames: 441,
            clock: VirtualClock::new(),
        },
        ..PlayerConfig::default()
    })
}

fn loaded() -> Player {
    let mut p = player();
    p.load_stream(
        Box::new(MemoryStream::new(material(&[], false), SR, 1)),
        schedule(),
        0,
    );
    p
}

/// Czeka na zdarzenie spełniające `pred` (zdarzenia po drodze zbiera do `seen`).
fn wait_event(p: &mut Player, pred: impl Fn(&PlayerEvent) -> bool) -> Vec<PlayerEvent> {
    let t0 = Instant::now();
    let mut seen = Vec::new();
    loop {
        for e in p.take_events() {
            let hit = pred(&e);
            seen.push(e);
            if hit {
                return seen;
            }
        }
        assert!(t0.elapsed() < TIMEOUT, "brak zdarzenia, były: {seen:?}");
        thread::sleep(Duration::from_millis(2));
    }
}

fn wait_until(p: &mut Player, what: &str, pred: impl Fn(&mut Player) -> bool) {
    let t0 = Instant::now();
    while !pred(p) {
        assert!(t0.elapsed() < TIMEOUT, "nie doczekano: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn odtwarzacz_zakres_konczy_sie_pauza_na_koncu() {
    let _g = serial();
    let mut p = loaded();
    let s = schedule();
    let (a, b) = (s.segments()[4].start, s.segments()[4].end());
    p.set_tempo(2.0);
    assert!(p.play_range(a, b));
    let st = p.status();
    assert_eq!(st.mode, PlaybackMode::Ranges);
    assert_eq!(
        st.range.map(|r| (r.index, r.count, r.start, r.end)),
        Some((0, 1, a, b))
    );
    let seen = wait_event(&mut p, |e| matches!(e, PlayerEvent::RangeEnded { .. }));
    assert!(seen.contains(&PlayerEvent::RangeEnded { start: a, end: b }));
    let st = p.status();
    assert_eq!(st.state, PlaybackState::Paused);
    assert_eq!(st.position, b, "kursor na końcu zakresu");
    assert_eq!(st.mode, PlaybackMode::File);
    assert_eq!(p.ranges(), None);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(p.position(), b, "w pauzie stoi");
    // Zwykłe PLAY gra dalej od końca zakresu.
    p.play();
    wait_until(&mut p, "gra dalej", |p| p.position() > b + frames(0.1));
    assert_eq!(p.state(), PlaybackState::Playing);
}

#[test]
fn odtwarzacz_zaznaczenie_status_pomin_pauze_i_seek() {
    let _g = serial();
    let mut p = loaded();
    let s = schedule();
    let seg = |i: usize| (s.segments()[i].start, s.segments()[i].end());
    // S0, P0, S2, S3 – P0 wydłużona.
    assert!(p.play_ranges(&ranges_of(&s, &[0, 1, 4, 6])));
    assert_eq!(p.ranges().map(<[_]>::len), Some(4));
    // Seek w obrębie zaznaczenia – zostaje w trybie zakresów.
    let mid_p0 = seg(1).0 + frames(0.2);
    p.seek(mid_p0);
    wait_until(&mut p, "w P0", |p| {
        let st = p.status();
        st.position >= mid_p0 && st.position < seg(1).1
    });
    let st = p.status();
    assert_eq!(st.mode, PlaybackMode::Ranges);
    assert_eq!(st.range.map(|r| r.index), Some(1));
    // „Pomiń pauzę”: S1 nie jest zaznaczona – następne zaznaczone miejsce to S2.
    assert!(p.skip_pause());
    assert_eq!(p.position(), seg(4).0);
    wait_until(&mut p, "w S2", |p| {
        p.status().range.is_some_and(|r| r.index == 2)
    });
    // Seek poza zaznaczenie (S1) kończy tryb zakresów.
    p.seek(seg(2).0 + frames(0.1));
    assert_eq!(p.mode(), PlaybackMode::File);
    assert_eq!(p.status().range, None);
    p.pause();
}

#[test]
fn odtwarzacz_tempo_i_pauza_w_trakcie_zakresow() {
    let _g = serial();
    let mut p = loaded();
    let s = schedule();
    let r = ranges_of(&s, &[4, 6]);
    p.set_tempo(0.5);
    assert!(p.play_ranges(&r));
    wait_until(&mut p, "start", |p| p.position() > r[0].0 + frames(0.05));
    p.set_tempo(2.0);
    p.pause();
    let at = p.position();
    thread::sleep(Duration::from_millis(80));
    assert!(p.position().abs_diff(at) < frames(0.01), "pauza zatrzymuje");
    assert_eq!(p.status().state, PlaybackState::Paused);
    assert_eq!(p.mode(), PlaybackMode::Ranges);
    p.play();
    wait_event(&mut p, |e| matches!(e, PlayerEvent::RangeEnded { .. }));
    assert_eq!(p.position(), r[1].1);
    assert_eq!(p.state(), PlaybackState::Paused);
    // Zmiana harmonogramu w trakcie zakresów przenosi zakresy (tu: po końcu – bez zakresów).
    p.set_schedule(Schedule::from_segments(&segments(), SR, frames(5.5), &[]));
    assert_eq!(p.mode(), PlaybackMode::File);
}

#[test]
fn odtwarzacz_zmiana_harmonogramu_w_trakcie_zakresow() {
    let _g = serial();
    let mut p = loaded();
    let s = schedule();
    // Zaznaczone P0 (0,8 s) i S2; w trakcie P0 skrócona do 0,2 s.
    assert!(p.play_ranges(&ranges_of(&s, &[1, 4])));
    let segs = segments();
    let ov = [PauseOverride::for_segment(
        &segs[1],
        PauseAction::Length { ms: 200 },
    )];
    let s2 = Schedule::from_segments(&segs, SR, frames(5.5), &ov);
    p.set_schedule(s2.clone());
    let r = p.ranges().expect("dalej zakresy").to_vec();
    assert_eq!(r, ranges_of(&s2, &[1, 4]));
    wait_event(&mut p, |e| matches!(e, PlayerEvent::RangeEnded { .. }));
    assert_eq!(p.position(), s2.segments()[4].end());
}

#[test]
fn odtwarzacz_pomin_pauze_w_ostatniej_zaznaczonej_pauzie() {
    let _g = serial();
    let mut p = loaded();
    let s = schedule();
    // S2 i P2: „Pomiń pauzę” w P2 to koniec zaznaczenia.
    let r = ranges_of(&s, &[4, 5]);
    assert!(p.play_ranges_from(&r, r[1].0 + frames(0.1)));
    wait_until(&mut p, "gra P2", |p| p.position() > r[1].0 + frames(0.12));
    assert!(p.skip_pause());
    wait_event(&mut p, |e| matches!(e, PlayerEvent::RangeEnded { .. }));
    assert_eq!(p.position(), r[1].1);
    assert_eq!(p.state(), PlaybackState::Paused);
    // Plik: „Pomiń pauzę” w ostatniej pauzie (koniec harmonogramu) kończy odtwarzanie.
    let segs = segments();
    let mut p = player();
    p.load_stream(
        Box::new(MemoryStream::new(material(&[], false), SR, 1)),
        Schedule::from_segments(&segs[..6], SR, frames(4.5), &[]),
        frames(4.2),
    );
    p.play();
    assert!(p.skip_pause());
    wait_until(&mut p, "koniec", |p| p.state() == PlaybackState::Ended);
    assert_eq!(p.position(), frames(4.5));
}
