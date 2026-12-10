//! Silnik odtwarzania (PLAN.md §3.3): harmonogram → tempo → urządzenie.
//!
//! - [`Player`] – API dla UI: wczytanie, play/pauza, przeskoki, tempo, stan.
//! - [`Renderer`] – ten sam potok bez urządzenia (testy offline, renderowanie do bufora).
//! - wyjście: domyślne urządzenie Windows (cpal/WASAPI) albo wirtualne ([`OutputKind`]).
//!
//! Callback urządzenia nie alokuje i nie blokuje (kolejka SPSC `rtrb` + atomiki).
//! Opóźnienie przeskoku (seek, „Pomiń pauzę”) jest mierzone i podawane w
//! [`PlayerStatus::last_seek_latency`]; cel < 50 ms.

mod output;
mod player;
mod reader;
mod resample;
mod rt;
mod stretch;

pub use output::{OutputKind, VirtualClock};
pub use player::{OutputStatus, PlaybackState, Player, PlayerConfig, PlayerEvent, PlayerStatus};
pub use stretch::{clamp_tempo, RenderChunk, Renderer, ScheduleSwap, MAX_TEMPO, MIN_TEMPO};
