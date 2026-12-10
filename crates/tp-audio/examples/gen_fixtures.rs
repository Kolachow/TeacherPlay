//! Generator syntetycznych plików testowych dla `tests/formats.rs`.
//!
//! Sygnał: 0,25 s ciszy, 1 s sinusa 440 Hz (amplituda 0,5), 0,25 s ciszy; 44,1 kHz.
//! WAV jest stereo (L = R), pozostałe mono. Kodery: WAV ręcznie, FLAC – `flacenc`,
//! OGG/Vorbis – `vorbis-enc` (czysty Rust), MP3/M4A(AAC)/WMA – Windows Media Foundation.
//!
//! Użycie: `cargo run -p tp-audio --example gen_fixtures [katalog]`
//! (domyślnie `crates/tp-audio/tests/fixtures`).

use std::error::Error;
use std::fs;
use std::num::{NonZeroU32, NonZeroU8};
use std::path::{Path, PathBuf};

const RATE: u32 = 44_100;
const SILENCE_S: f32 = 0.25;
const TONE_S: f32 = 1.0;
const AMP: f32 = 0.5;

fn signal() -> Vec<f32> {
    let s = (SILENCE_S * RATE as f32) as usize;
    let t = (TONE_S * RATE as f32) as usize;
    let mut v = vec![0.0; s];
    v.extend(
        (0..t).map(|i| AMP * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / RATE as f32).sin()),
    );
    v.extend(std::iter::repeat_n(0.0, s));
    v
}

fn to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16)
        .collect()
}

fn write_wav(path: &Path, mono: &[f32], channels: u16) -> std::io::Result<()> {
    let pcm = to_i16(mono);
    let data_len = (pcm.len() * usize::from(channels) * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * u32::from(channels) * 2).to_le_bytes());
    b.extend_from_slice(&(channels * 2).to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        for _ in 0..channels {
            b.extend_from_slice(&s.to_le_bytes());
        }
    }
    fs::write(path, b)
}

