//! Dekoder Windows Media Foundation (IMFSourceReader). Używany dla WMA oraz awaryjnie,
//! gdy Symphonia nie otworzy pliku. Wyjście: f32 przeplatane, oryginalna częstotliwość.

use std::path::Path;
use std::sync::OnceLock;

use windows::core::{GUID, PCWSTR};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSourceReader, MFAudioFormat_Float, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Audio, MFStartup, MFSTARTUP_NOSOCKET,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_PD_DURATION, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::{VT_I8, VT_UI8};

use crate::decode::{
    check_stream_params, remap_channels, trim_before, AudioStream, Backend, DecodeError, StreamInfo,
};
use crate::format::AudioFormat;

/// Jednostka czasu Media Foundation: 100 ns.
const HNS_PER_SEC: f64 = 10_000_000.0;

const AUDIO_STREAM: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

fn mf_err(e: windows::core::Error) -> DecodeError {
    DecodeError::MediaFoundation(format!("{:#010x}: {}", e.code().0, e.message()))
}

/// Inicjalizacja COM (MTA) na czas wywołania. Jeśli wątek ma już inny model (STA),
/// zostawiamy go – Source Reader bez callbacku jest wolnowątkowy.
struct ComGuard {
    owned: bool,
}

impl ComGuard {
    fn new() -> Self {
        // SAFETY: wywołanie bez parametru zarezerwowanego; para z CoUninitialize w Drop.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self { owned: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: zbalansowane z udanym CoInitializeEx w tym samym wątku.
            unsafe { CoUninitialize() };
        }
    }
}

/// MFStartup raz na proces (licznik referencji MF; nie wywołujemy MFShutdown).
fn ensure_mf_started() -> Result<(), DecodeError> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            // SAFETY: zwykłe wywołanie API z poprawną wersją.
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }.map_err(|e| e.message())
        })
        .clone()
        .map_err(DecodeError::MediaFoundation)
}

pub(crate) struct MfStream {
    reader: IMFSourceReader,
    info: StreamInfo,
    /// Liczba kanałów w bieżącym typie wyjściowym dekodera.
    decoder_channels: usize,
    next_frame: u64,
    seek_target: Option<u64>,
    ended: bool,
}

// SAFETY: IMFSourceReader używany synchronicznie (bez callbacku) jest bezpieczny
// wątkowo według dokumentacji MF; każde wywołanie metody inicjalizuje COM w wątku
// wołającym (ComGuard), więc strumień można przenieść do innego wątku.
unsafe impl Send for MfStream {}

impl MfStream {
    pub(crate) fn open(path: &Path, format: AudioFormat) -> Result<Self, DecodeError> {
        let _com = ComGuard::new();
        ensure_mf_started()?;

        let wide: Vec<u16> = path.as_os_str().encode_wide_null();
        // SAFETY: `wide` jest zakończone zerem i żyje do końca wywołania.
        let reader =
            unsafe { MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), None) }.map_err(|e| {
                if e.code().0 as u32 == 0xC00D_36C4 {
                    // MF_E_UNSUPPORTED_BYTESTREAM_TYPE
                    DecodeError::UnsupportedFormat(format.extension().to_owned())
                } else {
                    mf_err(e)
                }
            })?;

        // SAFETY: wywołania metod na poprawnym obiekcie COM.
        unsafe {
            if reader
                .GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0)
                .is_ok()
            {
                return Err(DecodeError::VideoNotSupported);
            }
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(mf_err)?;
            reader
                .SetStreamSelection(AUDIO_STREAM, true)
                .map_err(|_| DecodeError::NoAudioTrack)?;

            let wanted: IMFMediaType = MFCreateMediaType().map_err(mf_err)?;
            wanted
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .map_err(mf_err)?;
            wanted
                .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)
                .map_err(mf_err)?;
            reader
                .SetCurrentMediaType(AUDIO_STREAM, None, &wanted)
                .map_err(mf_err)?;
        }

        let (sample_rate, channels) = current_format(&reader)?;
        let total_frames = duration_hns(&reader)
            .map(|hns| (hns as f64 / HNS_PER_SEC * f64::from(sample_rate)).round() as u64);

        Ok(Self {
            reader,
            info: StreamInfo {
                format,
                backend: Backend::MediaFoundation,
                sample_rate,
                channels,
                total_frames,
            },
            decoder_channels: usize::from(channels),
            next_frame: 0,
            seek_target: None,
            ended: false,
        })
    }
}

