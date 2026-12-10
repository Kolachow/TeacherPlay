//! Dekoder oparty na Symphonii (MP3, WAV, OGG/Vorbis, FLAC, M4A/AAC).

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase, Timestamp};

use crate::decode::{
    check_stream_params, remap_channels, trim_before, AudioStream, Backend, DecodeError, StreamInfo,
};
use crate::format::AudioFormat;
use crate::ogg_fix;

/// Najwięcej uszkodzonych pakietów pod rząd, które zastępujemy ciszą. Potem
/// `read_chunk` zwraca błąd (plik bez dekodowalnego dźwięku albo bardzo długie uszkodzenie).
/// 100 pakietów to ok. 2,3 s AAC i 2,6 s MP3.
const MAX_BAD_PACKETS: u32 = 100;
/// Najdłuższa cisza wstawiana za jeden uszkodzony pakiet (dłuższy czas pakietu = błędny
/// nagłówek; wtedy pakiet jest po prostu pomijany).
const MAX_BAD_PACKET_SECS: f64 = 4.0;

pub(crate) struct SymphoniaStream {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    info: StreamInfo,
    /// Numer ramki, od której zaczyna się następny zdekodowany fragment.
    next_frame: u64,
    /// Po przewinięciu: ramki przed tym numerem są odrzucane.
    seek_target: Option<u64>,
    /// Przewinięto za koniec – kolejne odczyty zwracają koniec strumienia.
    past_end: bool,
    /// Uszkodzone pakiety pod rząd.
    bad_run: u32,
}

fn codec_err(e: SymError) -> DecodeError {
    match e {
        SymError::IoError(io) => DecodeError::Io(io),
        other => DecodeError::Codec(other.to_string()),
    }
}

fn probe_reader(
    source: Box<dyn MediaSource>,
    format: AudioFormat,
) -> Result<Box<dyn FormatReader>, SymError> {
    let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    hint.with_extension(format.extension());
    symphonia::default::get_probe().probe(
        &hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    )
}

impl SymphoniaStream {
    pub(crate) fn open(path: &Path, format: AudioFormat) -> Result<Self, DecodeError> {
        let file = File::open(path)?;
        let reader = match probe_reader(Box::new(file), format) {
            Ok(r) => r,
            // Ucięty OGG: druga próba z naprawioną w pamięci ostatnią stroną (P3-D1).
            Err(e) => match open_truncated_ogg(path, format) {
                Some(r) => r,
                // Błędy wewnątrz pliku (także nieoczekiwany EOF) to błędy formatu, a nie
                // I/O – dzięki temu `open` spróbuje jeszcze Media Foundation.
                None => return Err(DecodeError::Codec(format!("probe failed: {e}"))),
            },
        };
        Self::from_reader(reader, format)
    }

    fn from_reader(
        reader: Box<dyn FormatReader>,
        format: AudioFormat,
    ) -> Result<Self, DecodeError> {
        if reader
            .tracks()
            .iter()
            .any(|t| t.track_type() == Some(TrackType::Video))
        {
            return Err(DecodeError::VideoNotSupported);
        }

        let track = reader
            .default_track(TrackType::Audio)
            .or_else(|| reader.first_track(TrackType::Audio))
            .ok_or(DecodeError::NoAudioTrack)?;
        let Some(CodecParameters::Audio(params)) = track.codec_params.as_ref() else {
            return Err(DecodeError::NoAudioTrack);
        };
        let params = params.clone();
        let track_id = track.id;
        let time_base = track.time_base;

        // Parametry z nagłówka sprawdzamy, zanim cokolwiek przygotuje bufory (P3-W1).
        let sample_rate = params
            .sample_rate
            .ok_or_else(|| DecodeError::Codec("unknown sample rate".into()))?;
        let channels = params
            .channels
            .as_ref()
            .map(|c| c.count())
            .filter(|&c| c > 0)
            .unwrap_or(0);
        check_stream_params(sample_rate, channels.max(1))?;

        let total_frames = track.num_frames.or_else(|| {
            let (tb, dur) = (track.time_base?, track.duration?);
            let secs = tb.calc_duration(dur)?.as_secs_f64();
            Some((secs * f64::from(sample_rate)).round() as u64)
        });

        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(codec_err)?;

        let mut stream = Self {
            reader,
            decoder,
            track_id,
            time_base,
            info: StreamInfo {
                format,
                backend: Backend::Symphonia,
                sample_rate,
                channels: u16::try_from(channels).unwrap_or(0),
                total_frames,
            },
            next_frame: 0,
            seek_target: None,
            past_end: false,
            bad_run: 0,
        };

        // Niektóre kontenery nie podają liczby kanałów – ustalamy ją z pierwszego pakietu.
        if stream.info.channels == 0 {
            stream.info.channels = stream.probe_channels()?;
        }
        check_stream_params(sample_rate, usize::from(stream.info.channels))?;
        Ok(stream)
    }

