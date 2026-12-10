//! Wspólne API dekodowania: strumień [`AudioStream`], błędy i pomocnicze funkcje.
//!
//! Wybór dekodera: WMA idzie przez Media Foundation, pozostałe formaty przez Symphonię.
//! Jeśli Symphonia nie otworzy pliku (np. nietypowy kodek w M4A), próbujemy
//! Media Foundation jako awaryjnego dekodera (tylko Windows).

use std::fmt;
use std::path::Path;

use crate::format::AudioFormat;

/// Najniższa obsługiwana częstotliwość próbkowania (Hz). Niższe wartości w nagłówku to
/// uszkodzony plik – np. 0 albo 1 Hz wywraca time-stretch (P3-W1).
pub const MIN_SAMPLE_RATE: u32 = 1_000;
/// Najwyższa obsługiwana częstotliwość próbkowania (Hz). Wyższe wartości z nagłówka
/// zawieszały przygotowanie buforów (rzędu 0,12 × częstotliwość próbek).
pub const MAX_SAMPLE_RATE: u32 = 768_000;
/// Najwięcej kanałów źródła (miksowane do stereo).
pub const MAX_SOURCE_CHANNELS: u16 = 32;

/// Sprawdza parametry z nagłówka, zanim trafią do dekodera i silnika (P3-W1).
pub(crate) fn check_stream_params(sample_rate: u32, channels: usize) -> Result<(), DecodeError> {
    if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sample_rate) {
        return Err(DecodeError::Codec(format!(
            "unsupported sample rate {sample_rate} Hz \
             (supported {MIN_SAMPLE_RATE}–{MAX_SAMPLE_RATE} Hz; damaged file header?)"
        )));
    }
    if channels == 0 || channels > usize::from(MAX_SOURCE_CHANNELS) {
        return Err(DecodeError::Codec(format!(
            "unsupported channel count {channels} (supported 1–{MAX_SOURCE_CHANNELS}; \
             damaged file header?)"
        )));
    }
    Ok(())
}

/// Którym dekoderem otwarto plik.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Symphonia,
    MediaFoundation,
    /// Próbki w pamięci ([`crate::MemoryStream`], testy i renderowanie offline).
    Memory,
}

/// Parametry otwartego strumienia. Próbki są zawsze `f32`, przeplatane kanałami.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamInfo {
    pub format: AudioFormat,
    pub backend: Backend,
    /// Częstotliwość próbkowania w Hz (oryginalna, bez resamplingu).
    pub sample_rate: u32,
    /// Liczba kanałów (>= 1).
    pub channels: u16,
    /// Długość w ramkach, jeśli kontener ją podaje (dla stratnych formatów przybliżona).
    pub total_frames: Option<u64>,
}

impl StreamInfo {
    /// Długość w sekundach, jeśli znana.
    pub fn duration_secs(&self) -> Option<f64> {
        self.total_frames
            .map(|f| f as f64 / f64::from(self.sample_rate))
    }
}

/// Strumieniowy dekoder pliku. Przeznaczony dla silnika odtwarzania (wątek dekodujący)
/// i dla budowy cache widma.
///
/// Implementacje są `Send`, więc strumień można przenieść do wątku roboczego.
pub trait AudioStream: Send {
    /// Parametry strumienia.
    fn info(&self) -> &StreamInfo;

    /// Dekoduje kolejny fragment. Czyści `out` i wpisuje do niego próbki przeplatane
    /// (`frames * channels`). Zwraca liczbę ramek; `0` oznacza koniec strumienia.
    fn read_chunk(&mut self, out: &mut Vec<f32>) -> Result<usize, DecodeError>;

    /// Przewija tak, że następne [`AudioStream::read_chunk`] zaczyna się od ramki `frame`
    /// (z dokładnością do ramki, jeśli kontener na to pozwala). Przewinięcie za koniec
    /// daje koniec strumienia.
    fn seek(&mut self, frame: u64) -> Result<(), DecodeError>;

    /// Numer ramki, od której zacznie się następny fragment.
    fn position(&self) -> u64;
}

