//! Dymki z krótkimi komunikatami (uwagi 13 i 15, PLAN.md §13): tekst na półprzezroczystej
//! zaokrąglonej karcie w stylu makiety A, każdy sam znika po [`TOAST_DURATION`] z krótkim
//! zanikaniem.
//!
//! Dymki niczego nie blokują: są tylko rysowane na osobnej warstwie (bez [`egui::Area`]
//! i bez widgetów), więc nie przejmują fokusu ani klawiatury, a kliknięcia trafiają do
//! tego, co leży pod nimi.
//!
//! Żaden komunikat nie ginie niezauważony: kilka różnych komunikatów naraz układa się
//! w stos (najnowszy na dole), najwyżej [`MAX_VISIBLE`]; kolejne czekają w kolejce na
//! zwolnienie miejsca i dopiero wtedy liczą swoje 5 s. Ten sam tekst powtórzony, gdy
//! jest widoczny, tylko odnawia czas (nic się nie dubluje).
//!
//! Dwa rodzaje ([`ToastKind`]): informacja (obrys karty) i błąd – gruby obrys i pasek
//! z lewej w kolorze błędu motywu. Kolory wyłącznie z motywu ([`Surface`]). Odświeżanie
//! tylko wtedy, gdy dymek się zmienia (start zanikania, klatki zanikania, koniec), w
//! spoczynku żadnych klatek.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, FontId, Id, LayerId, Order, Rect, Stroke,
};

use crate::style;
use crate::theme::Surface;

/// Jak długo dymek jest widoczny (razem z zanikaniem).
pub const TOAST_DURATION: Duration = Duration::from_secs(5);
/// Zanikanie na końcu [`TOAST_DURATION`].
pub const TOAST_FADE: Duration = Duration::from_millis(400);
/// Krycie tła dymka (półprzezroczyste; tekst czytelny na dowolnym tle pod spodem).
pub const TOAST_ALPHA: f32 = 0.86;
/// Najwięcej dymków widocznych naraz (stos nie zasłania całego widma).
pub const MAX_VISIBLE: usize = 3;
/// Odstęp między klatkami zanikania.
const FADE_FRAME: Duration = Duration::from_millis(16);
/// Najszerszy dymek (punkty egui); dłuższy tekst się zawija.
const MAX_WIDTH: f32 = 520.0;
/// Odstęp dolnej krawędzi dymka od dołu obszaru (nad paskiem przewijania widma).
const BOTTOM_GAP: f32 = 28.0;
/// Odstęp między dymkami w stosie.
const STACK_GAP: f32 = 6.0;
const PAD: egui::Vec2 = vec2(14.0, 8.0);
/// Pasek z lewej i grubość obrysu dymka błędu.
const ERROR_BAR: f32 = 4.0;
const ERROR_STROKE: f32 = 2.0;

/// Warstwa dymków (nad oknami, bez obszaru do klikania).
fn layer() -> LayerId {
    LayerId::new(Order::Tooltip, Id::unique("tp-toast"))
}

/// Rodzaj dymka.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    /// Informacja bez decyzji.
    Info,
    /// Błąd, który wymaga uwagi (wyraźny wygląd błędu).
    Error,
}

#[derive(Debug)]
struct Toast {
    text: String,
    kind: ToastKind,
    shown: Instant,
}

impl Toast {
    fn opacity(&self, now: Instant) -> Option<f32> {
        let elapsed = now.saturating_duration_since(self.shown);
        if elapsed >= TOAST_DURATION {
            return None;
        }
        let fade_start = TOAST_DURATION - TOAST_FADE;
        Some(if elapsed <= fade_start {
            1.0
        } else {
            let left = (TOAST_DURATION - elapsed).as_secs_f32();
            (left / TOAST_FADE.as_secs_f32()).clamp(0.0, 1.0)
        })
    }

    fn next_repaint(&self, now: Instant) -> Option<Duration> {
        let elapsed = now.saturating_duration_since(self.shown);
        let fade_start = TOAST_DURATION - TOAST_FADE;
        if elapsed >= TOAST_DURATION {
            None
        } else if elapsed < fade_start {
            Some(fade_start - elapsed)
        } else {
            Some(FADE_FRAME.min(TOAST_DURATION - elapsed))
        }
    }
}

/// Widoczne dymki (stos) i kolejka czekających.
#[derive(Default, Debug)]
pub struct Toasts {
    visible: Vec<Toast>,
    queue: VecDeque<(String, ToastKind)>,
}

