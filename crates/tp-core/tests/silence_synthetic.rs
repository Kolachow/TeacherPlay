//! Detekcja ciszy na nagraniach syntetycznych generowanych w pamięci.
//!
//! Obwiednię liczymy tak jak `tp_audio::PeakCache` (RMS okien mono w dBFS, okno
//! zaokrąglone do całych ramek), więc wyniki przenoszą się na prawdziwe pliki.

use std::f64::consts::TAU;

use tp_core::silence::{
    rms_to_db, LevelEnvelope, Segment, SegmentKind, Segmentation, SilenceParams, Threshold,
};

/// Prosty, deterministyczny generator liczb pseudolosowych (bez zależności).
struct Lcg(u64);

impl Lcg {
    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    /// Liczba z [0, 1).
    fn unit(&mut self) -> f64 {
        f64::from(self.next_u32()) / f64::from(1u32 << 31)
    }

    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + u64::from(self.next_u32()) % (hi - lo + 1)
    }
}

/// Syntetyczne nagranie mono.
struct Rec {
    sr: u32,
    s: Vec<f32>,
    rng: Lcg,
}

impl Rec {
    fn new(sr: u32) -> Self {
        Self {
            sr,
            s: Vec::new(),
            rng: Lcg(0x5EED),
        }
    }

    fn frames(&self, secs: f64) -> usize {
        (secs * f64::from(self.sr)).round() as usize
    }

    fn secs(&self) -> f64 {
        self.s.len() as f64 / f64::from(self.sr)
    }

    fn silence(&mut self, secs: f64) -> &mut Self {
        let n = self.frames(secs);
        self.s.extend(std::iter::repeat_n(0.0, n));
        self
    }

    /// Ton z łagodnym narastaniem i wygaszaniem (`fade` s).
    fn tone(&mut self, secs: f64, freq: f64, amp: f64, fade: f64) -> &mut Self {
        let n = self.frames(secs);
        let nf = self.frames(fade).max(1) as f64;
        let sr = f64::from(self.sr);
        for i in 0..n {
            let t = i as f64 / sr;
            let edge = (i as f64 / nf).min((n - i) as f64 / nf).min(1.0);
            self.s.push((amp * edge * (TAU * freq * t).sin()) as f32);
        }
        self
    }

    /// „Słowo”: ton z harmonicznymi, modulacją sylab i narastaniem/wygaszaniem 20 ms.
    fn word(&mut self, secs: f64, amp: f64) -> &mut Self {
        let n = self.frames(secs);
        let nf = self.frames(0.02).max(1) as f64;
        let sr = f64::from(self.sr);
        let f = 180.0 + 40.0 * self.rng.unit();
        for i in 0..n {
            let t = i as f64 / sr;
            let edge = (i as f64 / nf).min((n - i) as f64 / nf).min(1.0);
            let syllables = 0.75 + 0.25 * (TAU * 4.0 * t).sin();
            let wave = ((TAU * f * t).sin()
                + 0.5 * (TAU * 2.0 * f * t).sin()
                + 0.25 * (TAU * 3.0 * f * t).sin())
                / 1.3;
            self.s.push((amp * edge * syllables * wave) as f32);
        }
        self
    }

    /// `count` słów po `word` s rozdzielonych przerwami `gap` s (bez przerwy na końcu).
    fn words(&mut self, count: usize, word: f64, gap: f64, amp: f64) -> &mut Self {
        for i in 0..count {
            if i > 0 {
                self.silence(gap);
            }
            self.word(word, amp);
        }
        self
    }

    /// Krótki impuls (trzask) o czasie `secs`.
    fn click(&mut self, secs: f64, amp: f32) -> &mut Self {
        let n = self.frames(secs).max(1);
        self.s.extend(std::iter::repeat_n(amp, n));
        self
    }

    /// Szum biały o zadanym RMS (dBFS) wstawiony na `secs` s.
    fn noise(&mut self, secs: f64, rms_db: f64) -> &mut Self {
        let n = self.frames(secs);
        let a = 10f64.powf(rms_db / 20.0) * 3f64.sqrt();
        for _ in 0..n {
            let v = a * (2.0 * self.rng.unit() - 1.0);
            self.s.push(v as f32);
        }
        self
    }

    /// Dodaje szum biały o zadanym RMS (dBFS) do całego nagrania.
    fn add_noise(&mut self, rms_db: f64) -> &mut Self {
        let a = 10f64.powf(rms_db / 20.0) * 3f64.sqrt();
        for i in 0..self.s.len() {
            let v = a * (2.0 * self.rng.unit() - 1.0);
            self.s[i] += v as f32;
        }
        self
    }

