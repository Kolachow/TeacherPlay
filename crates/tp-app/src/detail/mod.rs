//! Linia szczegółowa i znaczniki (PLAN.md §2 p. 5, §5, §13).
//!
//! Od 1.1 linia szczegółowa przyjmuje wiele części z różnych nagrań (dane: `tp_store`
//! `detail_*`, odtwarzanie: `detail_sequence` → `Player::load_sequence`). Znaczniki
//! z opisami, które w 1.0 pokazywała linia jednego fragmentu, mają własny pasek nad widmem
//! w tym samym przybliżeniu co widmo.
//!
//! Podział:
//! - [`line`]: widget linii (części, przerwy, Start, kursor, przeciąganie),
//! - [`layout`]: rozmieszczenie części i miejsca upuszczenia (bez egui, testowane),
//! - [`marker_strip`]: pasek znaczników nad widmem,
//! - [`play`]: co gra PLAY, plan → odcinki silnika, opisy linii (bez egui, testowane),
//! - [`recordings`]: widma nagrań linii z cache na dysku (odświeżane, testowane),
//! - [`markers`]: komendy znaczników, opisy, kolory, etykiety, trafianie kliknięciem,
//! - [`anchor`]: skala czas ↔ piksel fragmentu; kotwica fragmentu z 1.0 (zgodność zapisu).
//!
//! Widgety niczego nie zapisują: zwracają zdarzenia; wywołujący zamienia je na komendy
//! i wykonuje przez `store.execute` (cofanie i ponawianie).

pub mod anchor;
pub mod layout;
pub mod line;
pub mod marker_strip;
pub mod markers;
pub mod play;
pub mod recordings;

pub use anchor::{DetailAnchor, FragmentScale};
pub use line::{DetailLineView, LineEvent, LinePart, LineState};
pub use marker_strip::{MarkerEvent, MarkerStrip, MarkerStripState};
