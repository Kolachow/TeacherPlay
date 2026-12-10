//! Testy offline potoku odtwarzania (bez karty dźwiękowej): harmonogram + tempo
//! renderowane do bufora.

use std::f64::consts::PI;
use std::sync::Arc;

use tp_audio::engine::{RenderChunk, Renderer, ScheduleSwap};
use tp_audio::MemoryStream;
use tp_core::schedule::{PauseAction, PauseOverride, Schedule};
use tp_core::silence::{Segment, SegmentKind};

const SR: u32 = 44_100;

fn secs(s: f64) -> usize {
    (s * f64::from(SR)).round() as usize
}

fn sine(freq: f64, frames: usize, amp: f64) -> Vec<f32> {
    (0..frames)
        .map(|i| (amp * (2.0 * PI * freq * i as f64 / f64::from(SR)).sin()) as f32)
        .collect()
}

fn renderer(samples: Vec<f32>, channels: u16, schedule: Schedule) -> Renderer {
    let stream = MemoryStream::new(samples, SR, channels);
    Renderer::new(Box::new(stream), Arc::new(schedule))
}

/// Renderuje do końca (albo `limit` ramek) kawałkami po `chunk` ramek; `on_chunk` może
/// zmieniać tempo w trakcie.
fn render_with(
    r: &mut Renderer,
    chunk: usize,
    limit: usize,
    mut on_chunk: impl FnMut(&mut Renderer, usize),
) -> (Vec<Vec<f32>>, Vec<RenderChunk>) {
    let ch = r.channels();
    let mut buf = vec![vec![0.0f32; chunk]; ch];
    let mut out = vec![Vec::new(); ch];
    let mut chunks = Vec::new();
    while out[0].len() < limit {
        on_chunk(r, out[0].len());
        let c = r.render(&mut buf, chunk.min(limit - out[0].len()));
        if c.frames == 0 {
            break;
        }
        for (o, b) in out.iter_mut().zip(&buf) {
            o.extend_from_slice(&b[..c.frames]);
        }
        chunks.push(c);
        if c.end {
            break;
        }
    }
    (out, chunks)
}

fn render_all(r: &mut Renderer) -> Vec<f32> {
    render_with(r, 512, usize::MAX, |_, _| {}).0.swap_remove(0)
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// Częstotliwość o największej amplitudzie w zakresie `lo..=hi` Hz (co 0,5 Hz).
fn peak_freq(x: &[f32], lo: f64, hi: f64) -> f64 {
    let mut best = (0.0, lo);
    let mut f = lo;
    while f <= hi {
        // DFT w jednym punkcie: obracający się fazor zamiast sin/cos dla każdej próbki.
        let w = 2.0 * PI * f / f64::from(SR);
        let (rot_re, rot_im) = (w.cos(), -w.sin());
        let (mut p_re, mut p_im) = (1.0f64, 0.0f64);
        let (mut re, mut im) = (0.0, 0.0);
        for &v in x {
            re += f64::from(v) * p_re;
            im += f64::from(v) * p_im;
            let t = p_re * rot_re - p_im * rot_im;
            p_im = p_re * rot_im + p_im * rot_re;
            p_re = t;
        }
        let mag = re * re + im * im;
        if mag > best.0 {
            best = (mag, f);
        }
        f += 0.5;
    }
    best.1
}

/// Pierwsza próbka o module większym niż `threshold`.
fn onset(x: &[f32], threshold: f32) -> Option<usize> {
    x.iter().position(|v| v.abs() > threshold)
}

#[test]
fn tempo_1x_identyczne_z_plikiem() {
    // Stereo, deterministyczny „szum”.
    let mut seed = 12345u32;
    let frames = secs(2.0);
    let samples: Vec<f32> = (0..frames * 2)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        })
        .collect();
    let mut r = renderer(samples.clone(), 2, Schedule::identity(frames as u64, SR));
    let (out, chunks) = render_with(&mut r, 333, usize::MAX, |_, _| {});
    assert_eq!(out[0].len(), frames);
    for i in 0..frames {
        assert_eq!(out[0][i], samples[2 * i]);
        assert_eq!(out[1][i], samples[2 * i + 1]);
    }
    let mut expected = 0.0;
    for c in &chunks {
        assert_eq!((c.pos, c.step), (expected, 1.0));
        expected += c.frames as f64;
    }
    assert!(chunks.last().unwrap().end);
}