    fn gain(&mut self, db: f64) -> &mut Self {
        let g = 10f64.powf(db / 20.0) as f32;
        for v in &mut self.s {
            *v *= g;
        }
        self
    }

    /// Obwiednia RMS w dBFS z oknem `window_ms` (jak `PeakCache` dla 10 ms).
    fn envelope(&self, window_ms: f64) -> LevelEnvelope {
        let wf = ((f64::from(self.sr) * window_ms / 1000.0).round() as usize).max(1);
        let db = self
            .s
            .chunks(wf)
            .map(|c| {
                let sum: f64 = c.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
                rms_to_db((sum / c.len() as f64).sqrt() as f32)
            })
            .collect();
        LevelEnvelope::new(db, wf as u32, self.sr, self.s.len() as u64)
    }
}

/// Niezmienniki każdej segmentacji: pełne pokrycie, bez dziur, naprzemienne rodzaje.
fn check_invariants(s: &Segmentation) {
    let segs = s.segments();
    if s.total_frames() == 0 {
        assert!(segs.is_empty());
        return;
    }
    assert!(!segs.is_empty(), "brak odcinków dla niepustego nagrania");
    assert_eq!(segs[0].start, 0);
    assert_eq!(segs[segs.len() - 1].end, s.total_frames());
    for g in segs {
        assert!(g.start < g.end, "pusty odcinek {g:?}");
    }
    for w in segs.windows(2) {
        assert_eq!(w[0].end, w[1].start, "dziura lub nakładka: {w:?}");
        assert_ne!(
            w[0].kind, w[1].kind,
            "dwa sąsiednie odcinki tego samego rodzaju"
        );
    }
}

fn pauses_secs(s: &Segmentation) -> Vec<(f64, f64)> {
    let sr = s.sample_rate();
    s.pauses()
        .map(|p| (p.start_secs(sr), p.end_secs(sr)))
        .collect()
}

#[track_caller]
fn assert_pauses(s: &Segmentation, expected: &[(f64, f64)], tol: f64) {
    check_invariants(s);
    let got = pauses_secs(s);
    assert_eq!(
        got.len(),
        expected.len(),
        "liczba pauz: {got:?} vs {expected:?}"
    );
    for (g, e) in got.iter().zip(expected) {
        assert!(
            (g.0 - e.0).abs() <= tol && (g.1 - e.1).abs() <= tol,
            "pauza {g:?} zamiast {e:?} (tolerancja {tol} s)"
        );
    }
}

fn kinds(s: &Segmentation) -> Vec<SegmentKind> {
    s.segments().iter().map(|g| g.kind).collect()
}

const PAD: f64 = 0.05;
const AMP: f64 = 0.3;
/// Tolerancja granic: jedno okno 10 ms + narastanie/wygaszanie dźwięku.
const TOL: f64 = 0.025;

fn defaults() -> SilenceParams {
    SilenceParams::default()
}

#[test]
fn defaults_are_documented_values() {
    let p = SilenceParams::default();
    assert_eq!(
        p.threshold,
        Threshold::Relative {
            offset_db: -30.0,
            floor_db: -60.0
        }
    );
    assert_eq!(p.hysteresis_db, 3.0);
    assert_eq!(p.min_silence_secs, 0.5);
    assert_eq!(p.min_sound_secs, 0.05);
    assert_eq!(p.padding_secs, 0.05);
}

#[test]
fn fixture_layout_tone_between_short_silences() {
    // Ten sam układ co tp-audio/tests/fixtures/tone.*: 0,25 s ciszy, 1 s 440 Hz, 0,25 s ciszy.
    let mut r = Rec::new(44_100);
    r.silence(0.25).tone(1.0, 440.0, 0.5, 0.005).silence(0.25);
    let env = r.envelope(10.0);
    assert_eq!(env.window_frames(), 441);

    // Domyślnie (min 0,5 s) krótkie cisze na brzegach nie są pauzami.
    let s = env.detect(&defaults());
    check_invariants(&s);
    assert_eq!(kinds(&s), vec![SegmentKind::Sound]);

    let p = SilenceParams {
        min_silence_secs: 0.2,
        ..defaults()
    };
    let s = env.detect(&p);
    assert_pauses(&s, &[(0.0, 0.25 - PAD), (1.25 + PAD, 1.5)], 0.015);
    assert_eq!(s.segments()[2].end, r.s.len() as u64);
}

