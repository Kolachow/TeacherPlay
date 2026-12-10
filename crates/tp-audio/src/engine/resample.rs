//! Awaryjny resampler (interpolacja Hermite'a, 4 punkty).
//!
//! Zwykle niepotrzebny: strumień WASAPI otwieramy z częstotliwością pliku, a Windows sam
//! przelicza ją na format urządzenia. Ten resampler działa tylko wtedy, gdy urządzenie
//! odrzuci częstotliwość pliku i trzeba użyć jego domyślnej.

pub(crate) struct Resampler {
    /// Ramki wejścia na ramkę wyjścia.
    step: f64,
    /// Pozycja odczytu w `buf` (≥ 1, bo interpolacja potrzebuje jednej ramki wstecz).
    pos: f64,
    buf: Vec<Vec<f32>>,
}

impl Resampler {
    pub(crate) fn new(channels: usize, in_rate: u32, out_rate: u32) -> Self {
        let mut r = Self {
            step: f64::from(in_rate) / f64::from(out_rate.max(1)),
            pos: 1.0,
            buf: vec![Vec::new(); channels],
        };
        r.reset();
        r
    }

    pub(crate) fn step(&self) -> f64 {
        self.step
    }

    pub(crate) fn reset(&mut self) {
        for b in &mut self.buf {
            b.clear();
            b.push(0.0);
        }
        self.pos = 1.0;
    }

    /// Ile ramek wejścia dołożyć, żeby dało się wyprodukować `out_frames` ramek.
    pub(crate) fn input_needed(&self, out_frames: usize) -> usize {
        let last = self.pos + (out_frames.max(1) - 1) as f64 * self.step;
        (last.floor() as usize + 3).saturating_sub(self.buf[0].len())
    }

    /// Ramki wejścia czekające w buforze (jeszcze nie odtworzone), w ramkach wejścia.
    pub(crate) fn pending_input(&self) -> f64 {
        (self.buf[0].len() as f64 - 1.0 - self.pos).max(0.0)
    }

    /// Dokłada `input[c][..n_in]` na koniec bufora wejścia.
    pub(crate) fn push(&mut self, input: &[Vec<f32>], n_in: usize) {
        for (b, i) in self.buf.iter_mut().zip(input) {
            b.extend_from_slice(&i[..n_in]);
        }
    }

    /// Produkuje do `out[c][..]` najwyżej `max_out` ramek z tego, co jest w buforze.
    pub(crate) fn pull(&mut self, out: &mut [Vec<f32>], max_out: usize) -> usize {
        let len = self.buf[0].len();
        let mut produced = 0;
        while produced < max_out {
            let i = self.pos.floor() as usize;
            if i + 2 >= len {
                break;
            }
            let t = (self.pos - i as f64) as f32;
            for (b, o) in self.buf.iter().zip(out.iter_mut()) {
                o[produced] = hermite(b[i - 1], b[i], b[i + 1], b[i + 2], t);
            }
            produced += 1;
            self.pos += self.step;
        }
        // Zostaw jedną ramkę przed bieżącą pozycją.
        let drop = (self.pos.floor() as usize).saturating_sub(1).min(len);
        if drop > 0 {
            for b in &mut self.buf {
                b.drain(..drop);
            }
            self.pos -= drop as f64;
        }
        produced
    }
}

fn hermite(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * t + c2) * t + c1) * t + x0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zachowuje_czestotliwosc_i_dlugosc() {
        let (fin, fout) = (44_100u32, 48_000u32);
        let n = fin as usize;
        let sine: Vec<f32> = (0..n)
            .map(|i| (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / f64::from(fin)).sin() as f32)
            .collect();
        let mut r = Resampler::new(1, fin, fout);
        let mut out = vec![vec![0.0f32; 1024]];
        let mut all = Vec::new();
        let mut fed = 0;
        while fed < n {
            let k = r.input_needed(512).min(n - fed);
            let input = vec![sine[fed..fed + k].to_vec()];
            fed += k;
            r.push(&input, k);
            let got = r.pull(&mut out, 512);
            all.extend_from_slice(&out[0][..got]);
        }
        let expected = n as f64 * f64::from(fout) / f64::from(fin);
        assert!(
            (all.len() as f64 - expected).abs() < 4.0,
            "{} vs {expected}",
            all.len()
        );
        // Porównanie z idealnym sinusem w 48 kHz (pomijając brzegi).
        let err = all[100..all.len() - 100]
            .iter()
            .enumerate()
            .map(|(k, &y)| {
                let t = (k + 100) as f64 / f64::from(fout);
                (y as f64 - (2.0 * std::f64::consts::PI * 1000.0 * t).sin()).abs()
            })
            .fold(0.0, f64::max);
        assert!(err < 0.01, "błąd {err}");
    }
}
