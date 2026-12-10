//! Sekwencja zakresów z różnych nagrań (linia szczegółowa): pliki o różnej częstotliwości i
//! liczbie kanałów, kolejność, przerwy, granice bez trzasków, start od środka, przeskoki,
//! tempo, „Pomiń pauzę”, zmiana listy w trakcie.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use common::{
    dominant, longest_quiet, max_step, peak_freq, render_all, render_with, sine_at, tone_amp,
    TempDir,
};
use tp_audio::engine::{
    OutputKind, PlaybackMode, PlaybackState, Player, PlayerConfig, PlayerEvent, Renderer,
    ScheduleSwap, SeqPos, SeqSegment, SequenceLayout, SequenceStatus, VirtualClock,
};

const RA: u32 = 44_100;
const RB: u32 = 48_000;
const R: u32 = 48_000; // oś sekwencji
const TIMEOUT: Duration = Duration::from_secs(10);
const FREQS: [f64; 5] = [400.0, 900.0, 1300.0, 600.0, 1700.0];

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A: 44,1 kHz stereo, 3 s (400 / 900 / 1300 Hz po 1 s; L 0,5, R 0,3).
/// B: 48 kHz mono, 2 s (600 / 1700 Hz po 1 s).
fn files(dir: &TempDir) -> (PathBuf, PathBuf) {
    let a = dir.path("a.wav");
    let mut s = Vec::new();
    for (k, f) in [400.0, 900.0, 1300.0].into_iter().enumerate() {
        let from = k * RA as usize;
        for (l, r) in
            sine_at(f, RA, from, RA as usize, 0.5).zip(sine_at(f, RA, from, RA as usize, 0.3))
        {
            s.push(l);
            s.push(r);
        }
    }
    common::write_wav(&a, RA, 2, &s);
    let b = dir.path("b.wav");
    let mut s = Vec::new();
    for (k, f) in [600.0, 1700.0].into_iter().enumerate() {
        s.extend(sine_at(f, RB, k * RB as usize, RB as usize, 0.5));
    }
    common::write_wav(&b, RB, 1, &s);
    (a, b)
}

/// A[0–1 s] + 300 ms, B[1–2 s] + 0, A[2–3 s] + 200 ms → 400 Hz, 1700 Hz, 1300 Hz.
fn segments(a: &Path, b: &Path) -> Vec<SeqSegment> {
    vec![
        SeqSegment::file(a, 0, 44_100, 300).with_id(1),
        SeqSegment::file(b, 48_000, 96_000, 0).with_id(2),
        SeqSegment::file(a, 88_200, 132_300, 200).with_id(3),
    ]
}

fn ms(x: f64) -> usize {
    (x * f64::from(R) / 1000.0).round() as usize
}

