//! Strumień z próbek w pamięci – do testów silnika i renderowania offline bez plików.

use std::sync::Arc;

use crate::decode::{AudioStream, Backend, DecodeError, DecodedAudio, StreamInfo};
use crate::format::AudioFormat;

/// [`AudioStream`] odczytujący próbki przeplatane z pamięci (dokładny seek do ramki).
#[derive(Clone, Debug)]
pub struct MemoryStream {
    info: StreamInfo,
    samples: Arc<[f32]>,
    pos: u64,
    chunk_frames: usize,
}

impl MemoryStream {
    /// `samples` – próbki przeplatane (`frames * channels`).
    pub fn new(samples: impl Into<Arc<[f32]>>, sample_rate: u32, channels: u16) -> Self {
        let samples = samples.into();
        let channels = channels.max(1);
        let frames = (samples.len() / usize::from(channels)) as u64;
        Self {
            info: StreamInfo {
                format: AudioFormat::Wav,
                backend: Backend::Memory,
                sample_rate: sample_rate.max(1),
                channels,
                total_frames: Some(frames),
            },
            samples,
            pos: 0,
            chunk_frames: 1152,
        }
    }

    pub fn from_decoded(audio: DecodedAudio) -> Self {
        Self::new(audio.samples, audio.sample_rate, audio.channels)
    }

    /// Rozmiar fragmentu zwracanego przez `read_chunk` (domyślnie 1152 ramki jak MP3).
    pub fn with_chunk_frames(mut self, frames: usize) -> Self {
        self.chunk_frames = frames.max(1);
        self
    }

    fn frames(&self) -> u64 {
        self.info.total_frames.unwrap_or(0)
    }
}

impl AudioStream for MemoryStream {
    fn info(&self) -> &StreamInfo {
        &self.info
    }

    fn read_chunk(&mut self, out: &mut Vec<f32>) -> Result<usize, DecodeError> {
        out.clear();
        let remaining = self.frames().saturating_sub(self.pos);
        let n = remaining.min(self.chunk_frames as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        let ch = usize::from(self.info.channels);
        let start = self.pos as usize * ch;
        out.extend_from_slice(&self.samples[start..start + n * ch]);
        self.pos += n as u64;
        Ok(n)
    }

    fn seek(&mut self, frame: u64) -> Result<(), DecodeError> {
        self.pos = frame.min(self.frames());
        Ok(())
    }

    fn position(&self) -> u64 {
        self.pos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn czyta_i_przewija_do_ramki() {
        let samples: Vec<f32> = (0..20).map(|i| i as f32).collect();
        let mut s = MemoryStream::new(samples, 8000, 2).with_chunk_frames(3);
        let mut buf = Vec::new();
        assert_eq!(s.read_chunk(&mut buf).unwrap(), 3);
        assert_eq!(buf, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        s.seek(8).unwrap();
        assert_eq!(s.read_chunk(&mut buf).unwrap(), 2);
        assert_eq!(buf, [16.0, 17.0, 18.0, 19.0]);
        assert_eq!(s.read_chunk(&mut buf).unwrap(), 0);
        s.seek(100).unwrap();
        assert_eq!(s.position(), 10);
    }
}