impl Toasts {
    /// Pokazuje `text` od chwili `now` (albo w kolejce, gdy stos jest pełny). Ten sam
    /// widoczny lub czekający komunikat nie jest dodawany drugi raz – widoczny odnawia czas.
    pub fn show(&mut self, text: impl Into<String>, kind: ToastKind, now: Instant) {
        let text = text.into();
        self.expire(now);
        if let Some(t) = self
            .visible
            .iter_mut()
            .find(|t| t.text == text && t.kind == kind)
        {
            t.shown = now;
            return;
        }
        if self.queue.iter().any(|(t, k)| *t == text && *k == kind) {
            return;
        }
        self.queue.push_back((text, kind));
        self.expire(now);
    }

    /// Usuwa dymki, których czas minął, i wpuszcza czekające na wolne miejsca.
    fn expire(&mut self, now: Instant) {
        self.visible.retain(|t| t.opacity(now).is_some());
        while self.visible.len() < MAX_VISIBLE {
            let Some((text, kind)) = self.queue.pop_front() else {
                break;
            };
            self.visible.push(Toast {
                text,
                kind,
                shown: now,
            });
        }
    }

    /// Teksty widocznych dymków (od najstarszego) z rodzajem.
    pub fn visible(&self, now: Instant) -> Vec<(&str, ToastKind)> {
        self.visible
            .iter()
            .filter(|t| t.opacity(now).is_some())
            .map(|t| (t.text.as_str(), t.kind))
            .collect()
    }

    /// Wszystkie komunikaty: widoczne (od najstarszego), potem czekające w kolejce.
    pub fn pending(&self, now: Instant) -> Vec<(&str, ToastKind)> {
        let mut all = self.visible(now);
        all.extend(self.queue.iter().map(|(t, k)| (t.as_str(), *k)));
        all
    }

    /// Tekst najnowszego widocznego dymka.
    pub fn text(&self, now: Instant) -> Option<&str> {
        self.visible(now).last().map(|(t, _)| *t)
    }

    /// Liczba komunikatów czekających na miejsce w stosie.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Krycie najnowszego dymka w chwili `now` (1 do początku zanikania, potem liniowo
    /// do 0); `None` – dymka nie ma.
    pub fn opacity(&self, now: Instant) -> Option<f32> {
        self.visible.iter().rev().find_map(|t| t.opacity(now))
    }

    /// Kiedy narysować następną klatkę: najbliższy start zanikania albo klatka zanikania
    /// (koniec dymka wpuszcza też czekający); bez dymków – nigdy.
    pub fn next_repaint(&self, now: Instant) -> Option<Duration> {
        let next = self
            .visible
            .iter()
            .filter_map(|t| t.next_repaint(now))
            .min();
        // Czekający bez widocznych (np. przed pierwszą klatką) – od razu.
        next.or_else(|| (!self.queue.is_empty()).then_some(Duration::ZERO))
    }

    /// Rysuje stos dymków u dołu, na środku `area` (bez zaplanowania klatek – zob.
    /// [`Self::next_repaint`]); usuwa dymki, których czas minął.
    pub fn paint(&mut self, ctx: &egui::Context, area: Rect, now: Instant) {
        self.expire(now);
        if self.visible.is_empty() {
            return;
        }
        let surface = style::surface(ctx);
        let wrap = (area.width() - 2.0 * PAD.x - 16.0).clamp(80.0, MAX_WIDTH);
        let painter = ctx.layer_painter(layer());
        let radius = CornerRadius::same(style::CARD_RADIUS as u8);
        let mut bottom = area.bottom() - BOTTOM_GAP;
        // Od najnowszego (na dole) w górę.
        for toast in self.visible.iter().rev() {
            let Some(opacity) = toast.opacity(now) else {
                continue;
            };
            let colors = ToastColors::of(&surface, toast.kind);
            let galley = ctx.fonts_mut(|f| {
                f.layout(
                    toast.text.clone(),
                    FontId::proportional(style::TEXT_SIZE),
                    colors.text.gamma_multiply(opacity),
                    wrap,
                )
            });
            let lead = if toast.kind == ToastKind::Error {
                ERROR_BAR + 4.0
            } else {
                0.0
            };
            let size = galley.size() + 2.0 * PAD + vec2(lead, 0.0);
            let b = bottom.max(area.top() + size.y);
            let rect = Rect::from_min_size(pos2(area.center().x - size.x / 2.0, b - size.y), size);
            let mut shadow = style::card_shadow(&surface);
            shadow.color = shadow.color.gamma_multiply(opacity);
            painter.add(shadow.as_shape(rect, radius));
            painter.rect(
                rect,
                radius,
                colors.fill.gamma_multiply(opacity),
                Stroke::new(colors.stroke_width, colors.stroke.gamma_multiply(opacity)),
                egui::StrokeKind::Inside,
            );
            if toast.kind == ToastKind::Error {
                let bar = Rect::from_min_max(
                    pos2(rect.left() + PAD.y, rect.top() + PAD.y),
                    pos2(rect.left() + PAD.y + ERROR_BAR, rect.bottom() - PAD.y),
                );
                painter.rect_filled(
                    bar,
                    CornerRadius::same(2),
                    colors.stroke.gamma_multiply(opacity),
                );
            }
            painter.galley(rect.min + PAD + vec2(lead, 0.0), galley, colors.text);
            bottom = rect.top() - STACK_GAP;
        }
    }
}