#[test]
fn trzy_segmenty_z_dwoch_plikow() {
    let dir = TempDir::new("seq3");
    let (a, b) = files(&dir);
    let l = SequenceLayout::build(&segments(&a, &b)).expect("układ");
    assert_eq!((l.sample_rate(), l.channels()), (R, 2));
    let starts: Vec<u64> = l.entries().iter().map(|e| e.start).collect();
    assert_eq!(starts, [0, 62_400, 110_400]);
    assert_eq!(l.len(), 168_000);

    let mut r = Renderer::for_sequence(&l, 0);
    let out = render_all(&mut r);
    let (left, right) = (&out[0], &out[1]);
    assert_eq!(left.len(), 168_000, "długość = segmenty + przerwy");

    // Kolejność i treść: środek każdego segmentu.
    let mid = |c: usize| &left[c - ms(50.0)..c + ms(50.0)];
    for (c, f) in [(24_000, 400.0), (86_400, 1700.0), (134_400, 1300.0)] {
        assert_eq!(dominant(mid(c), R, &FREQS), f, "segment w {c}");
    }
    // Przeliczenie 44,1 → 48 kHz nie zmienia wysokości ani głośności; stereo zostaje.
    let seg0 = &left[ms(100.0)..ms(900.0)];
    let pf = peak_freq(seg0, R, 395.0, 405.0);
    assert!((pf - 400.0).abs() <= 0.5, "{pf} Hz");
    let (al, ar) = (
        tone_amp(seg0, R, 400.0),
        tone_amp(&right[ms(100.0)..ms(900.0)], R, 400.0),
    );
    assert!(
        (al - 0.5).abs() < 0.01 && (ar - 0.3).abs() < 0.01,
        "L {al}, R {ar}"
    );
    // Mono (B) na oba kanały.
    assert_eq!(&left[70_000..100_000], &right[70_000..100_000]);

    // Przerwy: dokładnie cisza.
    assert!(
        left[48_000..62_400].iter().all(|&v| v == 0.0),
        "przerwa po 1."
    );
    assert!(left[158_400..].iter().all(|&v| v == 0.0), "przerwa po 3.");
    // Tuż przed przerwą jeszcze dźwięk (przerwa nie zaczyna się za wcześnie).
    assert!(tone_amp(&left[48_000 - ms(30.0)..48_000 - ms(6.0)], R, 400.0) > 0.4);

    // Granica 2 → 3 (przerwa 0, inne pliki): bez dziury i bez trzasku.
    let around = &left[110_400 - ms(20.0)..110_400 + ms(20.0)];
    let gap = longest_quiet(around, ms(1.5), 0.05);
    let step = max_step(around);
    let steady = max_step(&left[90_000..100_000]);
    eprintln!(
        "granica 2→3: cisza {:.2} ms, skok {step:.4} (ustalony {steady:.4})",
        gap as f64 * 1000.0 / f64::from(R)
    );
    assert!(gap < ms(3.0), "dziura {gap} ramek");
    assert!(step <= steady * 1.05, "trzask: {step} vs {steady}");
    // Granice z przerwą: wyciszenie zamiast trzasku.
    assert!(max_step(&left[48_000 - ms(10.0)..48_000 + 10]) <= steady);
    assert!(max_step(&left[62_400 - 10..62_400 + ms(10.0)]) <= steady);
}

#[test]
fn sekwencja_z_mp3_i_wav() {
    // tone.mp3: 44,1 kHz mono, 440 Hz od 0,25 do 1,25 s.
    let dir = TempDir::new("seqmp3");
    let (_, b) = files(&dir);
    let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    let segs = vec![
        SeqSegment::file(&mp3, 22_050, 55_125, 100),
        SeqSegment::file(&b, 0, 24_000, 0),
    ];
    let l = SequenceLayout::build(&segs).expect("układ");
    assert_eq!((l.sample_rate(), l.channels()), (R, 1));
    let out = render_all(&mut Renderer::for_sequence(&l, 0)).swap_remove(0);
    assert_eq!(out.len() as u64, l.len());
    let pf = peak_freq(&out[ms(100.0)..ms(700.0)], R, 430.0, 450.0);
    assert!((pf - 440.0).abs() <= 1.0, "{pf} Hz");
    let e1 = l.entries()[1];
    let tail = &out[e1.start as usize + ms(50.0)..e1.end() as usize - ms(50.0)];
    assert_eq!(dominant(tail, R, &[440.0, 600.0]), 600.0);
}

#[test]
fn start_od_srodka_i_seek_bit_w_bit() {
    let dir = TempDir::new("seqmid");
    let (a, b) = files(&dir);
    let l = SequenceLayout::build(&segments(&a, &b)).expect("układ");
    let full = render_all(&mut Renderer::for_sequence(&l, 0));
    // PLAY od znacznika w segmencie 1 (B, 1,5 s).
    let t = l.time_of(SeqPos::Source {
        segment: 1,
        frame: 72_000,
    });
    assert_eq!(t, 86_400);
    let mut r = Renderer::for_sequence(&l, t);
    let (part, _) = render_with(&mut r, 512, ms(200.0), |_, _| {});
    assert_eq!(part[0], full[0][86_400..86_400 + ms(200.0)]);
    // Przeskok do segmentu 2 i wstecz do przerwy po 0.
    for to in [134_400usize, 50_000, 0] {
        r.seek(to as u64);
        let (p, _) = render_with(&mut r, 512, ms(100.0), |_, _| {});
        assert_eq!(p[1], full[1][to..to + ms(100.0)], "seek {to}");
    }
}

