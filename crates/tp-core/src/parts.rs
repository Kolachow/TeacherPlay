//! Automatyczny podział nagrania na części zadania (PLAN.md §3.3 „Wykryj części”).
//!
//! Wejściem jest wynik detekcji ciszy ([`Segmentation`]). Krótkie pauzy (między zdaniami,
//! zwykle 0,3–1,2 s) zostają wewnątrz części, a pauza co najmniej
//! [`PartParams::min_gap_secs`] rozdziela zadania. Długości pauz są liczone w czasie
//! **źródła** (oryginalne nagranie): pominięcie albo zmiana długości pauzy przez
//! użytkownika nie zmienia podziału.
//!
//! Algorytm [`detect_parts`]:
//! 1. Fragmenty z dźwiękiem w kolejności; między sąsiednimi – przerwa (pauza) w ramkach.
//!    Pauzy na początku i końcu pliku nie są granicami (część zaczyna się od pierwszego
//!    dźwięku i kończy na ostatnim).
//! 2. Granica = przerwa ≥ `min_gap_secs`.
//! 3. Część krótsza niż `min_part_secs` (od pierwszego do ostatniego dźwięku) jest łączona
//!    z sąsiednią przez słabszą granicę (krótszą przerwę); najpierw najkrótsza część.
//! 4. Część dłuższa niż `max_part_secs` jest dzielona na najdłuższej przerwie wewnątrz,
//!    o ile obie strony mają co najmniej `min_part_secs` (rekurencyjnie).
//!
//! Wynik to lista [`Part`] w ramkach źródła – kotwice znaczników „Część N” to
//! [`Part::start`]. Funkcja jest czysta i tania (liniowa poza łączeniem, które działa na
//! liczbie części), więc podgląd przelicza się przy każdej zmianie progu ciszy.

use crate::silence::{Segment, Segmentation};

/// Parametry podziału. Czasy w sekundach, przeliczane na ramki dla danego nagrania.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartParams {
    /// Pauza co najmniej tak długa rozdziela części. Krótsze pauzy należą do części.
    pub min_gap_secs: f64,
    /// Najkrótsza część; krótsze (np. sam tytuł „Ćwiczenie 2”, trzask) łączą się z sąsiednią.
    pub min_part_secs: f64,
    /// Najdłuższa część; dłuższe są dzielone na najdłuższej pauzie wewnątrz.
    pub max_part_secs: f64,
}

/// Zakres przerwy między częściami dostępny w interfejsie (s).
pub const MIN_GAP_RANGE_SECS: std::ops::RangeInclusive<f64> = 0.3..=10.0;
/// Zakres minimalnej długości części dostępny w interfejsie (s).
pub const MIN_PART_RANGE_SECS: std::ops::RangeInclusive<f64> = 0.0..=60.0;

impl Default for PartParams {
    fn default() -> Self {
        Self {
            min_gap_secs: 2.0,
            min_part_secs: 3.0,
            max_part_secs: 300.0,
        }
    }
}

impl PartParams {
    /// Wartości poprawione do sensownych: NaN i liczby ujemne → domyślne / zero,
    /// `max_part_secs` nie mniejsze niż `min_part_secs`.
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        let fix = |v: f64, default: f64| {
            if v.is_finite() && v >= 0.0 {
                v
            } else {
                default
            }
        };
        let min_gap_secs = fix(self.min_gap_secs, d.min_gap_secs);
        let min_part_secs = fix(self.min_part_secs, d.min_part_secs);
        let max_part_secs = if self.max_part_secs.is_nan() || self.max_part_secs < 0.0 {
            d.max_part_secs
        } else {
            self.max_part_secs
        }
        .max(min_part_secs);
        Self {
            min_gap_secs,
            min_part_secs,
            max_part_secs,
        }
    }
}

/// Część zadania `[start, end)` w ramkach źródła: od początku pierwszego do końca
/// ostatniego fragmentu z dźwiękiem w części.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Part {
    pub start: u64,
    pub end: u64,
}

impl Part {
    pub fn len_frames(&self) -> u64 {
        self.end - self.start
    }

    pub fn duration_secs(&self, sample_rate: u32) -> f64 {
        self.len_frames() as f64 / f64::from(sample_rate.max(1))
    }
}

/// Części nagrania według wyniku detekcji ciszy.
pub fn detect_parts(segmentation: &Segmentation, params: &PartParams) -> Vec<Part> {
    parts_from_segments(segmentation.segments(), segmentation.sample_rate(), params)
}