#[test]
fn leading_and_trailing_silence_are_pauses_without_edge_padding() {
    let mut r = Rec::new(44_100);
    r.silence(1.0).words(4, 0.35, 0.15, AMP).silence(1.5);
    let speech_end = 1.0 + 4.0 * 0.35 + 3.0 * 0.15;
    let s = r.envelope(10.0).detect(&defaults());
    assert_pauses(&s, &[(0.0, 1.0 - PAD), (speech_end + PAD, r.secs())], TOL);
    assert_eq!(s.segments()[0].start, 0);
    assert_eq!(s.segments().last().map(|g| g.end), Some(r.s.len() as u64));
    assert_eq!(
        kinds(&s),
        vec![SegmentKind::Pause, SegmentKind::Sound, SegmentKind::Pause]
    );
}

#[test]
fn short_gaps_between_words_are_not_pauses() {
    let mut r = Rec::new(44_100);
    r.words(5, 0.3, 0.15, AMP);
    let p1 = r.secs();
    r.silence(1.0).words(4, 0.25, 0.25, AMP);
    // 0,45 s – tuż poniżej minimum 0,5 s: to jeszcze nie pauza.
    r.silence(0.45).words(2, 0.3, 0.1, AMP);
    let p2 = r.secs();
    r.silence(0.7).words(3, 0.3, 0.2, AMP);

    let s = r.envelope(10.0).detect(&defaults());
    assert_pauses(
        &s,
        &[(p1 + PAD, p1 + 1.0 - PAD), (p2 + PAD, p2 + 0.7 - PAD)],
        TOL,
    );

    // Krótsze minimum (jak „Wykryj części”, 0,3 s) łapie też przerwę 0,45 s, ale nie 0,25 s.
    let s = r.envelope(10.0).detect(&SilenceParams {
        min_silence_secs: 0.3,
        ..defaults()
    });
    check_invariants(&s);
    assert_eq!(s.pause_count(), 3);
}

#[test]
fn background_noise_with_default_params() {
    let mut r = Rec::new(48_000);
    r.words(3, 0.3, 0.12, AMP);
    let p1 = r.secs();
    r.silence(1.2).words(3, 0.3, 0.12, AMP);
    let p2 = r.secs();
    r.silence(0.8).words(2, 0.3, 0.12, AMP);
    r.add_noise(-50.0);

    let env = r.envelope(10.0);
    let s = env.detect(&defaults());
    assert!(
        s.threshold_db() > -50.0,
        "próg {} pod szumem",
        s.threshold_db()
    );
    assert_pauses(
        &s,
        &[(p1 + PAD, p1 + 1.2 - PAD), (p2 + PAD, p2 + 0.8 - PAD)],
        TOL,
    );
}

#[test]
fn loud_noise_needs_a_less_sensitive_threshold() {
    let mut r = Rec::new(44_100);
    r.words(3, 0.3, 0.12, AMP);
    let p1 = r.secs();
    r.silence(1.0).words(3, 0.3, 0.12, AMP);
    r.add_noise(-35.0);
    let env = r.envelope(10.0);
    let expected = [(p1 + PAD, p1 + 1.0 - PAD)];

    // Domyślny próg leży poniżej szumu: brak pauz (cały plik to dźwięk).
    let s = env.detect(&defaults());
    check_invariants(&s);
    assert_eq!(s.pause_count(), 0);

    // Mniej czuły próg względny albo bezwzględny wyżej niż szum: pauza znaleziona.
    let rel = SilenceParams {
        threshold: Threshold::Relative {
            offset_db: -16.0,
            floor_db: -60.0,
        },
        ..defaults()
    };
    assert_pauses(&env.detect(&rel), &expected, TOL);
    let abs = SilenceParams {
        threshold: Threshold::Absolute { db: -30.0 },
        ..defaults()
    };
    assert_pauses(&env.detect(&abs), &expected, TOL);
}

#[test]
fn clicks_and_short_noise_bursts_do_not_split_a_pause() {
    let mut r = Rec::new(44_100);
    r.words(3, 0.3, 0.1, AMP);
    let p1 = r.secs();
    r.silence(0.6)
        .click(0.003, 0.9)
        .silence(0.6)
        .noise(0.025, -20.0)
        .silence(0.6);
    let p1_end = r.secs();
    r.words(3, 0.3, 0.1, AMP);

    let s = r.envelope(10.0).detect(&defaults());
    assert_pauses(&s, &[(p1 + PAD, p1_end - PAD)], TOL);

    // Bez pochłaniania krótkich dźwięków trzask i szum dzielą pauzę na trzy.
    let s = r.envelope(10.0).detect(&SilenceParams {
        min_sound_secs: 0.0,
        ..defaults()
    });
    check_invariants(&s);
    assert_eq!(s.pause_count(), 3);
}

