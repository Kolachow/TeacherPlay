//! Wspólne narzędzia testów zakresów i sekwencji (sygnały, widmo, pliki tymczasowe).

#![allow(dead_code)]

use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use tp_audio::engine::{RenderChunk, Renderer};

/// Katalog tymczasowy testu (usuwany na końcu).
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tp-audio-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("katalog tymczasowy");
        Self(dir)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Zapisuje WAV PCM 16 bit (próbki przeplatane).
pub fn write_wav(path: &Path, rate: u32, channels: u16, samples: &[f32]) {
    let data_len = samples.len() * 2;
    let mut v = Vec::with_capacity(44 + data_len);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    v.extend_from_slice(&(channels * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        let q = (f64::from(s).clamp(-1.0, 1.0) * 32767.0).round() as i16;
        v.extend_from_slice(&q.to_le_bytes());
    }
    std::fs::write(path, v).expect("zapis WAV");
}

/// Sinus `freq` Hz o amplitudzie `amp`, od próbki `from` (ciągła faza względem początku pliku).
pub fn sine_at(
    freq: f64,
    rate: u32,
    from: usize,
    frames: usize,
    amp: f64,
) -> impl Iterator<Item = f32> {
    (from..from + frames)
        .map(move |i| (amp * (2.0 * PI * freq * i as f64 / f64::from(rate)).sin()) as f32)
}

/// Amplituda składowej `freq` Hz w `x` (okno Hanna, DFT w jednym punkcie).
pub fn tone_amp(x: &[f32], rate: u32, freq: f64) -> f64 {
    let n = x.len();
    if n < 2 {
        return 0.0;
    }
    let w = 2.0 * PI * freq / f64::from(rate);
    let (rot_re, rot_im) = (w.cos(), -w.sin());
    let (mut p_re, mut p_im) = (1.0f64, 0.0f64);
    let (mut re, mut im, mut wsum) = (0.0, 0.0, 0.0);
    for (k, &v) in x.iter().enumerate() {
        let hann = 0.5 - 0.5 * (2.0 * PI * k as f64 / (n - 1) as f64).cos();
        let s = f64::from(v) * hann;
        re += s * p_re;
        im += s * p_im;
        wsum += hann;
        let t = p_re * rot_re - p_im * rot_im;
        p_im = p_re * rot_im + p_im * rot_re;
        p_re = t;
    }
    2.0 * (re * re + im * im).sqrt() / wsum
}

/// Która z częstotliwości `cands` jest w `x` najsilniejsza.
pub fn dominant(x: &[f32], rate: u32, cands: &[f64]) -> f64 {
    cands
        .iter()
        .copied()
        .max_by(|a, b| tone_amp(x, rate, *a).total_cmp(&tone_amp(x, rate, *b)))
        .expect("kandydaci")
}

/// Częstotliwość o największej amplitudzie w `lo..=hi` Hz (co 0,5 Hz).
pub fn peak_freq(x: &[f32], rate: u32, lo: f64, hi: f64) -> f64 {
    let mut best = (0.0, lo);
    let mut f = lo;
    while f <= hi {
        let a = tone_amp(x, rate, f);
        if a > best.0 {
            best = (a, f);
        }
        f += 0.5;
    }
    best.1
}

pub fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// Największy skok między sąsiednimi próbkami.
pub fn max_step(x: &[f32]) -> f64 {
    x.windows(2)
        .map(|w| f64::from((w[1] - w[0]).abs()))
        .fold(0.0, f64::max)
}

/// Najdłuższy ciąg próbek, w którym obwiednia (maks. |x| w oknie `win` próbek) < `level`.
pub fn longest_quiet(x: &[f32], win: usize, level: f32) -> usize {
    let (mut best, mut run) = (0, 0);
    for i in 0..x.len() {
        let lo = i.saturating_sub(win / 2);
        let hi = (i + win / 2 + 1).min(x.len());
        let env = x[lo..hi].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if env < level {
            run += 1;
            best = best.max(run);
        } else {
            run = 0;
        }
    }
    best
}

/// Renderuje do końca kawałkami po `chunk` ramek; `on_chunk(r, ramki_wyjścia)` może zmieniać
/// tempo w trakcie. Zwraca kanały i kawałki.
pub fn render_with(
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

pub fn render_all(r: &mut Renderer) -> Vec<Vec<f32>> {
    render_with(r, 512, usize::MAX, |_, _| {}).0
}