/// To samo co [`detect_parts`], dla dowolnej listy odcinków (posortowanych, bez nakładek).
pub fn parts_from_segments(
    segments: &[Segment],
    sample_rate: u32,
    params: &PartParams,
) -> Vec<Part> {
    let p = params.sanitized();
    let sounds: Vec<Segment> = segments
        .iter()
        .filter(|s| !s.is_pause() && s.end > s.start)
        .copied()
        .collect();
    if sounds.is_empty() {
        return Vec::new();
    }
    let sr = f64::from(sample_rate.max(1));
    let to_frames = |secs: f64| (secs * sr).round().min(u64::MAX as f64) as u64;
    let min_gap = to_frames(p.min_gap_secs);
    let min_part = to_frames(p.min_part_secs);
    let max_part = to_frames(p.max_part_secs);

    // gaps[i] = przerwa między dźwiękiem i oraz i+1.
    let gaps: Vec<u64> = sounds
        .windows(2)
        .map(|w| w[1].start.saturating_sub(w[0].end))
        .collect();

    // Części jako zakresy indeksów dźwięków [a, b] (włącznie).
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut first = 0;
    for (i, &gap) in gaps.iter().enumerate() {
        if gap >= min_gap {
            ranges.push((first, i));
            first = i + 1;
        }
    }
    ranges.push((first, sounds.len() - 1));

    let len = |r: (usize, usize)| sounds[r.1].end - sounds[r.0].start;

    // Łączenie zbyt krótkich części przez słabszą granicę.
    while ranges.len() > 1 {
        let shortest = ranges
            .iter()
            .enumerate()
            .filter(|(_, &r)| len(r) < min_part)
            .min_by_key(|(i, &r)| (len(r), *i))
            .map(|(i, _)| i);
        let Some(i) = shortest else { break };
        // Granica przed częścią i to gaps[ranges[i].0 - 1], po niej – gaps[ranges[i].1].
        let merge_with_prev = if i == 0 {
            false
        } else if i == ranges.len() - 1 {
            true
        } else {
            gaps[ranges[i].0 - 1] <= gaps[ranges[i].1]
        };
        if merge_with_prev {
            ranges[i - 1].1 = ranges[i].1;
            ranges.remove(i);
        } else {
            ranges[i + 1].0 = ranges[i].0;
            ranges.remove(i);
        }
    }

    // Dzielenie zbyt długich części.
    let mut out = Vec::with_capacity(ranges.len());
    for r in ranges {
        split_long(r, &sounds, &gaps, min_part, max_part, &mut out);
    }
    out.into_iter()
        .map(|(a, b)| Part {
            start: sounds[a].start,
            end: sounds[b].end,
        })
        .collect()
}

