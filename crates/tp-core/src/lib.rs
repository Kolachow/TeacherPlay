//! tp-core: logika bez GUI (PLAN.md §3.2).
//!
//! - [`silence`]: detekcja ciszy – podział nagrania na pauzy i fragmenty z dźwiękiem.
//! - [`parts`]: automatyczny podział na części zadania (z wyniku detekcji ciszy).
//! - [`schedule`]: harmonogram odtwarzania – modyfikacje pauz, mapowanie czasu, nawigacja.

pub mod parts;
pub mod schedule;
pub mod silence;

pub use parts::{detect_parts, Part, PartParams};
pub use schedule::{
    Item, ItemKind, PauseAction, PauseOverride, Schedule, ScheduledSegment, TimeBase,
};
pub use silence::{LevelEnvelope, Segment, SegmentKind, Segmentation, SilenceParams, Threshold};
