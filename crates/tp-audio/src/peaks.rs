//! Cache widma/RMS: wielopoziomowe „peaks” liczone z miksu mono (PLAN.md §3.3).
//!
//! Poziom 0 to okna ~10 ms (`window_frames` ramek) z wartościami min, max i RMS.
//! Każdy wyższy poziom łączy [`LEVEL_FACTOR`] kubełków niższego poziomu, aż zostanie
//! jeden kubełek. Na dysku zapisujemy tylko poziom 0 (wyższe liczymy przy wczytaniu).
//!
//! Detekcja ciszy korzysta z [`PeakCache::rms`] / [`PeakCache::rms_db`] i
//! [`PeakCache::window_secs`]; widget widma z [`PeakCache::query`].

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::decode::{downmix_to_mono, AudioStream, DecodeError};

/// Docelowa długość okna poziomu 0 w milisekundach.
pub const WINDOW_MS: u32 = 10;
/// Ile kubełków poziomu N tworzy jeden kubełek poziomu N+1.
pub const LEVEL_FACTOR: usize = 4;
/// Najniższa wartość zwracana przez [`PeakCache::rms_db`] (cisza cyfrowa).
pub const MIN_DB: f32 = -120.0;

/// Wersja formatu pliku `.peaks`. Inna wersja = cache do przeliczenia.
pub const FORMAT_VERSION: u32 = 1;
const MAGIC: &[u8; 4] = b"TPPK";
/// Górny limit liczby okien w pliku (ok. 31 dni przy 10 ms) – ochrona przed złym plikiem.
const MAX_WINDOWS: u64 = 1 << 28;

/// Podsumowanie fragmentu sygnału.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bucket {
    pub min: f32,
    pub max: f32,
    /// Wartość skuteczna (liniowo, 0..=1 dla pełnej skali).
    pub rms: f32,
}

impl Bucket {
    /// Łączy kubełki o równej wadze (RMS liczony z średniej kwadratów).
    pub fn merge(buckets: &[Bucket]) -> Bucket {
        if buckets.is_empty() {
            return Bucket::default();
        }
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum_sq = 0.0f64;
        for b in buckets {
            min = min.min(b.min);
            max = max.max(b.max);
            sum_sq += f64::from(b.rms) * f64::from(b.rms);
        }
        Bucket {
            min,
            max,
            rms: (sum_sq / buckets.len() as f64).sqrt() as f32,
        }
    }
}

/// Zamienia liniowe RMS na dBFS, z dolnym ograniczeniem [`MIN_DB`].
pub fn rms_to_db(rms: f32) -> f32 {
    if rms <= 0.0 {
        return MIN_DB;
    }
    (20.0 * rms.log10()).max(MIN_DB)
}

/// Liczba ramek okna dla danej częstotliwości (~10 ms, co najmniej 1).
pub fn window_frames_for(sample_rate: u32) -> u32 {
    ((u64::from(sample_rate) * u64::from(WINDOW_MS) + 500) / 1000).max(1) as u32
}

/// Błędy odczytu/zapisu pliku cache.
#[derive(Debug)]
pub enum CacheError {
    Io(io::Error),
    /// To nie jest plik `.peaks`.
    BadMagic,
    /// Inna wersja formatu – należy przeliczyć cache z pliku audio.
    Version(u32),
    /// Niespójne lub uszkodzone dane.
    Corrupt(&'static str),
}

impl std::fmt::Display for CacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::BadMagic => f.write_str("not a peaks cache file"),
            Self::Version(v) => write!(f, "unsupported peaks cache version {v}"),
            Self::Corrupt(what) => write!(f, "corrupt peaks cache: {what}"),
        }
    }
}

impl std::error::Error for CacheError {}

impl From<io::Error> for CacheError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Przyrostowe liczenie poziomu 0 z próbek mono (np. podczas dekodowania fragmentami).
#[derive(Clone, Debug)]
pub struct PeakBuilder {
    sample_rate: u32,
    window_frames: u32,
    total_frames: u64,
    acc_count: u32,
    acc_min: f32,
    acc_max: f32,
    acc_sum_sq: f64,
    windows: Vec<Bucket>,
}