/// Kolory dymka z motywu.
#[derive(Clone, Copy, Debug)]
pub struct ToastColors {
    /// Tło karty z alfą [`TOAST_ALPHA`].
    pub fill: Color32,
    /// Obrys (przy błędzie – kolor błędu, też pasek z lewej).
    pub stroke: Color32,
    pub stroke_width: f32,
    pub text: Color32,
}

impl ToastColors {
    /// Kolory informacji.
    pub fn new(s: &Surface) -> Self {
        Self::of(s, ToastKind::Info)
    }

    pub fn of(s: &Surface, kind: ToastKind) -> Self {
        let alpha = (TOAST_ALPHA * 255.0).round() as u8;
        let (stroke, stroke_width) = match kind {
            ToastKind::Info => (s.card_stroke, 1.0),
            ToastKind::Error => (s.error, ERROR_STROKE),
        };
        Self {
            fill: Color32::from_rgba_unmultiplied(s.card.r(), s.card.g(), s.card.b(), alpha),
            stroke,
            stroke_width,
            text: s.text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast, mix, Accent, Mode, Theme};

    #[test]
    fn znika_po_5_s_z_zanikaniem() {
        let t0 = Instant::now();
        let mut toasts = Toasts::default();
        assert_eq!(toasts.opacity(t0), None);
        assert_eq!(toasts.next_repaint(t0), None);
        toasts.show("x", ToastKind::Info, t0);
        assert_eq!(toasts.opacity(t0), Some(1.0));
        assert_eq!(toasts.text(t0), Some("x"));
        // Do początku zanikania jedna klatka zaplanowana na jego start, bez rysowania co klatkę.
        assert_eq!(toasts.next_repaint(t0), Some(TOAST_DURATION - TOAST_FADE));
        let before_fade = t0 + TOAST_DURATION - TOAST_FADE;
        assert_eq!(toasts.opacity(before_fade), Some(1.0));
        let mid_fade = t0 + TOAST_DURATION - TOAST_FADE / 2;
        let o = toasts.opacity(mid_fade).unwrap();
        assert!((o - 0.5).abs() < 0.01, "{o}");
        assert!(toasts.next_repaint(mid_fade).unwrap() <= FADE_FRAME);
        let almost = t0 + TOAST_DURATION - Duration::from_millis(1);
        assert!(toasts.opacity(almost).is_some());
        let end = t0 + TOAST_DURATION;
        assert_eq!(toasts.opacity(end), None);
        assert_eq!(toasts.text(end), None);
        assert_eq!(toasts.next_repaint(end), None);
    }

    /// Dwa różne komunikaty naraz: oba widoczne (stos), żaden nie ginie; ten sam tekst
    /// tylko odnawia czas.
    #[test]
    fn dwa_komunikaty_naraz_oba_widoczne() {
        let t0 = Instant::now();
        let mut toasts = Toasts::default();
        toasts.show("pierwszy", ToastKind::Info, t0);
        let t1 = t0 + Duration::from_secs(4);
        toasts.show("drugi", ToastKind::Error, t1);
        assert_eq!(
            toasts.visible(t1),
            vec![("pierwszy", ToastKind::Info), ("drugi", ToastKind::Error)]
        );
        // Każdy liczy swoje 5 s.
        assert_eq!(
            toasts.visible(t0 + TOAST_DURATION),
            vec![("drugi", ToastKind::Error)]
        );
        assert!(toasts.visible(t1 + TOAST_DURATION).is_empty());
        // Powtórzony tekst nie dubluje dymka, tylko odnawia czas.
        let mut toasts = Toasts::default();
        toasts.show("x", ToastKind::Info, t0);
        toasts.show("x", ToastKind::Info, t1);
        assert_eq!(toasts.visible(t1).len(), 1);
        assert_eq!(toasts.text(t0 + TOAST_DURATION), Some("x"));
    }

    /// Więcej komunikatów niż miejsc: nadmiar czeka w kolejce i pokazuje się po
    /// zniknięciu starszych, z pełnymi 5 s.
    #[test]
    fn nadmiar_czeka_w_kolejce() {
        let t0 = Instant::now();
        let mut toasts = Toasts::default();
        for i in 0..MAX_VISIBLE + 2 {
            toasts.show(format!("k{i}"), ToastKind::Info, t0);
        }
        assert_eq!(toasts.visible(t0).len(), MAX_VISIBLE);
        assert_eq!(toasts.queued(), 2);
        assert!(toasts.next_repaint(t0).is_some());
        let later = t0 + TOAST_DURATION;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            toasts.paint(ui.ctx(), ui.ctx().content_rect(), later);
        });
        out.textures_delta.clear();
        assert_eq!(
            toasts.visible(later),
            vec![
                (format!("k{MAX_VISIBLE}").as_str(), ToastKind::Info),
                (format!("k{}", MAX_VISIBLE + 1).as_str(), ToastKind::Info)
            ]
        );
        assert_eq!(toasts.queued(), 0);
        assert!(toasts.visible(later + TOAST_DURATION - FADE_FRAME).len() == 2);
    }

    /// Tekst na tle dymka (tło z alfą na oknie, karcie, akcencie, czerni i bieli – skrajne
    /// tła pod spodem) ma kontrast co najmniej 4,5 we wszystkich 12 motywach.
    #[test]
    fn kontrast_tekstu_dymka() {
        let mut errors = Vec::new();
        for mode in Mode::RESOLVED {
            for accent in Accent::ALL {
                let t = Theme::new(mode, accent);
                let s = Surface::new(mode, accent);
                let c = ToastColors::new(&s);
                let e = ToastColors::of(&s, ToastKind::Error);
                // Obrys i pasek błędu odróżniają się od karty (kontrast elementu ≥ 3).
                let card = mix(
                    s.window,
                    Color32::from_rgb(e.fill.r(), e.fill.g(), e.fill.b()),
                    TOAST_ALPHA,
                );
                if contrast(e.stroke, card) < 3.0 {
                    errors.push(format!("błąd {}/{}: obrys", t.mode.id(), t.accent.id()));
                }
                assert_eq!(e.text, c.text);
                let opaque = Color32::from_rgb(c.fill.r(), c.fill.g(), c.fill.b());
                for under in [s.window, s.card, s.accent, Color32::BLACK, Color32::WHITE] {
                    let bg = mix(under, opaque, TOAST_ALPHA);
                    let r = contrast(c.text, bg);
                    if r < 4.5 {
                        errors.push(format!(
                            "{}/{} na {under:?}: {r:.2}",
                            t.mode.id(),
                            t.accent.id()
                        ));
                    }
                }
            }
        }
        assert!(errors.is_empty(), "{errors:#?}");
    }

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, toasts: &mut Toasts) -> bool {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut clicked = false;
        let mut out = ctx.run_ui(raw, |ui| {
            // Przycisk na całe okno – dymek leży dokładnie nad nim.
            clicked = ui
                .add_sized(ui.available_size(), egui::Button::new("pod dymkiem"))
                .clicked();
            toasts.paint(ui.ctx(), ui.ctx().content_rect(), Instant::now());
        });
        out.textures_delta.clear();
        clicked
    }

    /// Dymek nie przejmuje kliknięć, fokusu ani klawiatury.
    #[test]
    fn dymek_nie_blokuje_wejscia() {
        let ctx = egui::Context::default();
        let mut toasts = Toasts::default();
        toasts.show(
            "Nagranie jest użyte w playlistach",
            ToastKind::Info,
            Instant::now(),
        );
        toasts.show("Brak pliku", ToastKind::Error, Instant::now());
        frame(&ctx, Vec::new(), &mut toasts);
        // Środek dymka: u dołu środka okna.
        let at = pos2(400.0, 600.0 - BOTTOM_GAP - 10.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&ctx, vec![egui::Event::PointerMoved(at)], &mut toasts);
        frame(&ctx, vec![press(true)], &mut toasts);
        let clicked = frame(&ctx, vec![press(false)], &mut toasts);
        assert!(clicked, "kliknięcie przeszło przez dymek do przycisku");
        assert!(toasts.text(Instant::now()).is_some());
        assert!(!ctx.egui_wants_keyboard_input());
        // Fokus (jeśli jest) należy do przycisku, nie do dymka.
        let layer = layer();
        assert_ne!(ctx.layer_id_at(at), Some(layer));
    }
}