fn write_flac(path: &Path, mono: &[f32]) -> Result<(), Box<dyn Error>> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;

    let samples: Vec<i32> = to_i16(mono).into_iter().map(i32::from).collect();
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|e| format!("{e:?}"))?;
    let source = flacenc::source::MemSource::from_samples(&samples, 1, 16, RATE as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| format!("{e:?}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| format!("{e:?}"))?;
    let mut bytes = sink.as_slice().to_vec();
    // flacenc zapisuje w STREAMINFO min. rozmiar bloku = rozmiar ostatniego bloku, co łamie
    // specyfikację dla strumieni o stałym bloku i myli parser Symphonii. Ustawiamy min = max.
    if bytes.len() > 12 && &bytes[..4] == b"fLaC" {
        let (max_hi, max_lo) = (bytes[10], bytes[11]);
        bytes[8] = max_hi;
        bytes[9] = max_lo;
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn write_ogg(path: &Path, mono: &[f32]) -> Result<(), Box<dyn Error>> {
    use vorbis_enc::{BitrateManagementStrategy, EncoderBuilder};
    let mut enc = EncoderBuilder::new(
        NonZeroU32::new(RATE).ok_or("rate")?,
        NonZeroU8::new(1).ok_or("channels")?,
        Vec::new(),
    )
    .bitrate_management_strategy(BitrateManagementStrategy::QualityVbr {
        target_quality: 0.0,
    })
    .build()?;
    enc.encode_audio_block([mono])?;
    fs::write(path, enc.finish()?)?;
    Ok(())
}

#[cfg(windows)]
mod mf {
    //! Kodowanie przez Media Foundation Sink Writer (koder wybierany po rozszerzeniu).
    use super::*;
    use windows::core::{Interface, GUID, PCWSTR};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    pub fn init() -> windows::core::Result<()> {
        // SAFETY: inicjalizacja COM/MF dla procesu narzędzia.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
        }
    }

    /// Wybiera typ wyjściowy kodera: 44,1 kHz, mono, najmniejszy bitrate (mały plik).
    unsafe fn pick_output_type(subtype: &GUID) -> Result<IMFMediaType, Box<dyn Error>> {
        let types =
            MFTranscodeGetAudioOutputAvailableTypes(subtype, MFT_ENUM_FLAG_ALL.0 as u32, None)?;
        let mut best: Option<(u32, IMFMediaType)> = None;
        for i in 0..types.GetElementCount()? {
            let mt: IMFMediaType = types.GetElement(i)?.cast()?;
            let rate = mt.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0);
            let ch = mt.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0);
            let bps = mt
                .GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND)
                .unwrap_or(u32::MAX);
            if rate == RATE && ch == 1 && best.as_ref().is_none_or(|(b, _)| bps < *b) {
                best = Some((bps, mt));
            }
        }
        best.map(|(_, mt)| mt)
            .ok_or_else(|| "no matching encoder output type (44.1 kHz mono)".into())
    }

    pub fn encode(path: &Path, mono: &[f32], subtype: GUID) -> Result<(), Box<dyn Error>> {
        let pcm = to_i16(mono);
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let _ = fs::remove_file(path);
        // SAFETY: wywołania MF na poprawnych obiektach; bufory blokowane na czas kopiowania.
        unsafe {
            let out_type = pick_output_type(&subtype)?;
            let writer = MFCreateSinkWriterFromURL(PCWSTR(wide.as_ptr()), None, None)?;
            let stream = writer.AddStream(&out_type)?;

            let in_type = MFCreateMediaType()?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            in_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
            in_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
            in_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            in_type.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
            in_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 2)?;
            writer.SetInputMediaType(stream, &in_type, None)?;
            writer.BeginWriting()?;

            let chunk_frames = (RATE / 10) as usize;
            for (n, chunk) in pcm.chunks(chunk_frames).enumerate() {
                let bytes = chunk.len() * 2;
                let buffer = MFCreateMemoryBuffer(bytes as u32)?;
                let mut ptr = std::ptr::null_mut();
                buffer.Lock(&mut ptr, None, None)?;
                std::ptr::copy_nonoverlapping(chunk.as_ptr().cast::<u8>(), ptr, bytes);
                buffer.Unlock()?;
                buffer.SetCurrentLength(bytes as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                let t0 = (n * chunk_frames) as i64 * 10_000_000 / i64::from(RATE);
                let dur = chunk.len() as i64 * 10_000_000 / i64::from(RATE);
                sample.SetSampleTime(t0)?;
                sample.SetSampleDuration(dur)?;
                writer.WriteSample(stream, &sample)?;
            }
            writer.Finalize()?;
        }
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("fixtures")
        });
    fs::create_dir_all(&dir)?;
    let mono = signal();

    let report = |name: &str, r: Result<(), Box<dyn Error>>| match r {
        Ok(()) => {
            let len = fs::metadata(dir.join(name)).map(|m| m.len()).unwrap_or(0);
            println!("OK   {name} ({len} B)");
        }
        Err(e) => println!("BŁĄD {name}: {e}"),
    };

    report(
        "tone.wav",
        write_wav(&dir.join("tone.wav"), &mono, 2).map_err(Into::into),
    );
    report("tone.flac", write_flac(&dir.join("tone.flac"), &mono));
    report("tone.ogg", write_ogg(&dir.join("tone.ogg"), &mono));

    #[cfg(windows)]
    {
        use windows::Win32::Media::MediaFoundation::{
            MFAudioFormat_AAC, MFAudioFormat_MP3, MFAudioFormat_WMAudioV8,
        };
        mf::init()?;
        report(
            "tone.mp3",
            mf::encode(&dir.join("tone.mp3"), &mono, MFAudioFormat_MP3),
        );
        report(
            "tone.m4a",
            mf::encode(&dir.join("tone.m4a"), &mono, MFAudioFormat_AAC),
        );
        report(
            "tone.wma",
            mf::encode(&dir.join("tone.wma"), &mono, MFAudioFormat_WMAudioV8),
        );
    }
    Ok(())
}