impl PeakBuilder {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            window_frames: window_frames_for(sample_rate.max(1)),
            total_frames: 0,
            acc_count: 0,
            acc_min: f32::INFINITY,
            acc_max: f32::NEG_INFINITY,
            acc_sum_sq: 0.0,
            windows: Vec::new(),
        }
    }

    /// Dodaje próbki mono.
    pub fn push_mono(&mut self, samples: &[f32]) {
        for &s in samples {
            // NaN/inf z uszkodzonego pliku nie mogą zepsuć całego cache.
            let s = if s.is_finite() { s } else { 0.0 };
            self.acc_min = self.acc_min.min(s);
            self.acc_max = self.acc_max.max(s);
            self.acc_sum_sq += f64::from(s) * f64::from(s);
            self.acc_count += 1;
            if self.acc_count == self.window_frames {
                self.flush_window();
            }
        }
        self.total_frames += samples.len() as u64;
    }

    /// Dodaje próbki przeplatane (miksowane do mono).
    pub fn push_interleaved(&mut self, samples: &[f32], channels: u16, scratch: &mut Vec<f32>) {
        scratch.clear();
        downmix_to_mono(samples, channels, scratch);
        self.push_mono(scratch);
    }

    fn flush_window(&mut self) {
        if self.acc_count == 0 {
            return;
        }
        self.windows.push(Bucket {
            min: self.acc_min,
            max: self.acc_max,
            rms: (self.acc_sum_sq / f64::from(self.acc_count)).sqrt() as f32,
        });
        self.acc_count = 0;
        self.acc_min = f32::INFINITY;
        self.acc_max = f32::NEG_INFINITY;
        self.acc_sum_sq = 0.0;
    }

    /// Kończy liczenie (ostatnie, niepełne okno też trafia do cache).
    pub fn finish(mut self) -> PeakCache {
        self.flush_window();
        PeakCache::from_level0(
            self.sample_rate,
            self.window_frames,
            self.total_frames,
            self.windows,
        )
    }
}

/// Wielopoziomowy cache min/max/RMS jednego nagrania (mono).
#[derive(Clone, Debug, PartialEq)]
pub struct PeakCache {
    sample_rate: u32,
    window_frames: u32,
    total_frames: u64,
    /// `levels[0]` – okna ~10 ms; `levels[n]` – po `LEVEL_FACTOR^n` okien.
    levels: Vec<Vec<Bucket>>,
}

impl PeakCache {
    fn from_level0(
        sample_rate: u32,
        window_frames: u32,
        total_frames: u64,
        level0: Vec<Bucket>,
    ) -> Self {
        let mut levels = vec![level0];
        while levels.last().is_some_and(|l| l.len() > 1) {
            let next = levels
                .last()
                .map(|l| l.chunks(LEVEL_FACTOR).map(Bucket::merge).collect())
                .unwrap_or_default();
            levels.push(next);
        }
        Self {
            sample_rate,
            window_frames,
            total_frames,
            levels,
        }
    }

    /// Liczy cache z próbek mono.
    pub fn from_mono(samples: &[f32], sample_rate: u32) -> Self {
        let mut b = PeakBuilder::new(sample_rate);
        b.push_mono(samples);
        b.finish()
    }

    /// Liczy cache, czytając strumień od bieżącej pozycji do końca (zwykle po `open`).
    ///
    /// Pojedyncze uszkodzone pakiety dekoder zastępuje ciszą. Gdy mimo to zgłosi błąd
    /// danych ([`DecodeError::Codec`], np. bardzo długie uszkodzenie) po odczytaniu części
    /// nagrania, cache kończy się w tym miejscu – lepiej otworzyć nagranie do uszkodzenia
    /// niż wcale (P3-W2). Błędy wejścia/wyjścia przerywają analizę.
    pub fn from_stream(stream: &mut dyn AudioStream) -> Result<Self, DecodeError> {
        let channels = stream.info().channels;
        let mut builder = PeakBuilder::new(stream.info().sample_rate);
        let mut chunk = Vec::new();
        let mut mono = Vec::new();
        loop {
            match stream.read_chunk(&mut chunk) {
                Ok(0) => break,
                Ok(_) => builder.push_interleaved(&chunk, channels, &mut mono),
                Err(DecodeError::Codec(_)) if builder.total_frames > 0 => break,
                Err(e) => return Err(e),
            }
        }
        Ok(builder.finish())
    }