#[test]
fn tempo_zmienia_dlugosc_i_pozycje() {
    let frames = secs(3.0);
    for tempo in [0.25, 0.5, 0.75, 1.25, 1.5, 2.0] {
        let mut r = renderer(
            sine(440.0, frames, 0.5),
            1,
            Schedule::identity(frames as u64, SR),
        );
        r.set_tempo(tempo);
        r.seek(0);
        let (out, chunks) = render_with(&mut r, 512, usize::MAX, |_, _| {});
        let expected = frames as f64 / tempo;
        let got = out[0].len() as f64;
        assert!(
            (got - expected).abs() <= 512.0,
            "tempo {tempo}: {got} vs {expected}"
        );
        let last = chunks.last().unwrap();
        let end = last.pos + last.frames as f64 * last.step;
        assert!(
            (end - frames as f64).abs() <= 512.0 * tempo,
            "tempo {tempo}: koniec {end}"
        );
        assert!(chunks.iter().all(|c| c.step == tempo));
    }
}

#[test]
fn tempo_nie_zmienia_wysokosci_ani_glosnosci() {
    let frames = secs(4.0);
    let input_rms = 0.5 / 2f64.sqrt();
    for tempo in [0.25, 0.5, 0.75, 1.5, 2.0] {
        let mut r = renderer(
            sine(440.0, frames, 0.5),
            1,
            Schedule::identity(frames as u64, SR),
        );
        r.set_tempo(tempo);
        r.seek(0);
        let out = render_all(&mut r);
        // Środkowa sekunda wyjścia (z dala od brzegów).
        let mid = out.len() / 2;
        let part = &out[mid - secs(0.5)..mid + secs(0.5)];
        let f = peak_freq(part, 430.0, 450.0);
        assert!((f - 440.0).abs() <= 1.0, "tempo {tempo}: {f} Hz");
        let db = 20.0 * (rms(part) / input_rms).log10();
        eprintln!("tempo {tempo}: {f} Hz, poziom {db:+.2} dB");
        assert!(db.abs() < 3.0, "tempo {tempo}: poziom {db:.1} dB");
    }
}