#[test]
fn noise_hovering_at_threshold_stays_one_pause() {
    // Szum, którego poziom co 80 ms skacze o ±1,5 dB wokół progu.
    let mut r = Rec::new(44_100);
    r.words(3, 0.3, 0.1, AMP);
    let p1 = r.secs();
    for i in 0..16 {
        let level = if i % 2 == 0 { -41.5 } else { -38.5 };
        r.noise(0.08, level);
    }
    r.words(3, 0.3, 0.1, AMP);
    let abs = |hysteresis_db| SilenceParams {
        threshold: Threshold::Absolute { db: -40.0 },
        hysteresis_db,
        ..defaults()
    };
    let env = r.envelope(10.0);
    let s = env.detect(&abs(3.0));
    assert_pauses(&s, &[(p1 + PAD, p1 + 1.28 - PAD)], TOL);
    // Bez histerezy pauza się rwie (krótkie odcinki ciszy < 0,5 s).
    assert_eq!(env.detect(&abs(0.0)).pause_count(), 0);
}

#[test]
fn relative_threshold_does_not_depend_on_recording_gain() {
    let mut r = Rec::new(44_100);
    r.silence(0.8).words(4, 0.3, 0.12, AMP);
    let p1 = r.secs();
    r.silence(1.0).words(4, 0.3, 0.12, AMP).silence(0.9);
    let total = r.secs();
    let expected = [
        (0.0, 0.8 - PAD),
        (p1 + PAD, p1 + 1.0 - PAD),
        (total - 0.9 + PAD, total),
    ];

    for gain in [0.0, -10.0, -20.0, 6.0] {
        let mut g = Rec::new(r.sr);
        g.s.clone_from(&r.s);
        g.gain(gain);
        let s = g.envelope(10.0).detect(&defaults());
        assert_pauses(&s, &expected, TOL);
    }
}

#[test]
fn quiet_recording_absolute_vs_relative() {
    // Nagranie bardzo ciche (mowa ok. -45 dBFS) z szumem -85 dBFS.
    let mut r = Rec::new(22_050);
    r.words(3, 0.3, 0.1, AMP);
    let p1 = r.secs();
    r.silence(1.0).words(3, 0.3, 0.1, AMP);
    r.gain(-30.0).add_noise(-85.0);
    let env = r.envelope(10.0);

    // Bezwzględny próg -40 dBFS: wszystko jest „ciszą”, jedna pauza na cały plik.
    let abs = env.detect(&SilenceParams {
        threshold: Threshold::Absolute { db: -40.0 },
        ..defaults()
    });
    check_invariants(&abs);
    assert_eq!(kinds(&abs), vec![SegmentKind::Pause]);

    // Względny (podłoga -60 dBFS): pauza między słowami znaleziona poprawnie.
    let rel = env.detect(&defaults());
    assert_eq!(
        rel.threshold_db(),
        -60.0,
        "próg powinien oprzeć się o podłogę"
    );
    assert_pauses(&rel, &[(p1 + PAD, p1 + 1.0 - PAD)], TOL);

    // Niższa podłoga pozwala zejść z progiem pod sam szum.
    let low = env.detect(&SilenceParams {
        threshold: Threshold::Relative {
            offset_db: -35.0,
            floor_db: -90.0,
        },
        ..defaults()
    });
    assert!(low.threshold_db() < -75.0);
    assert_pauses(&low, &[(p1 + PAD, p1 + 1.0 - PAD)], TOL);
}

#[test]
fn sample_rates_and_window_lengths() {
    for sr in [
        8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 96_000,
    ] {
        let mut r = Rec::new(sr);
        r.silence(0.6).words(3, 0.3, 0.12, AMP);
        let p1 = r.secs();
        r.silence(1.0).words(3, 0.3, 0.12, AMP);
        // Cisza na końcu krótsza niż minimum: zostaje w ostatnim fragmencie.
        r.silence(0.4);
        let expected = [(0.0, 0.6 - PAD), (p1 + PAD, p1 + 1.0 - PAD)];
        for window_ms in [5.0, 10.0, 20.0, 23.0] {
            let env = r.envelope(window_ms);
            let s = env.detect(&defaults());
            let tol = window_ms / 1000.0 + 0.02;
            assert_pauses(&s, &expected, tol);
            assert_eq!(
                s.segments().last().map(|g| g.kind),
                Some(SegmentKind::Sound)
            );
            assert_eq!(
                s.total_frames(),
                r.s.len() as u64,
                "sr {sr}, okno {window_ms}"
            );
        }
    }
}

