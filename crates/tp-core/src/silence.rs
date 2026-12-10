//! Detekcja ciszy: podział nagrania na pauzy i fragmenty z dźwiękiem (PLAN.md §3.3).
//!
//! Wejście to obwiednia głośności: RMS kolejnych okien (zwykle ~10 ms z
//! `tp_audio::PeakCache::rms_db`) w dBFS. Moduł nie zależy od `tp-audio`, więc
//! wystarczy przekazać wektor dB, długość okna w ramkach, częstotliwość próbkowania
//! i liczbę ramek nagrania.
//!
//! [`LevelEnvelope`] liczy się raz na plik (posortowana kopia poziomów do progu
//! względnego), a [`LevelEnvelope::detect`] jest liniowe i tanie, więc zmiana suwaka
//! czułości tylko przelicza segmentację.
//!
//! Algorytm [`LevelEnvelope::detect`]:
//! 1. Próg efektywny: bezwzględny (dBFS) albo względny (percentyl 95 głośnych okien +
//!    przesunięcie, nie niżej niż `floor_db`).
//! 2. Klasyfikacja okien z histerezą: cisza zaczyna się poniżej progu, kończy dopiero
//!    przy poziomie ≥ próg + `hysteresis_db` (szum tła wokół progu nie rwie pauzy).
//! 3. Krótkie „wyskoki” dźwięku (< `min_sound_secs`, np. trzaski) obok ciszy stają się ciszą.
//! 4. Cisza trwająca co najmniej `min_silence_secs` to pauza, krótsza (przerwy między
//!    słowami) należy do fragmentu z dźwiękiem.
//! 5. Pauza jest zwężana o `padding_secs` od strony sąsiedniego dźwięku, żeby skracanie
//!    pauzy w Fazie 3 nie obcinało wybrzmienia ani ataku słów. Na brzegach pliku bez zwężania.
//!
//! Wynik ([`Segmentation`]) to naprzemienna lista odcinków `[start, end)` w ramkach
//! źródła, pokrywająca całe nagranie bez dziur i nakładek.

/// Najniższy poziom w dBFS (zgodny z `tp_audio::peaks::MIN_DB`); NaN w danych też tu trafia.
pub const MIN_DB: f32 = -120.0;

/// Percentyl głośności nagrania, względem którego liczony jest próg względny.
pub const REFERENCE_PERCENTILE: f64 = 0.95;

/// Sposób wyznaczania progu ciszy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Threshold {
    /// Stały próg w dBFS: okno poniżej `db` jest ciszą.
    Absolute { db: f32 },
    /// Próg względem głośności nagrania: `poziom odniesienia + offset_db` (offset ujemny),
    /// ale nie niżej niż `floor_db`. Poziom odniesienia to percentyl
    /// [`REFERENCE_PERCENTILE`] okien głośniejszych niż `floor_db`. Ten sam materiał
    /// nagrany ciszej lub głośniej daje ten sam podział.
    Relative { offset_db: f32, floor_db: f32 },
}

impl Default for Threshold {
    fn default() -> Self {
        Threshold::Relative {
            offset_db: -30.0,
            floor_db: -60.0,
        }
    }
}

/// Parametry detekcji. Czasy w sekundach, przeliczane na ramki dla danego nagrania.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilenceParams {
    pub threshold: Threshold,
    /// O ile dB powyżej progu musi wzrosnąć poziom, żeby cisza się skończyła (≥ 0).
    pub hysteresis_db: f32,
    /// Minimalna długość ciszy, żeby była pauzą (mierzona przed zwężeniem `padding_secs`).
    pub min_silence_secs: f64,
    /// Dźwięk krótszy niż to, otoczony ciszą, jest traktowany jak cisza (trzaski, stuki).
    pub min_sound_secs: f64,
    /// Zwężenie pauzy od strony dźwięku (każda strona osobno).
    pub padding_secs: f64,
}

