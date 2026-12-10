//! Resampler wysokiej jakości (okienkowany sinc) do ujednolicania częstotliwości segmentów
//! sekwencji (linia szczegółowa z nagraniami 44,1 i 48 kHz).
//!
//! Działa tylko w wątku wczytującym sekwencję (poza czasem rzeczywistym), na fragmentach z
//! zapasem próbek wejścia po obu stronach – wynik nie zależy od podziału na fragmenty.
//! Ramka wyjścia `j` odpowiada pozycji wejścia `base + j × ratio` (`ratio` = wejście/wyjście).

use std::f64::consts::PI;

/// Przejścia przez zero filtru po każdej stronie (przy niższej z częstotliwości).
const ZERO_CROSSINGS: f64 = 16.0;
/// Punkty tablicy filtru na jedną próbkę wejścia (pomiędzy nimi interpolacja liniowa).
const PHASES: usize = 512;
/// Pasmo przenoszenia względem niższej częstotliwości Nyquista (zapas na pasmo przejściowe).
const CUTOFF: f64 = 0.95;

pub(crate) struct SincKernel {
    /// Połowa szerokości filtru w próbkach wejścia.
    half: usize,
    /// h(k / PHASES) dla k = 0 ..= half × PHASES (+1 zero na końcu).
    table: Vec<f32>,
    /// Ramki wejścia na ramkę wyjścia.
    ratio: f64,
}

impl SincKernel {
    pub(crate) fn new(in_rate: u32, out_rate: u32) -> Self {
        let ratio = f64::from(in_rate.max(1)) / f64::from(out_rate.max(1));
        // Przy zmniejszaniu częstotliwości filtr tnie poniżej Nyquista wyjścia (bez aliasingu).
        let c = CUTOFF * (1.0 / ratio).min(1.0);
        let half = (ZERO_CROSSINGS / c).ceil() as usize;
        let n = half * PHASES + 2;
        let table = (0..n)
            .map(|k| {
                let x = k as f64 / PHASES as f64;
                if x >= half as f64 {
                    return 0.0;
                }
                let s = if k == 0 {
                    1.0
                } else {
                    (PI * c * x).sin() / (PI * c * x)
                };
                (c * s * blackman(x / half as f64)) as f32
            })
            .collect();
        Self { half, table, ratio }
    }

    pub(crate) fn ratio(&self) -> f64 {
        self.ratio
    }

    fn weight(&self, x: f64) -> f32 {
        let a = x.abs() * PHASES as f64;
        let i = a as usize;
        if i + 1 >= self.table.len() {
            return 0.0;
        }
        let f = (a - i as f64) as f32;
        self.table[i] + (self.table[i + 1] - self.table[i]) * f
    }

    /// Ramki wejścia `[lo, hi)` potrzebne do policzenia ramek wyjścia `j0..j1`.
    pub(crate) fn input_span(&self, base: f64, j0: u64, j1: u64) -> (i64, i64) {
        let last = j1.max(j0 + 1) - 1;
        let p0 = base + j0 as f64 * self.ratio;
        let p1 = base + last as f64 * self.ratio;
        let h = self.half as i64;
        (p0.floor() as i64 - h + 1, p1.floor() as i64 + h + 1)
    }

    /// Dopisuje do `out` ramki wyjścia `j0..j1` (przeplatane, `ch` kanałów). `input` –
    /// ramki wejścia (przeplatane) od ramki `in_start`; ramki spoza `input` liczą się jako zera.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process(
        &self,
        input: &[f32],
        ch: usize,
        in_start: i64,
        base: f64,
        j0: u64,
        j1: u64,
        out: &mut Vec<f32>,
    ) {
        let ch = ch.max(1);
        let in_frames = (input.len() / ch) as i64;
        let taps = 2 * self.half;
        let mut w = vec![0.0f32; taps];
        out.reserve((j1.saturating_sub(j0) as usize) * ch);
        for j in j0..j1 {
            let p = base + j as f64 * self.ratio;
            let first = p.floor() as i64 - self.half as i64 + 1;
            for (k, wk) in w.iter_mut().enumerate() {
                *wk = self.weight(p - (first + k as i64) as f64);
            }
            // Zakres wag, dla których wejście istnieje.
            let k_lo = (in_start - first).clamp(0, taps as i64) as usize;
            let k_hi = (in_start + in_frames - first).clamp(0, taps as i64) as usize;
            for c in 0..ch {
                let mut acc = 0.0f32;
                for (k, wk) in w.iter().enumerate().take(k_hi).skip(k_lo) {
                    let idx = (first + k as i64 - in_start) as usize;
                    acc += input[idx * ch + c] * wk;
                }
                out.push(acc);
            }
        }
    }
}

/// Okno Blackmana dla |x| ≤ 1 (x = 0 to środek filtru).
fn blackman(x: f64) -> f64 {
    0.42 + 0.5 * (PI * x).cos() + 0.08 * (2.0 * PI * x).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, rate: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| (0.5 * (2.0 * PI * freq * i as f64 / f64::from(rate)).sin()) as f32)
            .collect()
    }

    /// Przelicza całość kawałkami (jak wątek wczytujący) i porównuje z idealnym sinusem.
    fn check(fin: u32, fout: u32, freq: f64) -> f64 {
        let n = fin as usize; // 1 s
        let x = sine(freq, fin, n);
        let k = SincKernel::new(fin, fout);
        let len = (n as u64 * u64::from(fout) + u64::from(fin) / 2) / u64::from(fin);
        let mut out = Vec::new();
        let chunk = 1000u64;
        let mut j = 0;
        while j < len {
            let j1 = (j + chunk).min(len);
            let (lo, hi) = k.input_span(0.0, j, j1);
            let (a, b) = (lo.max(0) as usize, (hi.max(0) as usize).min(n));
            let slice = if a < b { &x[a..b] } else { &x[0..0] };
            k.process(slice, 1, a as i64, 0.0, j, j1, &mut out);
            j = j1;
        }
        assert_eq!(out.len() as u64, len);
        // Bez brzegów (tam filtr widzi zera spoza sygnału).
        let edge = 200;
        out[edge..out.len() - edge]
            .iter()
            .enumerate()
            .map(|(i, &y)| {
                let t = (i + edge) as f64 / f64::from(fout);
                (f64::from(y) - 0.5 * (2.0 * PI * freq * t).sin()).abs()
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn sinus_44k_48k_i_z_powrotem() {
        for (fin, fout, f) in [
            (44_100, 48_000, 1000.0),
            (48_000, 44_100, 1000.0),
            (44_100, 48_000, 8000.0),
            (22_050, 48_000, 440.0),
            (96_000, 48_000, 3000.0),
        ] {
            let err = check(fin, fout, f);
            assert!(err < 2e-3, "{fin} → {fout} Hz, {f} Hz: błąd {err}");
        }
    }
}