#[test]
fn recordings_without_silence() {
    let mut tone = Rec::new(44_100);
    tone.tone(3.0, 440.0, 0.5, 0.005);
    let s = tone.envelope(10.0).detect(&defaults());
    check_invariants(&s);
    assert_eq!(kinds(&s), vec![SegmentKind::Sound]);

    let mut speech = Rec::new(44_100);
    speech.words(25, 0.3, 0.2, AMP);
    let s = speech.envelope(10.0).detect(&defaults());
    check_invariants(&s);
    assert_eq!(kinds(&s), vec![SegmentKind::Sound]);

    // Sam równy szum (bez mowy) nie ma pauz w trybie względnym.
    let mut noise = Rec::new(44_100);
    noise.noise(2.0, -40.0);
    let s = noise.envelope(10.0).detect(&defaults());
    check_invariants(&s);
    assert_eq!(kinds(&s), vec![SegmentKind::Sound]);
}

#[test]
fn recordings_of_only_silence() {
    let one_pause = |r: &Rec, p: &SilenceParams| {
        let s = r.envelope(10.0).detect(p);
        check_invariants(&s);
        assert_eq!(
            s.segments(),
            &[Segment {
                kind: SegmentKind::Pause,
                start: 0,
                end: r.s.len() as u64
            }]
        );
    };
    let mut zeros = Rec::new(44_100);
    zeros.silence(3.0);
    one_pause(&zeros, &defaults());
    one_pause(
        &zeros,
        &SilenceParams {
            threshold: Threshold::Absolute { db: -50.0 },
            ..defaults()
        },
    );
    assert_eq!(zeros.envelope(10.0).reference_db(-60.0), None);

    let mut hiss = Rec::new(48_000);
    hiss.noise(2.5, -80.0);
    one_pause(&hiss, &defaults());

    // Cisza krótsza niż minimum to nie pauza – cały plik jest jednym fragmentem.
    let mut short = Rec::new(44_100);
    short.silence(0.3);
    let s = short.envelope(10.0).detect(&defaults());
    check_invariants(&s);
    assert_eq!(kinds(&s), vec![SegmentKind::Sound]);
}

#[test]
fn lengths_not_multiple_of_window() {
    // 2,3456 s przy 44,1 kHz: ostatnie okno jest niepełne.
    let mut r = Rec::new(44_100);
    r.words(2, 0.3, 0.1, AMP).silence(1.6456);
    let total = r.s.len() as u64;
    assert_ne!(total % 441, 0);
    let s = r.envelope(10.0).detect(&defaults());
    check_invariants(&s);
    let last = s.segments().last().copied().expect("ostatni odcinek");
    assert!(last.is_pause());
    assert_eq!(last.end, total);
}

#[test]
fn segment_lookup_and_lengths_for_pause_editing() {
    let mut r = Rec::new(44_100);
    r.words(2, 0.3, 0.1, AMP);
    let p1 = r.secs();
    r.silence(2.0).words(2, 0.3, 0.1, AMP);
    let s = r.envelope(10.0).detect(&defaults());
    check_invariants(&s);
    let sr = s.sample_rate();
    let mid = ((p1 + 1.0) * f64::from(sr)) as u64;
    let idx = s.index_at(mid).expect("indeks pauzy");
    let pause = s.segments()[idx];
    assert!(pause.is_pause());
    assert_eq!(s.segment_at(mid), Some(&pause));
    let expected_ms = ((2.0 - 2.0 * PAD) * 1000.0) as i64;
    assert!((pause.duration_ms(sr) as i64 - expected_ms).abs() <= 25);
    assert_eq!(s.index_at(s.total_frames()), None);
}