/// Dzieli część `r` na najdłuższej przerwie wewnątrz, dopóki jest dłuższa niż `max_part`
/// i da się ją podzielić tak, by obie strony miały co najmniej `min_part`.
fn split_long(
    r: (usize, usize),
    sounds: &[Segment],
    gaps: &[u64],
    min_part: u64,
    max_part: u64,
    out: &mut Vec<(usize, usize)>,
) {
    let (a, b) = r;
    let total = sounds[b].end - sounds[a].start;
    if total <= max_part || a == b {
        out.push(r);
        return;
    }
    let mid = sounds[a].start + total / 2;
    // Przerwa k leży między dźwiękami k i k+1 (a ≤ k < b).
    let best = (a..b)
        .filter(|&k| {
            sounds[k].end - sounds[a].start >= min_part
                && sounds[b].end - sounds[k + 1].start >= min_part
        })
        .max_by(|&x, &y| {
            // Najdłuższa przerwa; przy remisie – bliżej środka części, potem wcześniejsza.
            let dist = |k: usize| sounds[k].end.abs_diff(mid);
            gaps[x]
                .cmp(&gaps[y])
                .then_with(|| dist(y).cmp(&dist(x)))
                .then_with(|| y.cmp(&x))
        });
    match best {
        Some(k) => {
            split_long((a, k), sounds, gaps, min_part, max_part, out);
            split_long((k + 1, b), sounds, gaps, min_part, max_part, out);
        }
        None => out.push(r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::silence::{LevelEnvelope, SegmentKind, SilenceParams, Threshold};

    const SR: u32 = 1000;

    /// Odcinki z opisu `(dźwięk?, sekundy)` przy 1000 ramek/s.
    fn segs(desc: &[(bool, f64)]) -> Vec<Segment> {
        let mut t = 0;
        desc.iter()
            .map(|&(sound, secs)| {
                let start = t;
                t += (secs * f64::from(SR)) as u64;
                Segment {
                    kind: if sound {
                        SegmentKind::Sound
                    } else {
                        SegmentKind::Pause
                    },
                    start,
                    end: t,
                }
            })
            .collect()
    }

    fn params(gap: f64, min: f64, max: f64) -> PartParams {
        PartParams {
            min_gap_secs: gap,
            min_part_secs: min,
            max_part_secs: max,
        }
    }

    fn starts(parts: &[Part]) -> Vec<u64> {
        parts.iter().map(|p| p.start).collect()
    }

    #[test]
    fn krotkie_pauzy_w_czesci_dlugie_rozdzielaja() {
        // Zadanie 1: dwa zdania z pauzą 0,8 s; przerwa 3 s; zadanie 2: zdania z pauzą 1 s.
        let s = segs(&[
            (true, 4.0),
            (false, 0.8),
            (true, 3.0),
            (false, 3.0),
            (true, 5.0),
            (false, 1.0),
            (true, 2.0),
        ]);
        let parts = parts_from_segments(&s, SR, &params(2.0, 1.0, 300.0));
        assert_eq!(
            parts,
            vec![
                Part {
                    start: 0,
                    end: 7800
                },
                Part {
                    start: 10_800,
                    end: 18_800
                }
            ]
        );
    }

    #[test]
    fn brak_pauz_to_jedna_czesc() {
        let s = segs(&[(true, 12.0)]);
        let parts = parts_from_segments(&s, SR, &PartParams::default());
        assert_eq!(
            parts,
            vec![Part {
                start: 0,
                end: 12_000
            }]
        );
    }

    #[test]
    fn same_pauzy_to_brak_czesci() {
        let s = segs(&[(false, 30.0)]);
        assert!(parts_from_segments(&s, SR, &PartParams::default()).is_empty());
        assert!(parts_from_segments(&[], SR, &PartParams::default()).is_empty());
    }

    #[test]
    fn pauzy_na_brzegach_nie_sa_granicami() {
        // Cisza 5 s na początku i 6 s na końcu: część od pierwszego do ostatniego dźwięku.
        let s = segs(&[
            (false, 5.0),
            (true, 4.0),
            (false, 0.5),
            (true, 4.0),
            (false, 6.0),
        ]);
        let parts = parts_from_segments(&s, SR, &PartParams::default());
        assert_eq!(
            parts,
            vec![Part {
                start: 5000,
                end: 13_500
            }]
        );
    }

    #[test]
    fn krotka_czesc_laczy_sie_przez_slabsza_granice() {
        // „Ćwiczenie 2” (1 s), przerwa 2,5 s, treść (10 s); przed tytułem przerwa 6 s.
        let s = segs(&[
            (true, 10.0),
            (false, 6.0),
            (true, 1.0),
            (false, 2.5),
            (true, 10.0),
        ]);
        let parts = parts_from_segments(&s, SR, &params(2.0, 3.0, 300.0));
        assert_eq!(
            starts(&parts),
            vec![0, 16_000],
            "tytuł dołączony do zadania 2"
        );
        assert_eq!(parts[1].end, 29_500);
    }

    #[test]
    fn krotka_czesc_na_brzegach() {
        // Trzask na początku (0,1 s) i na końcu – łączą się z jedyną sąsiednią częścią.
        let s = segs(&[
            (true, 0.1),
            (false, 4.0),
            (true, 8.0),
            (false, 5.0),
            (true, 8.0),
            (false, 4.0),
            (true, 0.1),
        ]);
        let parts = parts_from_segments(&s, SR, &params(2.0, 3.0, 300.0));
        assert_eq!(starts(&parts), vec![0, 17_100]);
        assert_eq!(parts[1].end, 29_200);
    }

    #[test]
    fn wszystkie_czesci_za_krotkie_daja_jedna() {
        let s = segs(&[
            (true, 0.5),
            (false, 3.0),
            (true, 0.5),
            (false, 3.0),
            (true, 0.5),
        ]);
        let parts = parts_from_segments(&s, SR, &params(2.0, 5.0, 300.0));
        assert_eq!(
            parts,
            vec![Part {
                start: 0,
                end: 7500
            }]
        );
    }

    #[test]
    fn dluga_czesc_dzielona_na_najdluzszej_pauzie() {
        // 4 × 50 s mowy z pauzami 1,0 / 1,5 / 1,0 s (wszystkie < przerwy 2 s), max 120 s.
        let s = segs(&[
            (true, 50.0),
            (false, 1.0),
            (true, 50.0),
            (false, 1.5),
            (true, 50.0),
            (false, 1.0),
            (true, 50.0),
        ]);
        let parts = parts_from_segments(&s, SR, &params(2.0, 3.0, 120.0));
        assert_eq!(starts(&parts), vec![0, 102_500]);
        assert!(parts.iter().all(|p| p.duration_secs(SR) <= 120.0));
    }

    #[test]
    fn dluga_czesc_bez_pauz_zostaje() {
        let s = segs(&[(true, 600.0)]);
        let parts = parts_from_segments(&s, SR, &params(2.0, 3.0, 60.0));
        assert_eq!(parts.len(), 1);
    }

    #[test]
    fn dzielenie_nie_tworzy_za_krotkich_czesci() {
        // Najdłuższa pauza tuż przy brzegu (po 1 s mowy) – nie może być miejscem podziału.
        let s = segs(&[
            (true, 1.0),
            (false, 1.8),
            (true, 70.0),
            (false, 0.6),
            (true, 70.0),
        ]);
        let parts = parts_from_segments(&s, SR, &params(2.0, 3.0, 100.0));
        assert_eq!(starts(&parts), vec![0, 73_400]);
    }

    #[test]
    fn granica_rowna_progowi_rozdziela() {
        let s = segs(&[(true, 5.0), (false, 2.0), (true, 5.0)]);
        assert_eq!(
            parts_from_segments(&s, SR, &params(2.0, 1.0, 300.0)).len(),
            2
        );
        assert_eq!(
            parts_from_segments(&s, SR, &params(2.001, 1.0, 300.0)).len(),
            1
        );
    }

    #[test]
    fn parametry_nieprawidlowe_sa_poprawiane() {
        let p = PartParams {
            min_gap_secs: f64::NAN,
            min_part_secs: -1.0,
            max_part_secs: 0.5,
        }
        .sanitized();
        assert_eq!(p.min_gap_secs, PartParams::default().min_gap_secs);
        assert_eq!(p.min_part_secs, PartParams::default().min_part_secs);
        assert!(p.max_part_secs >= p.min_part_secs);
        let inf = PartParams {
            max_part_secs: f64::INFINITY,
            ..PartParams::default()
        }
        .sanitized();
        assert_eq!(inf.max_part_secs, f64::INFINITY);
        // Bez paniki dla skrajnych wartości.
        let s = segs(&[(true, 5.0), (false, 3.0), (true, 5.0)]);
        let _ = parts_from_segments(&s, SR, &inf);
        let _ = parts_from_segments(&s, 0, &PartParams::default());
    }

    /// Obwiednia: 10 okien/s (okno = 100 ramek przy 1000 Hz), dźwięk -10 dB, cisza -90 dB.
    fn envelope(desc: &[(bool, f64)]) -> LevelEnvelope {
        let mut db = Vec::new();
        for &(sound, secs) in desc {
            let n = (secs * 10.0).round() as usize;
            db.extend(std::iter::repeat_n(if sound { -10.0 } else { -90.0 }, n));
        }
        let total = db.len() as u64 * 100;
        LevelEnvelope::new(db, 100, SR, total)
    }

    #[test]
    fn z_wyniku_detekcji_i_po_zmianie_progu() {
        let env = envelope(&[
            (false, 2.0),
            (true, 6.0),
            (false, 1.0),
            (true, 6.0),
            (false, 4.0),
            (true, 6.0),
        ]);
        let silence = |min: f64| SilenceParams {
            threshold: Threshold::Absolute { db: -40.0 },
            hysteresis_db: 0.0,
            min_silence_secs: min,
            min_sound_secs: 0.0,
            padding_secs: 0.0,
        };
        let p = params(2.0, 3.0, 300.0);
        let a = detect_parts(&env.detect(&silence(0.5)), &p);
        assert_eq!(starts(&a), vec![2000, 19_000]);
        // Wyższa minimalna cisza: pauza 1 s znika, przerwa 4 s nadal rozdziela.
        let b = detect_parts(&env.detect(&silence(1.5)), &p);
        assert_eq!(starts(&b), vec![2000, 19_000]);
        // Minimalna cisza dłuższa niż wszystkie: brak pauz (też na początku) = jedna część od 0.
        let c = detect_parts(&env.detect(&silence(5.0)), &p);
        assert_eq!(
            c,
            vec![Part {
                start: 0,
                end: 25_000
            }]
        );
    }
}