/// Błędy dekodowania i otwierania plików.
#[derive(Debug)]
pub enum DecodeError {
    Io(std::io::Error),
    /// Plik wideo (np. MP4) – obsługiwane są tylko pliki dźwiękowe.
    VideoNotSupported,
    /// Nieobsługiwane rozszerzenie (zawiera rozszerzenie małymi literami).
    UnsupportedFormat(String),
    /// Plik nie zawiera ścieżki dźwiękowej.
    NoAudioTrack,
    /// Błąd dekodera lub uszkodzony plik.
    Codec(String),
    /// Błąd Windows Media Foundation (HRESULT i opis).
    MediaFoundation(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::VideoNotSupported => f.write_str("video files are not supported"),
            Self::UnsupportedFormat(ext) => write!(f, "unsupported file format: .{ext}"),
            Self::NoAudioTrack => f.write_str("no audio track"),
            Self::Codec(msg) => write!(f, "decoding error: {msg}"),
            Self::MediaFoundation(msg) => write!(f, "Media Foundation error: {msg}"),
        }
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for DecodeError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Otwiera plik dźwiękowy do strumieniowego dekodowania.
///
/// Wideo jest odrzucane ([`DecodeError::VideoNotSupported`]) po rozszerzeniu, po ścieżkach
/// obrazu w kontenerze (MP4/MOV/3GP, ASF/WMA, OGG – dowolny kodek, P3-D2) i przez dekoder.
/// Częstotliwość spoza [`MIN_SAMPLE_RATE`]–[`MAX_SAMPLE_RATE`] i liczba kanałów spoza
/// 1–[`MAX_SOURCE_CHANNELS`] dają [`DecodeError::Codec`].
pub fn open(path: &Path) -> Result<Box<dyn AudioStream>, DecodeError> {
    let format = AudioFormat::from_path(path)?;
    if !path.is_file() {
        return Err(DecodeError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("file not found: {}", path.display()),
        )));
    }
    if crate::sniff::has_video(path)? {
        return Err(DecodeError::VideoNotSupported);
    }

    if format.prefers_media_foundation() {
        return open_media_foundation(path, format);
    }

    match crate::symph::SymphoniaStream::open(path, format) {
        Ok(s) => Ok(Box::new(s)),
        // Tych błędów nie naprawi inny dekoder.
        Err(e @ (DecodeError::VideoNotSupported | DecodeError::Io(_))) => Err(e),
        Err(e) => open_media_foundation(path, format).map_err(|mf_err| match mf_err {
            DecodeError::VideoNotSupported => mf_err,
            // Gdy MF też nie otworzy pliku, czytelniejszy jest pierwotny błąd Symphonii
            // (np. nieobsługiwana częstotliwość, ucięty plik) niż kod HRESULT.
            _ => e,
        }),
    }
}

/// Rodzaj pliku według treści (P3-W4: odrzucenie przed skopiowaniem do biblioteki).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    /// Plik dźwiękowy, który da się otworzyć i zdekodować.
    Audio,
    /// Plik wideo (rozszerzenie, ścieżka obrazu w kontenerze albo strumień wideo).
    Video,
    /// Nieobsługiwany format, uszkodzony albo pusty plik, plik niedostępny.
    Unsupported,
}

/// Lekkie sprawdzenie pliku: otwarcie (nagłówki kontenera, bez czytania całości) i
/// zdekodowanie pierwszego fragmentu. Zwraca parametry strumienia; błąd jak w [`open`],
/// a plik bez żadnej ramki dźwięku – [`DecodeError::NoAudioTrack`].
pub fn probe(path: &Path) -> Result<StreamInfo, DecodeError> {
    let mut stream = open(path)?;
    let mut chunk = Vec::new();
    if stream.read_chunk(&mut chunk)? == 0 {
        return Err(DecodeError::NoAudioTrack);
    }
    Ok(stream.info().clone())
}

/// [`probe`] sprowadzone do rodzaju pliku: dźwięk, wideo albo nieobsługiwany.
pub fn probe_kind(path: &Path) -> MediaKind {
    match probe(path) {
        Ok(_) => MediaKind::Audio,
        Err(DecodeError::VideoNotSupported) => MediaKind::Video,
        Err(_) => MediaKind::Unsupported,
    }
}

#[cfg(windows)]
fn open_media_foundation(
    path: &Path,
    format: AudioFormat,
) -> Result<Box<dyn AudioStream>, DecodeError> {
    Ok(Box::new(crate::mf::MfStream::open(path, format)?))
}

#[cfg(not(windows))]
fn open_media_foundation(
    _path: &Path,
    format: AudioFormat,
) -> Result<Box<dyn AudioStream>, DecodeError> {
    Err(DecodeError::UnsupportedFormat(
        format.extension().to_owned(),
    ))
}

/// Otwiera plik konkretnym dekoderem (do testów i diagnostyki).
pub fn open_with(path: &Path, backend: Backend) -> Result<Box<dyn AudioStream>, DecodeError> {
    let format = AudioFormat::from_path(path)?;
    if crate::sniff::has_video(path)? {
        return Err(DecodeError::VideoNotSupported);
    }
    match backend {
        Backend::Symphonia => Ok(Box::new(crate::symph::SymphoniaStream::open(path, format)?)),
        Backend::MediaFoundation => open_media_foundation(path, format),
        Backend::Memory => Err(DecodeError::UnsupportedFormat(
            format.extension().to_owned(),
        )),
    }
}

/// Cały plik zdekodowany do pamięci. Dla długich nagrań lepiej używać [`open`] i czytać
/// fragmentami (budżet RAM, PLAN.md §3.5).
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedAudio {
    pub sample_rate: u32,
    pub channels: u16,
    /// Próbki przeplatane kanałami.
    pub samples: Vec<f32>,
}

