//! tp-core: logika bez GUI (PLAN.md §3.2).
//!
//! - [`silence`]: detekcja ciszy – podział nagrania na pauzy i fragmenty z dźwiękiem.
//! - [`parts`]: automatyczny podział na części zadania (z wyniku detekcji ciszy).
//! - [`schedule`]: harmonogram odtwarzania – modyfikacje pauz, mapowanie czasu, nawigacja.
//! - [`detail`]: linia szczegółowa – sekwencja części z różnych nagrań, plan dla silnika.

pub mod detail;
pub mod parts;
pub mod schedule;
pub mod silence;

pub use detail::{
    plan_sequence, DetailItem, DetailItemId, DetailLine, FrameRange, PlayFrom, RecordingHash,
    RecordingSource, SequencePlan, SequenceSegment, SkipReason, SkippedItem, StartMarker,
    DEFAULT_GAP_MS, MAX_DETAIL_ITEMS, MAX_GAP_MS, MAX_SOURCE_FRAMES,
};
pub use parts::{detect_parts, Part, PartParams};
pub use schedule::{
    Item, ItemKind, PauseAction, PauseOverride, Schedule, ScheduledSegment, TimeBase,
};
pub use silence::{LevelEnvelope, Segment, SegmentKind, Segmentation, SilenceParams, Threshold};