    /// Dekoduje pierwszy pakiet, żeby poznać liczbę kanałów, i wraca na początek.
    fn probe_channels(&mut self) -> Result<u16, DecodeError> {
        let mut buf = Vec::new();
        let mut bad = 0u32;
        let channels = loop {
            let packet = match self.reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Err(DecodeError::NoAudioTrack),
                Err(SymError::DecodeError(_)) if bad < MAX_BAD_PACKETS => {
                    bad += 1;
                    continue;
                }
                Err(e) => return Err(codec_err(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) if decoded.frames() > 0 => {
                    decoded.copy_to_vec_interleaved::<f32>(&mut buf);
                    break decoded.spec().channels().count();
                }
                Ok(_) => continue,
                Err(SymError::ResetRequired) => self.reset_decoder()?,
                Err(_) if bad < MAX_BAD_PACKETS => bad += 1,
                Err(e) => return Err(codec_err(e)),
            }
        };
        self.seek(0)?;
        u16::try_from(channels)
            .ok()
            .filter(|&c| c > 0)
            .ok_or(DecodeError::NoAudioTrack)
    }

    fn ts_to_frame(&self, ts: Timestamp) -> u64 {
        let rate = f64::from(self.info.sample_rate);
        match self.time_base {
            Some(tb) => {
                let secs = tb.calc_time_saturating(ts).as_secs_f64();
                (secs * rate).round().max(0.0) as u64
            }
            None => ts.get().max(0) as u64,
        }
    }

    /// Liczba ramek, które dałby pakiet (0 = nieznana albo nierealna).
    fn packet_frames(&self, packet: &Packet) -> usize {
        let rate = f64::from(self.info.sample_rate);
        let frames = match self.time_base {
            Some(tb) => tb
                .calc_duration(packet.dur)
                .map_or(0.0, |t| t.as_secs_f64() * rate),
            None => packet.dur.get() as f64,
        };
        if frames.is_finite() && frames > 0.0 && frames <= MAX_BAD_PACKET_SECS * rate {
            frames.round() as usize
        } else {
            0
        }
    }

    /// Liczy uszkodzony pakiet; po [`MAX_BAD_PACKETS`] pod rząd – błąd.
    fn note_bad_packet(&mut self, e: &SymError) -> Result<(), DecodeError> {
        self.bad_run += 1;
        if self.bad_run > MAX_BAD_PACKETS {
            self.bad_run = 0;
            return Err(DecodeError::Codec(format!(
                "more than {MAX_BAD_PACKETS} damaged packets in a row (last: {e})"
            )));
        }
        Ok(())
    }

    fn reset_decoder(&mut self) -> Result<(), DecodeError> {
        let Some(track) = self.reader.tracks().iter().find(|t| t.id == self.track_id) else {
            return Err(DecodeError::NoAudioTrack);
        };
        let Some(CodecParameters::Audio(params)) = track.codec_params.as_ref() else {
            return Err(DecodeError::NoAudioTrack);
        };
        self.decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(codec_err)?;
        Ok(())
    }
}