impl Default for SilenceParams {
    fn default() -> Self {
        Self {
            threshold: Threshold::default(),
            hysteresis_db: 3.0,
            min_silence_secs: 0.5,
            min_sound_secs: 0.05,
            padding_secs: 0.05,
        }
    }
}

/// Rodzaj odcinka.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SegmentKind {
    /// Fragment z dźwiękiem (w tym krótkie przerwy między słowami).
    Sound,
    /// Pauza (cisza dłuższa niż minimalna długość ciszy).
    Pause,
}

/// Odcinek nagrania `[start, end)` w ramkach źródła (oryginalna częstotliwość).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Segment {
    pub kind: SegmentKind,
    pub start: u64,
    pub end: u64,
}

impl Segment {
    pub fn is_pause(&self) -> bool {
        self.kind == SegmentKind::Pause
    }

    /// Długość w ramkach.
    pub fn len_frames(&self) -> u64 {
        self.end - self.start
    }

    pub fn contains(&self, frame: u64) -> bool {
        (self.start..self.end).contains(&frame)
    }

    pub fn start_secs(&self, sample_rate: u32) -> f64 {
        self.start as f64 / f64::from(sample_rate.max(1))
    }

    pub fn end_secs(&self, sample_rate: u32) -> f64 {
        self.end as f64 / f64::from(sample_rate.max(1))
    }

    pub fn duration_secs(&self, sample_rate: u32) -> f64 {
        self.len_frames() as f64 / f64::from(sample_rate.max(1))
    }

    /// Długość w milisekundach (zaokrąglona), np. do etykiety pod widmem.
    pub fn duration_ms(&self, sample_rate: u32) -> u64 {
        let sr = u64::from(sample_rate.max(1));
        (self.len_frames() * 1000 + sr / 2) / sr
    }
}

/// Obwiednia głośności nagrania gotowa do (wielokrotnej) detekcji ciszy.
#[derive(Clone, Debug)]
pub struct LevelEnvelope {
    db: Vec<f32>,
    /// Te same poziomy posortowane rosnąco (próg względny bez sortowania przy każdym suwaku).
    sorted: Vec<f32>,
    window_frames: u32,
    sample_rate: u32,
    total_frames: u64,
}

impl LevelEnvelope {
    /// Tworzy obwiednię z poziomów okien w dBFS.
    ///
    /// Okno `i` obejmuje ramki `[i·window_frames, (i+1)·window_frames)`, ucięte do
    /// `total_frames`. Nadmiarowe okna są pomijane; jeśli okien jest za mało, ostatni
    /// odcinek sięga do `total_frames`. NaN liczy się jak [`MIN_DB`]. Zerowe
    /// `window_frames`/`sample_rate` są zamieniane na 1 (zamiast paniki).
    pub fn new(mut db: Vec<f32>, window_frames: u32, sample_rate: u32, total_frames: u64) -> Self {
        for v in &mut db {
            if v.is_nan() {
                *v = MIN_DB;
            }
        }
        let window_frames = window_frames.max(1);
        let used = total_frames.div_ceil(u64::from(window_frames));
        if (db.len() as u64) > used {
            db.truncate(used as usize);
        }
        let mut sorted = db.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        Self {
            db,
            sorted,
            window_frames,
            sample_rate: sample_rate.max(1),
            total_frames,
        }
    }