impl DecodedAudio {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }

    pub fn duration_secs(&self) -> f64 {
        self.frames() as f64 / f64::from(self.sample_rate)
    }

    /// Miks do mono (średnia kanałów).
    pub fn to_mono(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.frames());
        downmix_to_mono(&self.samples, self.channels, &mut out);
        out
    }
}

/// Dekoduje cały plik do pamięci.
pub fn decode_all(path: &Path) -> Result<DecodedAudio, DecodeError> {
    read_to_end(open(path)?.as_mut())
}

/// Czyta strumień do końca (od bieżącej pozycji).
pub fn read_to_end(stream: &mut dyn AudioStream) -> Result<DecodedAudio, DecodeError> {
    let info = stream.info().clone();
    let capacity = info
        .total_frames
        .map_or(0, |f| f as usize * usize::from(info.channels));
    let mut samples = Vec::with_capacity(capacity);
    let mut chunk = Vec::new();
    while stream.read_chunk(&mut chunk)? > 0 {
        samples.extend_from_slice(&chunk);
    }
    Ok(DecodedAudio {
        sample_rate: info.sample_rate,
        channels: info.channels,
        samples,
    })
}

/// Dopisuje do `out` miks mono (średnia kanałów) z próbek przeplatanych.
pub fn downmix_to_mono(interleaved: &[f32], channels: u16, out: &mut Vec<f32>) {
    let ch = usize::from(channels.max(1));
    if ch == 1 {
        out.extend_from_slice(interleaved);
        return;
    }
    let scale = 1.0 / ch as f32;
    out.extend(
        interleaved
            .chunks_exact(ch)
            .map(|frame| frame.iter().sum::<f32>() * scale),
    );
}

/// Przepisuje próbki przeplatane z `from` kanałów na `to` kanałów
/// (nadmiarowe kanały są pomijane, brakujące wypełniane pierwszym kanałem).
/// Używane, gdy dekoder w trakcie pliku zmieni liczbę kanałów.
pub(crate) fn remap_channels(samples: &mut Vec<f32>, from: usize, to: usize) {
    if from == to || from == 0 || to == 0 {
        return;
    }
    let frames = samples.len() / from;
    let mut out = Vec::with_capacity(frames * to);
    for frame in samples.chunks_exact(from) {
        out.extend((0..to).map(|c| frame.get(c).copied().unwrap_or(frame[0])));
    }
    *samples = out;
}

/// Pomocnik do przewijania: odcina z początku fragmentu ramki przed `target`.
/// `start` to numer pierwszej ramki fragmentu. Zwraca liczbę pozostałych ramek.
pub(crate) fn trim_before(
    samples: &mut Vec<f32>,
    channels: usize,
    start: u64,
    target: u64,
) -> usize {
    let frames = samples.len() / channels;
    if start >= target {
        return frames;
    }
    let skip = (target - start).min(frames as u64) as usize;
    samples.drain(..skip * channels);
    frames - skip
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_srednia_kanalow() {
        let mut out = Vec::new();
        downmix_to_mono(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5, 0.0]);
        out.clear();
        downmix_to_mono(&[0.1, 0.2], 1, &mut out);
        assert_eq!(out, vec![0.1, 0.2]);
    }

    #[test]
    fn remap_kanalow() {
        let mut s = vec![1.0, 2.0, 3.0, 4.0];
        remap_channels(&mut s, 2, 1);
        assert_eq!(s, vec![1.0, 3.0]);
        remap_channels(&mut s, 1, 2);
        assert_eq!(s, vec![1.0, 1.0, 3.0, 3.0]);
    }

    #[test]
    fn trim_przed_celem() {
        let mut s = vec![0.0, 0.0, 1.0, 1.0, 2.0, 2.0];
        assert_eq!(trim_before(&mut s, 2, 10, 11), 2);
        assert_eq!(s, vec![1.0, 1.0, 2.0, 2.0]);
        assert_eq!(trim_before(&mut s, 2, 0, 100), 0);
        assert!(s.is_empty());
        let mut s = vec![5.0];
        assert_eq!(trim_before(&mut s, 1, 7, 3), 1);
    }

    #[test]
    fn decoded_audio_dlugosc_i_mono() {
        let a = DecodedAudio {
            sample_rate: 4,
            channels: 2,
            samples: vec![0.0, 1.0, 1.0, 1.0],
        };
        assert_eq!(a.frames(), 2);
        assert!((a.duration_secs() - 0.5).abs() < 1e-9);
        assert_eq!(a.to_mono(), vec![0.5, 1.0]);
    }

    #[test]
    fn open_odrzuca_wideo_bez_czytania_pliku() {
        assert!(matches!(
            open(Path::new("nie_istnieje.mp4")),
            Err(DecodeError::VideoNotSupported)
        ));
        assert!(matches!(
            open(Path::new("nie_istnieje.mp3")),
            Err(DecodeError::Io(_))
        ));
    }
}