#[test]
fn plynna_zmiana_tempa_bez_trzaskow_i_przerw() {
    let frames = secs(10.0);
    let mut r = renderer(
        sine(440.0, frames, 0.5),
        1,
        Schedule::identity(frames as u64, SR),
    );
    let plan = [
        1.0, 0.75, 0.5, 1.0, 2.0, 1.25, 1.0, 0.25, 0.5, 1.0, 1.5, 1.0,
    ];
    let every = secs(0.4);
    let (out, _) = render_with(&mut r, 256, plan.len() * every, |r, done| {
        r.set_tempo(plan[(done / every).min(plan.len() - 1)]);
    });
    let x = &out[0];
    assert_eq!(x.len(), plan.len() * every);
    assert!(x.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    // Największa zmiana między próbkami: sinus 440 Hz o amplitudzie 0,5 ma max 0,031.
    let max_step = x
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    // Brak przerw i wygaszeń (okna 20 ms względem poziomu nominalnego). Poniżej 0,5×
    // Signalsmith celowo losuje fazy (`maxCleanStretch = 2`), więc czysty sinus ma tam
    // krótkie przygaszenia – dla 0,25× sprawdzamy tylko brak dziur i średni poziom.
    let nominal = 0.5 / 2f64.sqrt();
    let w = secs(0.02);
    let db = |x: &[f32]| 20.0 * (rms(x) / nominal).log10();
    let mut min_db = f64::MAX;
    for (k, win) in x.chunks_exact(w).enumerate() {
        let tempo = plan[k * w / every];
        let d = db(win);
        let limit = if tempo >= 0.5 { -6.0 } else { -20.0 };
        assert!(d > limit, "okno {k} (tempo {tempo}): {d:.1} dB");
        if tempo >= 0.5 {
            min_db = min_db.min(d);
        }
    }
    for (i, seg) in x.chunks_exact(every).enumerate() {
        let d = db(seg);
        assert!(d.abs() < 2.0, "odcinek {i} (tempo {}): {d:.1} dB", plan[i]);
    }
    eprintln!("największy skok {max_step:.4}, najcichsze okno 20 ms (≥ 0,5×) {min_db:+.2} dB");
    assert!(max_step < 0.08, "skok {max_step}");
}

/// Kliknięcia (5 ms tonu 1 kHz, amplituda 0,6) co 0,25 s od 0,125 s; zwraca próbki i
/// początki kliknięć w ramkach źródła.
fn clicks(frames: usize) -> (Vec<f32>, Vec<usize>) {
    let mut x = vec![0.0f32; frames];
    let burst = sine(1000.0, secs(0.005), 0.6);
    let mut starts = Vec::new();
    let mut s = secs(0.125);
    while s + burst.len() < frames {
        x[s..s + burst.len()].copy_from_slice(&burst);
        starts.push(s);
        s += secs(0.25);
    }
    (x, starts)
}

/// Początki zdarzeń w wyjściu: próbka powyżej `level` po co najmniej 40 ms ciszy.
fn onsets(x: &[f32], level: f32) -> Vec<usize> {
    let mut out = Vec::new();
    let mut quiet = usize::MAX;
    for (i, v) in x.iter().enumerate() {
        if v.abs() > level {
            if quiet >= secs(0.04) {
                out.push(i);
            }
            quiet = 0;
        } else {
            quiet = quiet.saturating_add(1);
        }
    }
    out
}

/// Czas harmonogramu (ramki źródła), który według `RenderChunk` odpowiada ramce wyjścia `o`.
fn reported_pos(chunks: &[(usize, RenderChunk)], o: usize) -> f64 {
    let i = chunks.partition_point(|(start, _)| *start <= o) - 1;
    let (start, c) = chunks[i];
    c.pos + (o - start) as f64 * c.step
}

/// P3-W3: zmiana tempa 2,0 → 0,25 → 1,0 (wybór z listy). Wcześniej przy 2,0 → 0,25 dźwięk
/// przeskakiwał o `outputLatency × 1,75` ≈ 110 ms źródła, pozycja była stale o tyle za
/// dźwiękiem, a po przejściu na 1,0× jedno kliknięcie było słychać dwa razy.
///
/// Sprawdza: (1) każde kliknięcie źródła słychać dokładnie raz i po kolei (brak przeskoku i
/// powtórki), (2) pozycja z `RenderChunk` zgadza się z tym, co słychać: ≤ 3 ms źródła przy
/// ≥ 0,5×, ≤ 12 ms przy 0,25× (tam Signalsmith celowo losuje fazy i początek kliknięcia
/// rozmywa się o 4–10 ms także po zwykłym przewinięciu), (3) przebieg ciągły: sinus bez
/// skoku próbki większego niż 0,08 i bez dziur.
#[test]
fn zmiana_tempa_2_na_025_na_1_ciaglosc_i_pozycja() {
    const PLAN: [(f64, f64); 3] = [(0.0, 2.0), (1.2, 0.25), (3.6, 1.0)];
    let total = secs(5.6);
    let tempo_at = |done: usize| {
        PLAN.iter()
            .rev()
            .find(|(at, _)| done >= secs(*at))
            .map_or(1.0, |p| p.1)
    };
    let frames = secs(8.0);

    // (1), (2): kliknięcia.
    let (x, starts) = clicks(frames);
    let mut r = renderer(x, 1, Schedule::identity(frames as u64, SR));
    r.set_tempo(2.0);
    r.seek(0);
    let mut chunks: Vec<(usize, RenderChunk)> = Vec::new();
    let mut done = 0;
    let (out, list) = render_with(&mut r, 256, total, |r, d| r.set_tempo(tempo_at(d)));
    for c in list {
        chunks.push((done, c));
        done += c.frames;
    }
    let found = onsets(&out[0], 0.15);
    let changes: Vec<usize> = PLAN.iter().skip(1).map(|p| secs(p.0)).collect();
    let mut seen: Vec<usize> = Vec::new();
    let mut worst = (0.0f64, 0usize);
    let mut worst_slow = (0.0f64, 0usize);
    for &o in &found {
        let est = reported_pos(&chunks, o);
        let (idx, err) = starts
            .iter()
            .enumerate()
            .map(|(i, &s)| (i, est - s as f64))
            .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap();
        let err_ms = err * 1000.0 / f64::from(SR);
        eprintln!(
            "kliknięcie {idx}: wyjście {:.3} s, tempo {}, błąd pozycji {err_ms:+.2} ms",
            o as f64 / f64::from(SR),
            tempo_at(o)
        );
        seen.push(idx);
        // Tuż po zmianie (przenikanie 20 ms + wyrównanie) pozycja może przeskoczyć o ≤ 8 ms.
        let settled = !changes.iter().any(|&c| o >= c && o < c + secs(0.03));
        let w = if tempo_at(o) < 0.5 {
            &mut worst_slow
        } else {
            &mut worst
        };
        if settled && err_ms.abs() > w.0.abs() {
            *w = (err_ms, idx);
        }
    }
    eprintln!(
        "największy błąd pozycji: {:+.2} ms przy ≥ 0,5×, {:+.2} ms przy 0,25×",
        worst.0, worst_slow.0
    );
    assert!(seen.len() >= 15, "za mało kliknięć: {seen:?}");
    for w in seen.windows(2) {
        assert_eq!(
            w[1],
            w[0] + 1,
            "kliknięcia nie po kolei (przeskok albo powtórka): {seen:?}"
        );
    }
    assert!(
        worst.0.abs() <= 3.0,
        "pozycja odbiega od dźwięku o {:.1} ms (kliknięcie {})",
        worst.0,
        worst.1
    );
    assert!(
        worst_slow.0.abs() <= 12.0,
        "pozycja przy 0,25× odbiega od dźwięku o {:.1} ms (kliknięcie {})",
        worst_slow.0,
        worst_slow.1
    );
    // Wszystkie trzy tempa były słyszalne, a po 1,0× pozycja jest dokładna co do ramki.
    let last = *found.last().unwrap();
    assert_eq!(tempo_at(last), 1.0);
    let est = reported_pos(&chunks, last);
    let exact = starts.iter().any(|&s| (est - s as f64).abs() <= 2.0);
    assert!(exact, "po powrocie do 1,0× pozycja nie co do ramki: {est}");

    // (3) ciągłość na sinusie.
    let mut r = renderer(
        sine(440.0, frames, 0.5),
        1,
        Schedule::identity(frames as u64, SR),
    );
    r.set_tempo(2.0);
    r.seek(0);
    let (out, _) = render_with(&mut r, 256, total, |r, d| r.set_tempo(tempo_at(d)));
    let x = &out[0];
    assert_eq!(x.len(), total);
    let max_step = x
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    let nominal = 0.5 / 2f64.sqrt();
    let mut min_db = f64::MAX;
    for (k, win) in x.chunks_exact(secs(0.02)).enumerate() {
        let start = k * secs(0.02);
        // Tempo w oknie i 40 ms przed nim (przenikanie ze starej ścieżki).
        let tempo = tempo_at(start).min(tempo_at(start.saturating_sub(secs(0.04))));
        let d = 20.0 * (rms(win) / nominal).log10();
        // Poniżej 0,5× Signalsmith celowo losuje fazy – krótkie przygaszenia na sinusie.
        let limit = if tempo >= 0.5 { -6.0 } else { -20.0 };
        assert!(d > limit, "okno {k} (tempo {tempo}): {d:.1} dB");
        min_db = min_db.min(d);
    }
    eprintln!("sinus: największy skok {max_step:.4}, najcichsze okno 20 ms {min_db:+.1} dB");
    assert!(max_step < 0.08, "nieciągłość: skok {max_step}");
}

/// Cisza z krótkimi wstawkami tonu 1 kHz w 1,0 s, 2,0 s i 3,0 s.
fn bursts() -> Vec<f32> {
    let mut x = vec![0.0f32; secs(4.0)];
    for start in [1.0, 2.0, 3.0] {
        let s = secs(start);
        let tone = sine(1000.0, secs(0.1), 0.5);
        x[s..s + tone.len()].copy_from_slice(&tone);
    }
    x
}

#[test]
fn seek_wyrownany_do_ramki_zrodla() {
    let frames = secs(4.0);
    // Pierwsza próbka powyżej połowy amplitudy tonu (sinus 1 kHz: 4 ramki po starcie).
    let level = 0.25;
    // (tempo, oczekiwany początek tonu w wyjściu, tolerancja)
    for (tempo, expect, tol) in [
        (1.0, secs(0.1) + 4, 1),
        (0.5, secs(0.2), secs(0.025)),
        (0.75, secs(0.1 / 0.75), secs(0.02)),
        (2.0, secs(0.05), secs(0.015)),
    ] {
        let mut r = renderer(bursts(), 1, Schedule::identity(frames as u64, SR));
        r.set_tempo(tempo);
        r.seek(secs(1.9) as u64);
        let (out, chunks) = render_with(&mut r, 512, secs(0.5), |_, _| {});
        assert_eq!(chunks[0].pos, secs(1.9) as f64);
        let got = onset(&out[0], level).expect("brak tonu po seek");
        eprintln!(
            "tempo {tempo}: ton po seek w {:.1} ms (oczekiwano {:.1} ms)",
            got as f64 * 1000.0 / f64::from(SR),
            expect as f64 * 1000.0 / f64::from(SR)
        );
        assert!(
            got.abs_diff(expect) <= tol,
            "tempo {tempo}: ton w {got}, oczekiwano {expect}±{tol}"
        );
    }
}

/// Ton 1 s, cisza 1 s, ton 1 s, cisza 1 s, ton 1 s (odcinki podane wprost).
fn tone_pause_segments() -> (Vec<f32>, Vec<Segment>) {
    let mut x = vec![0.0f32; secs(5.0)];
    for k in [0, 2, 4] {
        let s = secs(k as f64);
        let tone = sine(440.0, secs(1.0), 0.5);
        x[s..s + tone.len()].copy_from_slice(&tone);
    }
    let seg = |kind, a: f64, b: f64| Segment {
        kind,
        start: secs(a) as u64,
        end: secs(b) as u64,
    };
    use SegmentKind::*;
    let segments = vec![
        seg(Sound, 0.0, 1.0),
        seg(Pause, 1.0, 2.0),
        seg(Sound, 2.0, 3.0),
        seg(Pause, 3.0, 4.0),
        seg(Sound, 4.0, 5.0),
    ];
    (x, segments)
}

#[test]
fn harmonogram_pauz_w_odtwarzaniu() {
    let (x, segs) = tone_pause_segments();
    let total = x.len() as u64;
    let ov = [
        PauseOverride::for_segment(&segs[1], PauseAction::Skip),
        PauseOverride::for_segment(&segs[3], PauseAction::Length { ms: 2500 }),
    ];
    let schedule = Schedule::from_segments(&segs, SR, total, &ov);
    assert_eq!(schedule.len(), secs(5.5) as u64);

    let mut r = renderer(x.clone(), 1, schedule.clone());
    let out = render_all(&mut r);
    assert_eq!(out.len(), secs(5.5));
    // 0–2 s: dwa tony bez pauzy; 2–4,5 s: pauza (1 s oryginału + 1,5 s ciszy); 4,5–5,5 s: ton.
    assert!(
        rms(&out[secs(0.9)..secs(1.1)]) > 0.3,
        "pauza nie została pominięta"
    );
    assert!(rms(&out[secs(2.1)..secs(4.4)]) < 1e-4);
    assert!(rms(&out[secs(4.6)..secs(5.4)]) > 0.3);

    // Tempo 0,5×: dwa razy dłużej, a pauza nadal pominięta.
    let mut r = renderer(x, 1, schedule);
    r.set_tempo(0.5);
    r.seek(0);
    let out = render_all(&mut r);
    assert!((out.len() as f64 - 2.0 * secs(5.5) as f64).abs() < 1024.0);
    assert!(rms(&out[secs(1.9)..secs(2.1)]) > 0.25);
}

#[test]
fn zmiana_harmonogramu_bez_przerwy_i_z_przeskokiem() {
    let (x, segs) = tone_pause_segments();
    let total = x.len() as u64;
    let old = Schedule::from_segments(&segs, SR, total, &[]);
    // Zmiana daleko przed miejscem odtwarzania: druga pauza skrócona do 0,3 s.
    let new = Schedule::from_segments(
        &segs,
        SR,
        total,
        &[PauseOverride::for_segment(
            &segs[3],
            PauseAction::Length { ms: 300 },
        )],
    );

    let mut r = renderer(x.clone(), 1, old.clone());
    let (mut out, _) = render_with(&mut r, 512, secs(0.5), |_, _| {});
    let swap = r.set_schedule(Arc::new(new.clone()), Some(secs(0.45) as u64));
    assert_eq!(swap, ScheduleSwap::Seamless);
    let (rest, _) = render_with(&mut r, 512, usize::MAX, |_, _| {});
    out[0].extend_from_slice(&rest[0]);

    let mut fresh = renderer(x.clone(), 1, new.clone());
    let expected = render_all(&mut fresh);
    assert_eq!(out[0].len(), expected.len());
    assert!(
        out[0] == expected,
        "zmiana bez przerwy różni się od renderu nowego harmonogramu"
    );

    // Zmiana bieżącej pauzy (odtwarzanie w 1,5 s, pierwsza pauza wydłużona do 2 s):
    // przeskok w proporcjonalne miejsce nowej pauzy.
    let mut r = renderer(x, 1, old);
    render_with(&mut r, 512, secs(1.6), |_, _| {});
    let longer = Schedule::from_segments(
        &segs,
        SR,
        total,
        &[PauseOverride::for_segment(
            &segs[1],
            PauseAction::Length { ms: 2000 },
        )],
    );
    let swap = r.set_schedule(Arc::new(longer), Some(secs(1.5) as u64));
    assert_eq!(swap, ScheduleSwap::Seeked(secs(2.0) as u64));
    assert_eq!(r.position(), secs(2.0) as f64);
}