    /// Jak [`LevelEnvelope::new`], ale z liniowego RMS (0..=1 dla pełnej skali).
    pub fn from_rms(
        rms: impl IntoIterator<Item = f32>,
        window_frames: u32,
        sample_rate: u32,
        total_frames: u64,
    ) -> Self {
        let db = rms.into_iter().map(rms_to_db).collect();
        Self::new(db, window_frames, sample_rate, total_frames)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn window_frames(&self) -> u32 {
        self.window_frames
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Poziomy okien w dBFS (po odrzuceniu nadmiarowych okien i NaN).
    pub fn levels_db(&self) -> &[f32] {
        &self.db
    }

    /// Poziom odniesienia progu względnego: percentyl [`REFERENCE_PERCENTILE`] okien
    /// głośniejszych niż `floor_db`. `None`, gdy takich okien nie ma (sama cisza).
    pub fn reference_db(&self, floor_db: f32) -> Option<f32> {
        let start = self.sorted.partition_point(|&v| v <= floor_db);
        let loud = &self.sorted[start..];
        if loud.is_empty() {
            return None;
        }
        let idx = ((loud.len() - 1) as f64 * REFERENCE_PERCENTILE).round() as usize;
        Some(loud[idx.min(loud.len() - 1)])
    }

    /// Próg w dBFS, który zostanie użyty dla danego ustawienia (np. do pokazania w UI).
    pub fn effective_threshold_db(&self, threshold: Threshold) -> f32 {
        match threshold {
            Threshold::Absolute { db } => db,
            Threshold::Relative {
                offset_db,
                floor_db,
            } => self
                .reference_db(floor_db)
                .map_or(floor_db, |r| (r + offset_db).max(floor_db)),
        }
    }

    /// Dzieli nagranie na pauzy i fragmenty z dźwiękiem. Koszt liniowy w liczbie okien.
    pub fn detect(&self, params: &SilenceParams) -> Segmentation {
        let threshold_db = self.effective_threshold_db(params.threshold);
        let mut out = Segmentation {
            sample_rate: self.sample_rate,
            total_frames: self.total_frames,
            threshold_db,
            segments: Vec::new(),
        };
        if self.total_frames == 0 {
            return out;
        }

        let upper = threshold_db + sanitize_db(params.hysteresis_db);
        let mut runs = self.classify(threshold_db, upper);

        let min_sound = self.secs_to_frames(params.min_sound_secs);
        absorb_short_sound(&mut runs, min_sound);

        let min_silence = self.secs_to_frames(params.min_silence_secs).max(1);
        let padding = self.secs_to_frames(params.padding_secs);
        out.segments = build_segments(&runs, min_silence, padding, self.total_frames);
        out
    }

    fn secs_to_frames(&self, secs: f64) -> u64 {
        if !secs.is_finite() || secs <= 0.0 {
            return 0;
        }
        (secs * f64::from(self.sample_rate)).round() as u64
    }

    /// Okna → naprzemienne odcinki (cisza/dźwięk) w ramkach, z histerezą.
    fn classify(&self, lower: f32, upper: f32) -> Vec<Run> {
        let wf = u64::from(self.window_frames);
        let mut runs: Vec<Run> = Vec::new();
        let mut silent = match self.db.first() {
            Some(&v) => v < lower,
            // Brak danych o głośności: odtwarzamy wszystko jak dźwięk.
            None => false,
        };
        for (i, &v) in self.db.iter().enumerate() {
            silent = if silent { v < upper } else { v < lower };
            let start = i as u64 * wf;
            let end = (start + wf).min(self.total_frames);
            push_run(&mut runs, silent, start, end);
        }
        // Brakujące okna na końcu: przedłużamy ostatni odcinek do końca nagrania.
        match runs.last_mut() {
            Some(last) => last.end = self.total_frames,
            None => runs.push(Run {
                silent: false,
                start: 0,
                end: self.total_frames,
            }),
        }
        runs
    }
}

/// Wynik detekcji: naprzemienne odcinki pokrywające `[0, total_frames)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Segmentation {
    sample_rate: u32,
    total_frames: u64,
    threshold_db: f32,
    segments: Vec<Segment>,
}

impl Segmentation {
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    pub fn pauses(&self) -> impl Iterator<Item = &Segment> + '_ {
        self.segments.iter().filter(|s| s.is_pause())
    }