/// Odczytuje częstotliwość i liczbę kanałów z bieżącego typu wyjściowego.
fn current_format(reader: &IMFSourceReader) -> Result<(u32, u16), DecodeError> {
    // SAFETY: wywołania metod na poprawnym obiekcie COM.
    unsafe {
        let mt = reader.GetCurrentMediaType(AUDIO_STREAM).map_err(mf_err)?;
        let rate = mt
            .GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)
            .map_err(mf_err)?;
        let ch = mt.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).map_err(mf_err)?;
        let ch = u16::try_from(ch)
            .ok()
            .filter(|&c| c > 0)
            .ok_or(DecodeError::NoAudioTrack)?;
        // Zakres częstotliwości i kanałów jak dla Symphonii (P3-W1).
        check_stream_params(rate, usize::from(ch))?;
        Ok((rate, ch))
    }
}

/// Długość z prezentacji źródła (100 ns), jeśli dostępna.
fn duration_hns(reader: &IMFSourceReader) -> Option<u64> {
    // SAFETY: odczyt PROPVARIANT zgodnie z jego polem `vt`, potem PropVariantClear.
    unsafe {
        let mut pv = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()?;
        let inner = &pv.Anonymous.Anonymous;
        let value = (inner.vt == VT_UI8).then(|| inner.Anonymous.uhVal);
        let _ = PropVariantClear(&mut pv);
        value
    }
}

trait EncodeWideNull {
    fn encode_wide_null(&self) -> Vec<u16>;
}

impl EncodeWideNull for std::ffi::OsStr {
    fn encode_wide_null(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(std::iter::once(0)).collect()
    }
}

impl AudioStream for MfStream {
    fn info(&self) -> &StreamInfo {
        &self.info
    }

    fn read_chunk(&mut self, out: &mut Vec<f32>) -> Result<usize, DecodeError> {
        out.clear();
        if self.ended {
            return Ok(0);
        }
        let _com = ComGuard::new();
        let channels = usize::from(self.info.channels);
        loop {
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample = None;
            // SAFETY: wskaźniki wyjściowe wskazują na lokalne zmienne.
            unsafe {
                self.reader
                    .ReadSample(
                        AUDIO_STREAM,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    )
                    .map_err(mf_err)?;
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                let (_, ch) = current_format(&self.reader)?;
                self.decoder_channels = usize::from(ch);
            }
            let Some(sample) = sample else {
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    self.ended = true;
                    return Ok(0);
                }
                continue;
            };

            // SAFETY: bufor zablokowany na czas kopiowania; długość podana przez MF.
            unsafe {
                let buffer = sample.ConvertToContiguousBuffer().map_err(mf_err)?;
                let mut ptr = std::ptr::null_mut();
                let mut len = 0u32;
                buffer
                    .Lock(&mut ptr, None, Some(&mut len))
                    .map_err(mf_err)?;
                let count = len as usize / std::mem::size_of::<f32>();
                if !ptr.is_null() && count > 0 {
                    // MF nie gwarantuje wyrównania do f32, więc czytamy bajty.
                    let bytes = std::slice::from_raw_parts(ptr, count * 4);
                    out.extend(
                        bytes
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|b| f32::from_le_bytes(*b)),
                    );
                }
                buffer.Unlock().map_err(mf_err)?;
            }
            if out.is_empty() {
                continue;
            }
            out.truncate(out.len() - out.len() % self.decoder_channels.max(1));
            remap_channels(out, self.decoder_channels, channels);

            let frames = out.len() / channels;
            // Po przewinięciu pozycję bierzemy ze znacznika czasu próbki.
            let start = if self.seek_target.is_some() {
                (ts.max(0) as f64 / HNS_PER_SEC * f64::from(self.info.sample_rate)).round() as u64
            } else {
                self.next_frame
            };
            self.next_frame = start + frames as u64;
            if let Some(target) = self.seek_target {
                if self.next_frame <= target {
                    continue;
                }
                self.seek_target = None;
                let left = trim_before(out, channels, start, target);
                if left == 0 {
                    continue;
                }
                return Ok(left);
            }
            return Ok(frames);
        }
    }

    fn seek(&mut self, frame: u64) -> Result<(), DecodeError> {
        if self.info.total_frames.is_some_and(|t| frame >= t) {
            self.ended = true;
            self.next_frame = frame;
            self.seek_target = None;
            return Ok(());
        }
        let _com = ComGuard::new();
        let hns = (frame as f64 / f64::from(self.info.sample_rate) * HNS_PER_SEC).round() as i64;
        let mut pv = PROPVARIANT::default();
        // SAFETY: ustawiamy wariant VT_I8 zgodnie z wymaganiem SetCurrentPosition.
        unsafe {
            let inner = &mut *pv.Anonymous.Anonymous;
            inner.vt = VT_I8;
            inner.Anonymous.hVal = hns;
            self.reader
                .SetCurrentPosition(&GUID::zeroed(), &pv)
                .map_err(mf_err)?;
        }
        self.ended = false;
        self.next_frame = frame;
        self.seek_target = Some(frame);
        Ok(())
    }

    fn position(&self) -> u64 {
        self.seek_target.unwrap_or(self.next_frame)
    }
}
