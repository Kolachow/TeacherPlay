//! tp-audio: dekodowanie plików dźwiękowych i cache widma/RMS.
//!
//! - [`decode`]: strumieniowe dekodowanie (Symphonia; WMA i awaryjnie reszta przez
//!   Windows Media Foundation) do próbek `f32` z przewijaniem do ramki.
//! - [`peaks`]: wielopoziomowy cache min/max/RMS (okna ~10 ms) z zapisem binarnym.
//! - [`engine`]: silnik odtwarzania – harmonogram (`tp_core::schedule`), tempo
//!   0,25–2,0× bez zmiany wysokości (Signalsmith Stretch), wyjście cpal/WASAPI.
//!
//! Detekcja ciszy jest w `tp_core::silence` (korzysta z [`PeakCache::rms_db`]).

pub mod decode;
pub mod engine;
mod format;
mod memory;
#[cfg(windows)]
mod mf;
mod ogg_fix;
pub mod peaks;
mod sniff;
mod symph;

pub use decode::{
    decode_all, downmix_to_mono, open, open_with, probe, probe_kind, read_to_end, AudioStream,
    Backend, DecodeError, DecodedAudio, MediaKind, StreamInfo,
};
pub use engine::{
    OutputKind, OutputStatus, PlaybackMode, PlaybackState, Player, PlayerConfig, PlayerEvent,
    PlayerStatus, RangePlan, RangeStatus, Renderer, SegmentSource, SeqPos, SeqSegment,
    SequenceError, SequenceLayout, SequenceStatus, SharedStream,
};
pub use format::AudioFormat;
pub use memory::MemoryStream;
pub use peaks::{Bucket, CacheError, PeakBuilder, PeakCache};