    pub fn pause_count(&self) -> usize {
        self.pauses().count()
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Próg w dBFS użyty przy tej detekcji.
    pub fn threshold_db(&self) -> f32 {
        self.threshold_db
    }

    /// Indeks odcinka zawierającego ramkę (wyszukiwanie binarne); `None` poza nagraniem.
    pub fn index_at(&self, frame: u64) -> Option<usize> {
        let idx = self.segments.partition_point(|s| s.end <= frame);
        self.segments
            .get(idx)
            .filter(|s| s.contains(frame))
            .map(|_| idx)
    }

    /// Odcinek zawierający ramkę.
    pub fn segment_at(&self, frame: u64) -> Option<&Segment> {
        self.index_at(frame).map(|i| &self.segments[i])
    }
}

/// Odcinek roboczy przed zamianą na [`Segment`].
#[derive(Clone, Copy, Debug)]
struct Run {
    silent: bool,
    start: u64,
    end: u64,
}

impl Run {
    fn len(&self) -> u64 {
        self.end - self.start
    }
}

fn push_run(runs: &mut Vec<Run>, silent: bool, start: u64, end: u64) {
    if end <= start {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.silent == silent && last.end == start => last.end = end,
        _ => runs.push(Run { silent, start, end }),
    }
}

/// Krótki dźwięk sąsiadujący z ciszą zamienia w ciszę i scala odcinki.
fn absorb_short_sound(runs: &mut Vec<Run>, min_sound: u64) {
    if min_sound == 0 || runs.len() < 2 {
        return;
    }
    // Odcinki są naprzemienne, więc każdy sąsiad dźwięku jest ciszą.
    let mut merged: Vec<Run> = Vec::with_capacity(runs.len());
    for r in runs.iter() {
        let silent = r.silent || r.len() < min_sound;
        push_run(&mut merged, silent, r.start, r.end);
    }
    *runs = merged;
}

/// Zamienia odcinki ciszy na pauzy (z minimalną długością i zwężeniem) lub dźwięk.
fn build_segments(runs: &[Run], min_silence: u64, padding: u64, total: u64) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::with_capacity(runs.len());
    let mut push = |kind: SegmentKind, start: u64, end: u64| {
        if end <= start {
            return;
        }
        match out.last_mut() {
            Some(last) if last.kind == kind && last.end == start => last.end = end,
            _ => out.push(Segment { kind, start, end }),
        }
    };
    for r in runs {
        if !r.silent || r.len() < min_silence {
            push(SegmentKind::Sound, r.start, r.end);
            continue;
        }
        let pad_left = r.start > 0;
        let pad_right = r.end < total;
        let sides = u64::from(pad_left) + u64::from(pad_right);
        // Zwężenie nie zabiera więcej niż połowy pauzy, więc pauza nigdy nie znika.
        let pad = (r.len() / 2)
            .checked_div(sides)
            .map_or(0, |limit| padding.min(limit));
        let start = r.start + if pad_left { pad } else { 0 };
        let end = r.end - if pad_right { pad } else { 0 };
        push(SegmentKind::Sound, r.start, start);
        push(SegmentKind::Pause, start, end);
        push(SegmentKind::Sound, end, r.end);
    }
    out
}

fn sanitize_db(v: f32) -> f32 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