#[test]
fn tempo_w_trakcie_sekwencji() {
    let dir = TempDir::new("seqtempo");
    let (a, b) = files(&dir);
    let l = SequenceLayout::build(&segments(&a, &b)).expect("układ");
    let mut r = Renderer::for_sequence(&l, 0);
    let (out, chunks) = render_with(&mut r, 480, usize::MAX, |r, n| {
        let t = match n {
            n if n < 30_000 => 1.0,
            n if n < 90_000 => 0.5,
            n if n < 150_000 => 2.0,
            _ => 0.75,
        };
        r.set_tempo(t);
    });
    assert!(r.is_finished());
    // Pozycje rosną, a w środku każdego segmentu słychać jego ton (bez zmiany wysokości).
    let mut at = 0usize;
    let mut last = -1.0;
    let mut found = [false; 3];
    for c in &chunks {
        assert!(c.pos > last, "pozycja się cofnęła");
        last = c.pos;
        for (k, (lo, hi, f)) in [
            (15_000.0, 35_000.0, 400.0),
            (75_000.0, 100_000.0, 1700.0),
            (120_000.0, 150_000.0, 1300.0),
        ]
        .into_iter()
        .enumerate()
        {
            if c.pos > lo && c.pos < hi && at + 4800 < out[0].len() {
                let w = &out[0][at..at + 4800];
                assert_eq!(
                    dominant(w, R, &FREQS),
                    f,
                    "segment {k} przy tempie {}",
                    c.step
                );
                assert!((peak_freq(w, R, f - 15.0, f + 15.0) - f).abs() <= 6.0);
                found[k] = true;
            }
        }
        at += c.frames;
    }
    assert_eq!(found, [true; 3]);
}

#[test]
fn zmiana_listy_w_trakcie_bez_przerwy() {
    let dir = TempDir::new("seqedit");
    let (a, b) = files(&dir);
    let segs = segments(&a, &b);
    let l = SequenceLayout::build(&segs).expect("układ");

    // Dopisanie segmentu na końcu, zamiana kolejności 1 ↔ 2 i skrócenie grającego segmentu
    // (daleko od miejsca, które gra) w trakcie segmentu 0: dalej dokładnie to, co gra nowa
    // lista od początku.
    let mut appended = segs.clone();
    appended.push(SeqSegment::file(&b, 0, 48_000, 0).with_id(4));
    let swapped = vec![segs[0].clone(), segs[2].clone(), segs[1].clone()];
    let mut shortened = segs.clone();
    shortened[0].end = 30_000;
    for new in [appended, swapped, shortened] {
        let n = l.rebuild(&new).expect("nowy układ");
        let mut r = Renderer::for_sequence(&l, 0);
        let (head, _) = render_with(&mut r, 512, 14_400, |_, _| {});
        let playing = r.position() as u64 - 2000;
        assert_eq!(
            r.apply_sequence(n.clone(), Some(playing)),
            ScheduleSwap::Seamless
        );
        let tail = render_all(&mut r);
        let fresh = render_all(&mut Renderer::for_sequence(&n, 0));
        let mut joined = head[0].clone();
        joined.extend_from_slice(&tail[0]);
        assert_eq!(joined.len(), fresh[0].len());
        assert!(joined == fresh[0], "inny dźwięk po zmianie listy");
    }

    // Usunięcie grającego segmentu: przeskok na początek następnego, który został.
    let removed = vec![segs[1].clone(), segs[2].clone()];
    let n = l.rebuild(&removed).expect("układ");
    let mut r = Renderer::for_sequence(&l, 0);
    render_with(&mut r, 512, 14_400, |_, _| {});
    assert_eq!(r.apply_sequence(n.clone(), None), ScheduleSwap::Seeked(0));
    let (p, _) = render_with(&mut r, 512, ms(100.0), |_, _| {});
    assert_eq!(dominant(&p[0][ms(20.0)..], R, &FREQS), 1700.0);

    // Grający segment zaczyna się teraz później (inny początek zakresu) – przeskok w to samo
    // miejsce nagrania.
    let mut edited = segs.clone();
    edited[0].start = 4_410; // 0,1 s
    let n = l.rebuild(&edited).expect("układ");
    let mut r = Renderer::for_sequence(&l, 0);
    render_with(&mut r, 512, 14_400, |_, _| {});
    assert_eq!(
        r.apply_sequence(n, Some(12_000)),
        ScheduleSwap::Seeked(12_000 - 4_800)
    );
}