#[test]
fn randomized_envelopes_keep_invariants() {
    let mut rng = Lcg(42);
    for _ in 0..400 {
        let sr = [8_000, 22_050, 44_100, 48_000, 96_000][rng.range(0, 4) as usize];
        let wf = rng.range(1, 2_000) as u32;
        let mut db = Vec::new();
        for _ in 0..rng.range(0, 40) {
            let level = if rng.unit() < 0.1 {
                f32::NAN
            } else {
                (-120.0 + 120.0 * rng.unit()) as f32
            };
            let n = rng.range(1, 200) as usize;
            db.extend(std::iter::repeat_n(level, n));
        }
        let windows = db.len() as u64;
        // Liczba ramek czasem nie pasuje do liczby okien (za dużo / za mało okien).
        let total = match rng.range(0, 3) {
            0 => windows * u64::from(wf),
            1 => (windows * u64::from(wf)).saturating_sub(rng.range(0, u64::from(wf))),
            2 => windows * u64::from(wf) / 2,
            _ => windows * u64::from(wf) + rng.range(0, 100_000),
        };
        let threshold = if rng.unit() < 0.5 {
            Threshold::Absolute {
                db: (-100.0 + 90.0 * rng.unit()) as f32,
            }
        } else {
            Threshold::Relative {
                offset_db: (-50.0 * rng.unit()) as f32,
                floor_db: (-110.0 + 60.0 * rng.unit()) as f32,
            }
        };
        let params = SilenceParams {
            threshold,
            hysteresis_db: (6.0 * rng.unit()) as f32,
            min_silence_secs: 2.0 * rng.unit(),
            min_sound_secs: 0.2 * rng.unit(),
            padding_secs: 0.3 * rng.unit(),
        };
        let env = LevelEnvelope::new(db, wf, sr, total);
        let s = env.detect(&params);
        check_invariants(&s);
        let min_frames = (params.min_silence_secs * f64::from(sr)).round() as u64;
        for p in s.pauses() {
            assert!(p.len_frames() * 2 >= min_frames, "pauza {p:?} < min/2");
        }
    }
}

#[test]
fn higher_threshold_never_removes_pause_frames() {
    // Bez zwężenia: zbiór ramek pauz rośnie monotonicznie z progiem.
    let mut rng = Lcg(7);
    for _ in 0..100 {
        let mut db = Vec::new();
        for _ in 0..rng.range(1, 60) {
            let level = (-90.0 + 85.0 * rng.unit()) as f32;
            db.extend(std::iter::repeat_n(level, rng.range(1, 120) as usize));
        }
        let total = db.len() as u64 * 100;
        let env = LevelEnvelope::new(db, 100, 10_000, total);
        let params = |db: f32| SilenceParams {
            threshold: Threshold::Absolute { db },
            hysteresis_db: 2.0,
            padding_secs: 0.0,
            ..defaults()
        };
        let mut prev: Option<Segmentation> = None;
        for t in [-80.0, -60.0, -45.0, -30.0, -15.0] {
            let s = env.detect(&params(t));
            check_invariants(&s);
            if let Some(prev) = &prev {
                for p in prev.pauses() {
                    for f in [p.start, (p.start + p.end) / 2, p.end - 1] {
                        assert!(
                            s.segment_at(f).is_some_and(Segment::is_pause),
                            "ramka {f} przestała być pauzą przy progu {t}"
                        );
                    }
                }
            }
            prev = Some(s);
        }
    }
}

/// 60-minutowe nagranie: detekcja przy kilku progach daje pauzy. Czas (< 100 ms, §12)
/// mierzy osobny przebieg `tests/perf_budgets.rs` (`#[ignore]`, `scripts\perf-budgets.ps1`).
#[test]
fn sixty_minute_file_redetects() {
    // 60 min po 10 ms = 360 000 okien; zmiana suwaka = tylko `detect`.
    let mut rng = Lcg(99);
    let mut db = Vec::with_capacity(360_000);
    while db.len() < 360_000 {
        let speech = rng.range(50, 800) as usize;
        for _ in 0..speech {
            db.push((-30.0 + 20.0 * rng.unit()) as f32);
        }
        let pause = rng.range(10, 300) as usize;
        for _ in 0..pause {
            db.push((-75.0 + 10.0 * rng.unit()) as f32);
        }
    }
    db.truncate(360_000);
    let env = LevelEnvelope::new(db, 441, 44_100, 360_000 * 441);

    for offset in [-20.0, -25.0, -30.0, -35.0, -40.0] {
        let s = env.detect(&SilenceParams {
            threshold: Threshold::Relative {
                offset_db: offset,
                floor_db: -60.0,
            },
            ..defaults()
        });
        assert!(s.pause_count() > 0, "próg {offset}: brak pauz");
        assert_eq!(s.segments().last().map(|x| x.end), Some(360_000 * 441));
    }
}