/// Liniowe RMS → dBFS, z dolnym ograniczeniem [`MIN_DB`].
pub fn rms_to_db(rms: f32) -> f32 {
    if rms.is_nan() || rms <= 0.0 {
        return MIN_DB;
    }
    (20.0 * rms.log10()).max(MIN_DB)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 1000;
    const WF: u32 = 10; // okno 10 ms przy 1 kHz

    /// Obwiednia z opisu: (liczba okien, poziom dB).
    fn env(parts: &[(usize, f32)]) -> LevelEnvelope {
        let db: Vec<f32> = parts
            .iter()
            .flat_map(|&(n, v)| std::iter::repeat_n(v, n))
            .collect();
        let total = db.len() as u64 * u64::from(WF);
        LevelEnvelope::new(db, WF, SR, total)
    }

    fn abs(db: f32) -> SilenceParams {
        SilenceParams {
            threshold: Threshold::Absolute { db },
            hysteresis_db: 0.0,
            min_silence_secs: 0.5,
            min_sound_secs: 0.0,
            padding_secs: 0.0,
        }
    }

    fn kinds(s: &Segmentation) -> Vec<(SegmentKind, u64, u64)> {
        s.segments()
            .iter()
            .map(|g| (g.kind, g.start, g.end))
            .collect()
    }

    use SegmentKind::{Pause as P, Sound as S};

    #[test]
    fn min_silence_is_inclusive() {
        // 50 okien = 500 ms = dokładnie minimum → pauza; 49 okien → nie.
        let e = env(&[
            (10, -10.0),
            (50, -80.0),
            (10, -10.0),
            (49, -80.0),
            (10, -10.0),
        ]);
        let s = e.detect(&abs(-40.0));
        assert_eq!(kinds(&s), vec![(S, 0, 100), (P, 100, 600), (S, 600, 1290)]);
    }

    #[test]
    fn padding_shrinks_only_sides_touching_sound() {
        let e = env(&[
            (60, -80.0),
            (20, -10.0),
            (60, -80.0),
            (20, -10.0),
            (60, -80.0),
        ]);
        let p = SilenceParams {
            padding_secs: 0.05,
            ..abs(-40.0)
        };
        let s = e.detect(&p);
        assert_eq!(
            kinds(&s),
            vec![
                (P, 0, 550),
                (S, 550, 850),
                (P, 850, 1350),
                (S, 1350, 1650),
                (P, 1650, 2200),
            ]
        );
    }

    #[test]
    fn padding_never_eats_whole_pause() {
        let e = env(&[(10, -10.0), (10, -80.0), (10, -10.0)]);
        let p = SilenceParams {
            min_silence_secs: 0.05,
            padding_secs: 1.0,
            ..abs(-40.0)
        };
        let s = e.detect(&p);
        assert_eq!(kinds(&s), vec![(S, 0, 125), (P, 125, 175), (S, 175, 300)]);
    }

    #[test]
    fn hysteresis_keeps_pause_when_level_hovers_at_threshold() {
        // Szum skacze między -42 a -38 dB przy progu -40.
        let mut parts = vec![(20, -10.0)];
        for _ in 0..20 {
            parts.push((3, -42.0));
            parts.push((3, -38.0));
        }
        parts.push((20, -10.0));
        let e = env(&parts);
        let without = e.detect(&abs(-40.0));
        assert_eq!(without.pause_count(), 0);
        let with = e.detect(&SilenceParams {
            hysteresis_db: 3.0,
            ..abs(-40.0)
        });
        assert_eq!(
            kinds(&with),
            vec![(S, 0, 200), (P, 200, 1400), (S, 1400, 1600)]
        );
    }

    #[test]
    fn short_sound_blip_inside_silence_is_absorbed() {
        let e = env(&[
            (10, -10.0),
            (40, -80.0),
            (2, -5.0),
            (40, -80.0),
            (10, -10.0),
        ]);
        assert_eq!(e.detect(&abs(-40.0)).pause_count(), 0);
        let s = e.detect(&SilenceParams {
            min_sound_secs: 0.05,
            ..abs(-40.0)
        });
        assert_eq!(kinds(&s), vec![(S, 0, 100), (P, 100, 920), (S, 920, 1020)]);
    }

    #[test]
    fn relative_threshold_follows_reference_and_floor() {
        let e = env(&[(90, -20.0), (10, -6.0), (100, -120.0)]);
        // Okna -120 są pod podłogą i nie wpływają na odniesienie.
        assert_eq!(e.reference_db(-60.0), Some(-6.0));
        let t = Threshold::Relative {
            offset_db: -30.0,
            floor_db: -60.0,
        };
        assert_eq!(e.effective_threshold_db(t), -36.0);
        let quiet = env(&[(100, -55.0)]);
        assert_eq!(quiet.effective_threshold_db(t), -60.0);
        let silent = env(&[(100, -120.0)]);
        assert_eq!(silent.reference_db(-60.0), None);
        assert_eq!(silent.effective_threshold_db(t), -60.0);
        assert_eq!(
            e.effective_threshold_db(Threshold::Absolute { db: -45.0 }),
            -45.0
        );
    }

    #[test]
    fn nan_levels_count_as_silence() {
        let mut db = vec![-10.0f32; 10];
        db.extend(std::iter::repeat_n(f32::NAN, 60));
        db.extend(std::iter::repeat_n(-10.0f32, 10));
        let e = LevelEnvelope::new(db, WF, SR, 800);
        assert_eq!(e.detect(&abs(-40.0)).pause_count(), 1);
    }

    #[test]
    fn window_count_mismatch_and_partial_last_window() {
        // Za dużo okien: nadmiar pomijany, koniec = total_frames.
        let e = LevelEnvelope::new(vec![-10.0; 100], WF, SR, 455);
        assert_eq!(e.levels_db().len(), 46);
        assert_eq!(kinds(&e.detect(&abs(-40.0))), vec![(S, 0, 455)]);
        // Za mało okien: ostatni odcinek przedłużony do końca.
        let e = LevelEnvelope::new(vec![-10.0; 10], WF, SR, 1000);
        assert_eq!(kinds(&e.detect(&abs(-40.0))), vec![(S, 0, 1000)]);
        // Brak okien.
        let e = LevelEnvelope::new(Vec::new(), WF, SR, 1000);
        assert_eq!(kinds(&e.detect(&abs(-40.0))), vec![(S, 0, 1000)]);
        // Puste nagranie.
        let e = LevelEnvelope::new(Vec::new(), WF, SR, 0);
        assert!(e.detect(&SilenceParams::default()).segments().is_empty());
    }

    #[test]
    fn zero_rates_do_not_panic() {
        let e = LevelEnvelope::new(vec![-80.0; 5], 0, 0, 5);
        let s = e.detect(&SilenceParams::default());
        assert_eq!(s.segments().len(), 1);
    }

    #[test]
    fn invalid_params_are_sanitized() {
        let e = env(&[(10, -10.0), (60, -80.0), (10, -10.0)]);
        let p = SilenceParams {
            threshold: Threshold::Absolute { db: -40.0 },
            hysteresis_db: f32::NAN,
            min_silence_secs: f64::NAN,
            min_sound_secs: -1.0,
            padding_secs: f64::INFINITY,
        };
        let s = e.detect(&p);
        assert_eq!(kinds(&s), vec![(S, 0, 100), (P, 100, 700), (S, 700, 800)]);
    }

    #[test]
    fn lookup_and_durations() {
        let e = env(&[(10, -10.0), (60, -80.0), (10, -10.0)]);
        let s = e.detect(&abs(-40.0));
        assert_eq!(s.index_at(0), Some(0));
        assert_eq!(s.index_at(99), Some(0));
        assert_eq!(s.index_at(100), Some(1));
        assert_eq!(s.index_at(799), Some(2));
        assert_eq!(s.index_at(800), None);
        let p = *s.segment_at(350).expect("odcinek w środku nagrania");
        assert!(p.is_pause());
        assert_eq!(p.duration_ms(SR), 600);
        assert!((p.start_secs(SR) - 0.1).abs() < 1e-9);
        assert!((p.end_secs(SR) - 0.7).abs() < 1e-9);
        assert!((p.duration_secs(SR) - 0.6).abs() < 1e-9);
    }

    #[test]
    fn rms_to_db_bounds() {
        assert_eq!(rms_to_db(0.0), MIN_DB);
        assert_eq!(rms_to_db(f32::NAN), MIN_DB);
        assert!((rms_to_db(1.0)).abs() < 1e-6);
        assert!((rms_to_db(0.1) + 20.0).abs() < 1e-4);
    }
}