#[test]
fn bledny_plik_w_sekwencji() {
    let dir = TempDir::new("seqerr");
    let (a, _) = files(&dir);
    let segs = vec![
        SeqSegment::file(&a, 0, 1000, 0),
        SeqSegment::file(dir.path("nie-ma.wav"), 0, 1000, 0),
    ];
    let e = SequenceLayout::build(&segs).expect_err("brak pliku");
    assert_eq!(e.segment, 1);
    let mut p = player(VirtualClock::new());
    assert!(p.load_sequence(&segs, SeqPos::Time(0)).is_err());
    assert!(!p.is_loaded());
}

// --- Odtwarzacz na urządzeniu wirtualnym -------------------------------------------------

fn player(clock: VirtualClock) -> Player {
    Player::with_config(PlayerConfig {
        output: OutputKind::Virtual {
            channels: 2,
            sample_rate: None,
            period_frames: 480,
            clock,
        },
        ..PlayerConfig::default()
    })
}

fn wait_until(p: &mut Player, what: &str, pred: impl Fn(&mut Player) -> bool) {
    let t0 = Instant::now();
    while !pred(p) {
        assert!(t0.elapsed() < TIMEOUT, "nie doczekano: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn odtwarzacz_start_od_znacznika_seek_i_pomin_pauze() {
    let _g = serial();
    let dir = TempDir::new("seqplay");
    let (a, b) = files(&dir);
    let mut p = player(VirtualClock::new());
    let l = p
        .load_sequence(
            &segments(&a, &b),
            SeqPos::Source {
                segment: 1,
                frame: 72_000,
            },
        )
        .expect("sekwencja");
    let st = p.status();
    assert_eq!(st.mode, PlaybackMode::Sequence);
    assert_eq!(
        (st.position, st.duration, st.sample_rate),
        (86_400, l.len(), R)
    );
    assert_eq!(
        st.sequence,
        Some(SequenceStatus {
            segment: 1,
            source_frame: 72_000,
            in_gap: false
        })
    );
    assert_eq!(st.source_position, 72_000);
    p.play();
    wait_until(&mut p, "gra", |p| p.position() > 86_400 + 4_800);
    assert_eq!(p.state(), PlaybackState::Playing);

    // Przeskok do segmentu 2 (PLAY od znacznika).
    p.seek_seq(SeqPos::Source {
        segment: 2,
        frame: 110_250,
    });
    assert_eq!(p.position(), 134_400);
    let t0 = Instant::now();
    loop {
        if p.take_events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::SeekCompleted { .. }))
        {
            break;
        }
        assert!(t0.elapsed() < TIMEOUT, "brak SeekCompleted");
        thread::sleep(Duration::from_millis(2));
    }
    eprintln!("przeskok w sekwencji: {:?}", p.status().last_seek_latency);

    // „Pomiń pauzę” w przerwie po segmencie 0 → początek segmentu 1.
    p.seek(50_000);
    let st = p.status();
    assert!(st.sequence.is_some_and(|s| s.segment == 0 && s.in_gap));
    assert!(p.skip_pause());
    assert_eq!(p.position(), 62_400);
    assert!(!p.skip_pause(), "w dźwięku nie ma czego pomijać");
    // „Pomiń ścieżkę” → następny segment; „Poprzedni” → jego początek.
    p.skip_sound();
    assert_eq!(p.position(), 110_400);
    p.prev_sound(10.0);
    assert_eq!(p.position(), 62_400);

    // Koniec sekwencji.
    p.seek(l.len() - 2_400);
    let t0 = Instant::now();
    loop {
        if p.take_events().contains(&PlayerEvent::SequenceEnded) {
            break;
        }
        assert!(t0.elapsed() < TIMEOUT, "brak SequenceEnded");
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(p.state(), PlaybackState::Ended);
    assert_eq!(p.position(), l.len());
}

#[test]
fn odtwarzacz_zakres_w_sekwencji() {
    let _g = serial();
    let dir = TempDir::new("seqrange");
    let (a, b) = files(&dir);
    let mut p = player(VirtualClock::new());
    let l = p
        .load_sequence(&segments(&a, &b), SeqPos::Time(0))
        .expect("sekwencja");
    let e = l.entries()[1];
    p.set_tempo(2.0);
    assert!(p.play_range(e.start, e.end()));
    let t0 = Instant::now();
    loop {
        if p.take_events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::RangeEnded { .. }))
        {
            break;
        }
        assert!(t0.elapsed() < TIMEOUT, "brak RangeEnded");
        thread::sleep(Duration::from_millis(2));
    }
    let st = p.status();
    assert_eq!(st.state, PlaybackState::Paused);
    assert_eq!(st.position, e.end());
    assert_eq!(st.mode, PlaybackMode::Sequence);
}