/// Ucięty OGG (sonda zawiodła): ostatnia strona naprawiona w pamięci, patrz [`ogg_fix`].
/// `None` – to nie jest taki przypadek albo naprawa nic nie daje.
fn open_truncated_ogg(path: &Path, format: AudioFormat) -> Option<Box<dyn FormatReader>> {
    let mut file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > ogg_fix::MAX_REPAIR_BYTES {
        return None;
    }
    let mut data = Vec::new();
    file.read_to_end(&mut data).ok()?;
    if !data.starts_with(b"OggS") {
        return None;
    }
    let tail = ogg_fix::find_truncated_tail(&data)?;

    // 1. przejście: strona z tymczasową pozycją – długości pakietów (ramki do zagrania).
    let first = ogg_fix::repaired(&data, &tail, ogg_fix::PROVISIONAL_GRANULE, false);
    let mut reader = probe_reader(Box::new(Cursor::new(first)), format).ok()?;
    let track_id = reader
        .default_track(TrackType::Audio)
        .or_else(|| reader.first_track(TrackType::Audio))?
        .id;
    let mut frames = 0u64;
    while let Ok(Some(p)) = reader.next_packet() {
        if p.track_id == track_id {
            frames = frames.saturating_add(p.dur.get());
        }
    }
    if frames == 0 {
        return None;
    }

    // 2. przejście: właściwa pozycja i znacznik końca strumienia.
    let granule = tail.prev_granule.saturating_add(frames);
    let fixed = ogg_fix::repaired(&data, &tail, granule, true);
    probe_reader(Box::new(Cursor::new(fixed)), format).ok()
}

impl AudioStream for SymphoniaStream {
    fn info(&self) -> &StreamInfo {
        &self.info
    }

    fn read_chunk(&mut self, out: &mut Vec<f32>) -> Result<usize, DecodeError> {
        let channels = usize::from(self.info.channels);
        if self.past_end {
            out.clear();
            return Ok(0);
        }
        loop {
            out.clear();
            let packet = match self.reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(0),
                Err(SymError::ResetRequired) => {
                    self.reset_decoder()?;
                    continue;
                }
                // Ucięty plik: traktujemy jak koniec strumienia.
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(0)
                }
                // Uszkodzone dane w kontenerze: czytnik je pomija, my liczymy błędy.
                Err(e @ SymError::DecodeError(_)) => {
                    self.note_bad_packet(&e)?;
                    continue;
                }
                Err(e) => return Err(codec_err(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded_channels = match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    self.bad_run = 0;
                    decoded.copy_to_vec_interleaved::<f32>(out);
                    decoded.spec().channels().count()
                }
                Err(SymError::ResetRequired) => {
                    self.reset_decoder()?;
                    continue;
                }
                // Uszkodzony pakiet (każdy błąd dekodera, np. AAC „program config”, P3-W2):
                // zamiast niego cisza o długości pakietu, żeby oś czasu odczytu po kolei
                // zgadzała się z przewijaniem (znaczniki czasu kontenera). Dekodowanie trwa dalej.
                Err(e) => {
                    self.note_bad_packet(&e)?;
                    let frames = self.packet_frames(&packet);
                    if frames == 0 {
                        continue;
                    }
                    out.resize(frames * channels, 0.0);
                    channels
                }
            };
            if decoded_channels == 0 || out.is_empty() {
                // Po przewinięciu pierwszy pakiet Vorbis tylko przygotowuje dekoder (0 ramek),
                // a dźwięk następnego zaczyna się dopiero za nim – bez tego pozycja po
                // przewinięciu OGG była o jeden pakiet (ok. 23 ms) za wcześnie względem dźwięku.
                if self.seek_target.is_some() {
                    self.next_frame += self.packet_frames(&packet) as u64;
                }
                continue;
            }
            remap_channels(out, decoded_channels, channels);

            let start = self.next_frame;
            let frames = out.len() / channels;
            self.next_frame += frames as u64;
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
        let secs = frame as f64 / f64::from(self.info.sample_rate);
        let time = Time::try_from_secs_f64(secs)
            .ok_or_else(|| DecodeError::Codec("invalid seek position".into()))?;
        let result = self.reader.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        );
        self.decoder.reset();
        self.past_end = false;
        self.bad_run = 0;
        match result {
            Ok(seeked) => {
                self.next_frame = self.ts_to_frame(seeked.actual_ts).min(frame);
                self.seek_target = Some(frame);
                Ok(())
            }
            // Przewinięcie za koniec: następny odczyt zwróci koniec strumienia.
            Err(SymError::SeekError(_)) if self.info.total_frames.is_some_and(|t| frame >= t) => {
                self.next_frame = frame;
                self.seek_target = None;
                self.past_end = true;
                Ok(())
            }
            Err(e) => Err(codec_err(e)),
        }
    }

    fn position(&self) -> u64 {
        self.seek_target.unwrap_or(self.next_frame)
    }
}