    /// Dekoduje plik i liczy cache (jedno przejście, bez trzymania całego nagrania w RAM).
    pub fn analyze_file(path: &Path) -> Result<Self, DecodeError> {
        let mut stream = crate::decode::open(path)?;
        Self::from_stream(stream.as_mut())
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Długość okna poziomu 0 w ramkach.
    pub fn window_frames(&self) -> u32 {
        self.window_frames
    }

    /// Dokładna długość okna poziomu 0 w sekundach (≈ 0,01 s).
    pub fn window_secs(&self) -> f64 {
        f64::from(self.window_frames) / f64::from(self.sample_rate)
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    pub fn duration_secs(&self) -> f64 {
        self.total_frames as f64 / f64::from(self.sample_rate)
    }

    /// Liczba okien poziomu 0.
    pub fn window_count(&self) -> usize {
        self.levels[0].len()
    }

    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// Kubełki danego poziomu (pusty wycinek dla nieistniejącego poziomu).
    pub fn level(&self, level: usize) -> &[Bucket] {
        self.levels.get(level).map_or(&[], Vec::as_slice)
    }

    /// Liczba ramek przypadająca na kubełek danego poziomu.
    pub fn level_span_frames(&self, level: usize) -> u64 {
        u64::from(self.window_frames) * (LEVEL_FACTOR as u64).pow(level as u32)
    }

    /// Liniowe RMS kolejnych okien poziomu 0 (dla detekcji ciszy).
    pub fn rms(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.levels[0].iter().map(|b| b.rms)
    }

    /// RMS okien poziomu 0 w dBFS (ograniczone od dołu do [`MIN_DB`]).
    pub fn rms_db(&self) -> Vec<f32> {
        self.rms().map(rms_to_db).collect()
    }

    /// Indeks okna poziomu 0 zawierającego ramkę.
    pub fn window_at_frame(&self, frame: u64) -> usize {
        (frame / u64::from(self.window_frames)) as usize
    }

    /// Dane do narysowania zakresu ramek `[start, end)` w `columns` kolumnach.
    ///
    /// Wybiera najgrubszy poziom, którego kubełek jest co najmniej [`LEVEL_FACTOR`] razy
    /// krótszy od kolumny (błąd krawędzi ≤ 1/8 kolumny), i łączy kubełki w obrębie kolumny.
    /// Przy dużym przybliżeniu kolumny powtarzają okno 10 ms. Kolumny poza końcem
    /// nagrania są zerowe.
    pub fn query(&self, start: u64, end: u64, columns: usize) -> Vec<Bucket> {
        if columns == 0 || end <= start {
            return Vec::new();
        }
        let frames_per_col = (end - start) as f64 / columns as f64;
        let mut level = 0;
        while level + 1 < self.levels.len()
            && (self.level_span_frames(level + 1) * LEVEL_FACTOR as u64) as f64 <= frames_per_col
        {
            level += 1;
        }
        let span = self.level_span_frames(level) as f64;
        let buckets = &self.levels[level];

        (0..columns)
            .map(|c| {
                let col_start = start as f64 + c as f64 * frames_per_col;
                let col_end = col_start + frames_per_col;
                if col_start >= self.total_frames as f64 {
                    return Bucket::default();
                }
                let first = if level == 0 {
                    (col_start / span).floor() as usize
                } else {
                    (col_start / span).round() as usize
                };
                let last = ((col_end / span).round() as usize).max(first + 1);
                let first = first.min(buckets.len());
                let last = last.min(buckets.len());
                Bucket::merge(&buckets[first..last])
            })
            .collect()
    }

    /// Zapisuje cache w formacie binarnym (little-endian, z sumą kontrolną FNV-1a).
    pub fn write_to<W: Write>(&self, w: W) -> io::Result<()> {
        let mut w = BufWriter::new(w);
        w.write_all(MAGIC)?;
        w.write_all(&FORMAT_VERSION.to_le_bytes())?;
        w.write_all(&self.sample_rate.to_le_bytes())?;
        w.write_all(&self.window_frames.to_le_bytes())?;
        w.write_all(&self.total_frames.to_le_bytes())?;
        w.write_all(&(self.levels[0].len() as u64).to_le_bytes())?;
        let mut hash = Fnv1a::new();
        for b in &self.levels[0] {
            for v in [b.min, b.max, b.rms] {
                let bytes = v.to_le_bytes();
                hash.update(&bytes);
                w.write_all(&bytes)?;
            }
        }
        w.write_all(&hash.0.to_le_bytes())?;
        w.flush()
    }

    /// Wczytuje cache zapisany przez [`PeakCache::write_to`].
    pub fn read_from<R: Read>(r: R) -> Result<Self, CacheError> {
        let mut r = BufReader::new(r);
        let mut magic = [0u8; 4];
        r.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(CacheError::BadMagic);
        }
        let version = read_u32(&mut r)?;
        if version != FORMAT_VERSION {
            return Err(CacheError::Version(version));
        }
        let sample_rate = read_u32(&mut r)?;
        let window_frames = read_u32(&mut r)?;
        let total_frames = read_u64(&mut r)?;
        let count = read_u64(&mut r)?;
        if sample_rate == 0 || window_frames == 0 {
            return Err(CacheError::Corrupt("zero sample rate or window"));
        }
        if count > MAX_WINDOWS || count != total_frames.div_ceil(u64::from(window_frames)) {
            return Err(CacheError::Corrupt("window count does not match length"));
        }
        let mut level0 = Vec::with_capacity(count as usize);
        let mut hash = Fnv1a::new();
        let mut buf = [0u8; 12];
        for _ in 0..count {
            r.read_exact(&mut buf)?;
            hash.update(&buf);
            let f = |i: usize| f32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
            level0.push(Bucket {
                min: f(0),
                max: f(4),
                rms: f(8),
            });
        }
        if read_u64(&mut r)? != hash.0 {
            return Err(CacheError::Corrupt("checksum mismatch"));
        }
        Ok(Self::from_level0(
            sample_rate,
            window_frames,
            total_frames,
            level0,
        ))
    }

    /// Zapisuje atomowo: najpierw plik tymczasowy obok, potem zamiana nazwy.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut tmp_name = path.as_os_str().to_owned();
        tmp_name.push(".tmp");
        let tmp = std::path::PathBuf::from(tmp_name);
        let result = (|| {
            let file = File::create(&tmp)?;
            self.write_to(&file)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    /// Wczytuje cache z pliku.
    pub fn load(path: &Path) -> Result<Self, CacheError> {
        Self::read_from(File::open(path)?)
    }
}

fn read_u32<R: Read>(r: &mut R) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

/// FNV-1a 64-bit – prosta suma kontrolna wystarczająca do wykrycia uszkodzenia cache.
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sygnał testowy: `silence` s ciszy, `tone` s sinusa 440 Hz o amplitudzie `amp`, cisza.
    fn tone_with_silence(rate: u32, silence: f32, tone: f32, amp: f32) -> Vec<f32> {
        let s = (silence * rate as f32) as usize;
        let t = (tone * rate as f32) as usize;
        let mut v = vec![0.0; s];
        v.extend(
            (0..t)
                .map(|i| amp * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin()),
        );
        v.extend(std::iter::repeat_n(0.0, s));
        v
    }

    #[test]
    fn okno_10_ms() {
        assert_eq!(window_frames_for(44_100), 441);
        assert_eq!(window_frames_for(48_000), 480);
        assert_eq!(window_frames_for(8_000), 80);
        assert_eq!(window_frames_for(11_025), 110);
        assert_eq!(window_frames_for(1), 1);
    }

    #[test]
    fn rms_i_db_dla_sinusa_i_ciszy() {
        let rate = 8_000;
        let cache = PeakCache::from_mono(&tone_with_silence(rate, 0.5, 1.0, 0.5), rate);
        assert_eq!(cache.window_count(), 200);
        assert_eq!(cache.total_frames(), 16_000);
        let rms: Vec<f32> = cache.rms().collect();
        assert_eq!(rms[10], 0.0);
        let expected = 0.5 / 2f32.sqrt();
        assert!((rms[100] - expected).abs() < 0.01, "rms = {}", rms[100]);
        let db = cache.rms_db();
        assert_eq!(db[10], MIN_DB);
        assert!((db[100] - rms_to_db(expected)).abs() < 0.2);
        assert!((cache.level(0)[100].max - 0.5).abs() < 0.01);
        assert!((cache.level(0)[100].min + 0.5).abs() < 0.01);
    }

    #[test]
    fn poziomy_lacza_po_level_factor() {
        let rate = 1_000; // okno = 10 ramek
        let samples: Vec<f32> = (0..1_000).map(|i| (i % 7) as f32 / 10.0 - 0.3).collect();
        let cache = PeakCache::from_mono(&samples, rate);
        assert_eq!(cache.window_count(), 100);
        // 100 -> 25 -> 7 -> 2 -> 1
        assert_eq!(cache.level_count(), 5);
        assert_eq!(cache.level(1).len(), 25);
        assert_eq!(cache.level(4).len(), 1);
        assert!(cache.level(9).is_empty());
        let top = cache.level(4)[0];
        assert!((top.min + 0.3).abs() < 1e-6);
        assert!((top.max - 0.3).abs() < 1e-6);
        assert_eq!(cache.level_span_frames(2), 160);
    }

    #[test]
    fn ostatnie_niepelne_okno_i_puste_nagranie() {
        let cache = PeakCache::from_mono(&[0.5; 15], 1_000);
        assert_eq!(cache.window_count(), 2);
        assert_eq!(cache.level(0)[1].rms, 0.5);
        let empty = PeakCache::from_mono(&[], 44_100);
        assert_eq!(empty.window_count(), 0);
        assert_eq!(empty.level_count(), 1);
        assert!(empty.rms_db().is_empty());
        assert_eq!(empty.query(0, 100, 4), vec![Bucket::default(); 4]);
    }

    #[test]
    fn builder_przyrostowy_rowny_jednorazowemu() {
        let rate = 8_000;
        let samples = tone_with_silence(rate, 0.1, 0.3, 0.8);
        let whole = PeakCache::from_mono(&samples, rate);
        let mut b = PeakBuilder::new(rate);
        for chunk in samples.chunks(37) {
            b.push_mono(chunk);
        }
        assert_eq!(b.finish(), whole);
    }

    #[test]
    fn builder_miksuje_stereo_i_ignoruje_nan() {
        let mut b = PeakBuilder::new(1_000);
        let mut scratch = Vec::new();
        b.push_interleaved(&[1.0, 0.0, f32::NAN, 0.0], 2, &mut scratch);
        let c = b.finish();
        assert_eq!(c.total_frames(), 2);
        assert_eq!(c.level(0)[0].max, 0.5);
        assert_eq!(c.level(0)[0].min, 0.0);
    }

    #[test]
    fn query_wybiera_poziom_i_laczy() {
        let rate = 1_000;
        let samples = tone_with_silence(rate, 1.0, 2.0, 1.0);
        let cache = PeakCache::from_mono(&samples, rate);
        // Całość (4 s) w 4 kolumnach: cisza, dźwięk, dźwięk, cisza.
        let cols = cache.query(0, 4_000, 4);
        assert_eq!(cols.len(), 4);
        assert_eq!(cols[0].max, 0.0);
        assert!(cols[1].max > 0.9 && cols[2].min < -0.9);
        assert_eq!(cols[3].rms, 0.0);
        // Duże przybliżenie: 5 ramek na kolumnę -> powtarzane okno poziomu 0.
        let zoom = cache.query(1_500, 1_520, 4);
        assert_eq!(zoom[0], zoom[1]);
        assert_eq!(zoom[0], cache.level(0)[150]);
        // Poza końcem nagrania – zera.
        let after = cache.query(3_900, 4_100, 2);
        assert_eq!(after[1], Bucket::default());
        assert!(cache.query(10, 10, 3).is_empty());
        assert!(cache.query(0, 10, 0).is_empty());
    }

    #[test]
    fn zapis_i_odczyt_binarny() {
        let rate = 8_000;
        let cache = PeakCache::from_mono(&tone_with_silence(rate, 0.2, 0.5, 0.3), rate);
        let mut bytes = Vec::new();
        cache.write_to(&mut bytes).unwrap();
        assert_eq!(&bytes[..4], MAGIC);
        let back = PeakCache::read_from(bytes.as_slice()).unwrap();
        assert_eq!(back, cache);

        // Uszkodzony bajt danych -> błąd sumy kontrolnej.
        let mut bad = bytes.clone();
        bad[40] ^= 0xFF;
        assert!(matches!(
            PeakCache::read_from(bad.as_slice()),
            Err(CacheError::Corrupt(_))
        ));
        // Ucięty plik.
        assert!(matches!(
            PeakCache::read_from(&bytes[..bytes.len() - 3]),
            Err(CacheError::Io(_))
        ));
        // Inna wersja.
        let mut v2 = bytes.clone();
        v2[4] = 99;
        assert!(matches!(
            PeakCache::read_from(v2.as_slice()),
            Err(CacheError::Version(99))
        ));
        assert!(matches!(
            PeakCache::read_from(&b"XXXXXXXX"[..]),
            Err(CacheError::BadMagic)
        ));
    }

    #[test]
    fn zapis_atomowy_na_dysk() {
        let dir = std::env::temp_dir().join(format!("tp-audio-peaks-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.peaks");
        let cache = PeakCache::from_mono(&[0.25; 5_000], 44_100);
        cache.save(&path).unwrap();
        // Nadpisanie istniejącego pliku też działa.
        cache.save(&path).unwrap();
        assert_eq!(PeakCache::load(&path).unwrap(), cache);
        assert!(!dir.join("test.peaks.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