#[test]
fn odtwarzacz_zmiana_listy_w_trakcie() {
    let _g = serial();
    let dir = TempDir::new("seqplayedit");
    let (a, b) = files(&dir);
    let segs = segments(&a, &b);
    let mut p = player(VirtualClock::new());
    p.load_sequence(&segs, SeqPos::Time(0)).expect("sekwencja");
    p.play();
    wait_until(&mut p, "gra", |p| p.position() > 4_800);
    p.take_events();
    let latency = p.status().last_seek_latency;

    // Dopisanie segmentu na końcu – bez przeskoku (bez nowego pomiaru przeskoku).
    let mut appended = segs.clone();
    appended.push(SeqSegment::file(&b, 0, 48_000, 0).with_id(4));
    let before = p.position();
    let n = p.set_sequence(&appended).expect("lista");
    assert_eq!(p.status().duration, n.len());
    thread::sleep(Duration::from_millis(60));
    let after = p.position();
    assert!(
        after > before && after < before + 24_000,
        "{before} → {after}"
    );
    let ev = p.take_events();
    assert!(
        !ev.iter()
            .any(|e| matches!(e, PlayerEvent::SeekCompleted { .. })),
        "{ev:?}"
    );
    assert_eq!(p.status().last_seek_latency, latency);
    assert_eq!(p.state(), PlaybackState::Playing);

    // Usunięcie grającego segmentu → początek następnego (B 1700 Hz) na nowej liście.
    let removed = appended[1..].to_vec();
    p.set_sequence(&removed).expect("lista");
    let pos = p.position();
    assert!(pos < 4_800, "pozycja po usunięciu: {pos}");
    assert_eq!(p.status().sequence.map(|s| s.segment), Some(0));

    // Segment stereo do listy mono: nowy format (ponowne wczytanie), to samo miejsce.
    let mono = vec![SeqSegment::file(&b, 0, 96_000, 0).with_id(7)];
    p.load_sequence(&mono, SeqPos::Time(24_000)).expect("mono");
    assert_eq!(p.sequence().map(|l| l.channels()), Some(1));
    p.play();
    let mut with_a = mono.clone();
    with_a.push(SeqSegment::file(&a, 0, 44_100, 0).with_id(8));
    let at = p.position();
    p.set_sequence(&with_a).expect("lista");
    assert_eq!(p.sequence().map(|l| l.channels()), Some(2));
    assert!(p.position().abs_diff(at) < 9_600);
    assert_eq!(p.state(), PlaybackState::Playing);
    let _ = Arc::strong_count(&p.sequence().cloned().expect("układ"));
}
