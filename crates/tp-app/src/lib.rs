//! tp-app: interfejs eframe/egui (PLAN.md §5–7).
//!
//! - [`fonts`]: czcionka interfejsu z systemu (Segoe UI, bez czcionek w programie),
//! - [`file_dialog`]: okna „Otwórz”/„Zapisz jako” bez śladu w „Ostatnich” Windows,
//! - [`intake`]: sprawdzanie plików przed dodaniem do biblioteki, kolejka plików,
//! - [`window_state`]: rozmiar i położenie okna w sesji,
//! - [`theme`]: kolory i wygląd (widgety biorą kolory wyłącznie stąd),
//! - [`style`]: wymiary i elementy makiety A „Fluent Jasny” (karty, PLAY, suwaki),
//! - [`waveform`]: widget widma z etykietami długości, edycją pauz i „×”,
//! - [`controls`]: pasek sterowania, ikony SVG, skróty i pilot,
//! - [`detail`]: linia szczegółowa ze znacznikami,
//! - [`autosplit`]: auto-podział na części (podgląd i jedna komenda),
//! - [`panels`]: panele plików i playlist, menu kontekstowe, okna dialogowe,
//! - [`playhead`]: płynny kursor odtwarzania (interpolacja położenia między odczytami),
//! - [`layouts`]: trzy układy okna (Klasyczny, Studio, Lekcja) – plan rozmieszczenia,
//! - [`layout_view`]: rysowanie układów odporne na skalowanie i długie teksty,
//! - [`initial_language`]: język przy pierwszym uruchomieniu (z instalatora albo systemu),
//! - [`settings`]: okno „Ustawienia” (Wygląd, język, Aktualizacje, O programie),
//! - [`about`]: „O programie” – wersja, autor, licencja, odnośniki do plików licencji,
//! - [`renderer`]: ustawienia renderera wgpu (DirectX 12, FXC, mało pamięci),
//! - [`update`]: baner aktualizacji, powrót do poprzedniej wersji, tryb „pinned”,
//! - [`app`]: główne okno.

pub mod about;
pub mod app;
pub mod autosplit;
pub mod controls;
pub mod detail;
pub mod file_dialog;
pub mod fonts;
pub mod intake;
/// Wybór języka na starcie – wspólny z launcherem (`tp_launcher::language`).
pub use tp_launcher::language as initial_language;
pub mod layout_view;
pub mod layouts;
pub mod panels;
pub mod playhead;
pub mod renderer;
pub mod settings;
pub mod style;
pub mod theme;
pub mod toast;
pub mod update;
pub mod waveform;
pub mod window_state;
