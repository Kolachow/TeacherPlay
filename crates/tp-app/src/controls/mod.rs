//! Pasek sterowania, ikony, skróty i pilot (Faza 3, zadanie 3).
//!
//! - [`actions`]: jedna tabela akcji ([`ACTIONS`]) – skróty klawiszowe, pilot prezentacyjny,
//!   przyciski i tooltipy czerpią z niej, [`Keymap`] pozwala nadpisać mapowanie,
//! - [`state`]: kroki tempa i włączanie przycisków ([`ControlInput::enabled`]),
//! - [`icons`]: ikony SVG z jednego katalogu (`assets/icons/`),
//! - [`bar`]: widget paska układu klasycznego.

pub mod actions;
pub mod bar;
pub mod icons;
pub mod state;

pub use actions::{match_events, Action, Keymap, ACTIONS};
pub use bar::{Bar, BarEvent, SilenceControls};
pub use icons::Icon;
pub use state::{snap_tempo, step_tempo, ControlInput};
