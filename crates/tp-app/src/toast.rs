//! Dymek z krótkim komunikatem (uwaga 13, PLAN.md §13): tekst na półprzezroczystej
//! zaokrąglonej karcie w stylu makiety A, sam znika po [`TOAST_DURATION`] z krótkim
//! zanikaniem.
//!
//! Dymek niczego nie blokuje: jest tylko rysowany na osobnej warstwie (bez [`egui::Area`]
//! i bez widgetów), więc nie przejmuje fokusu ani klawiatury, a kliknięcia trafiają do
//! tego, co leży pod nim. Naraz jest jeden dymek – kolejny komunikat zastępuje poprzedni
//! i liczy czas od nowa (nic się nie piętrzy nad przyciskami).
//!
//! Kolory wyłącznie z motywu ([`Surface`]): tło karty z alfą [`TOAST_ALPHA`], tekst
//! główny i obrys karty. Odświeżanie tylko wtedy, gdy dymek się zmienia (start
//! zanikania, klatki zanikania), w spoczynku żadnych klatek.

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
/// Odstęp między klatkami zanikania.
const FADE_FRAME: Duration = Duration::from_millis(16);
/// Najszerszy dymek (punkty egui); dłuższy tekst się zawija.
const MAX_WIDTH: f32 = 520.0;
/// Odstęp dolnej krawędzi dymka od dołu obszaru (nad paskiem przewijania widma).
const BOTTOM_GAP: f32 = 28.0;
const PAD: egui::Vec2 = vec2(14.0, 8.0);

/// Warstwa dymka (nad oknami, bez obszaru do klikania).
fn layer() -> LayerId {
    LayerId::new(Order::Tooltip, Id::unique("tp-toast"))
}

struct Toast {
    text: String,
    shown: Instant,
}

/// Bieżący dymek (najwyżej jeden).
#[derive(Default)]
pub struct Toasts {
    current: Option<Toast>,
}

impl Toasts {
    /// Pokazuje `text` od chwili `now`; poprzedni dymek znika od razu.
    pub fn show(&mut self, text: impl Into<String>, now: Instant) {
        self.current = Some(Toast {
            text: text.into(),
            shown: now,
        });
    }

    /// Tekst widocznego dymka.
    pub fn text(&self, now: Instant) -> Option<&str> {
        self.opacity(now)
            .and(self.current.as_ref())
            .map(|t| t.text.as_str())
    }

    /// Krycie dymka w chwili `now` (1 do początku zanikania, potem liniowo do 0);
    /// `None` – dymka nie ma.
    pub fn opacity(&self, now: Instant) -> Option<f32> {
        let t = self.current.as_ref()?;
        let elapsed = now.saturating_duration_since(t.shown);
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

    /// Kiedy narysować następną klatkę: na początku zanikania, w trakcie co klatkę,
    /// po zniknięciu – nigdy.
    pub fn next_repaint(&self, now: Instant) -> Option<Duration> {
        let t = self.current.as_ref()?;
        let elapsed = now.saturating_duration_since(t.shown);
        let fade_start = TOAST_DURATION - TOAST_FADE;
        if elapsed >= TOAST_DURATION {
            None
        } else if elapsed < fade_start {
            Some(fade_start - elapsed)
        } else {
            Some(FADE_FRAME.min(TOAST_DURATION - elapsed))
        }
    }

    /// Rysuje dymek u dołu, na środku `area` (bez zaplanowania klatek – zob.
    /// [`Self::next_repaint`]); usuwa dymek, którego czas minął.
    pub fn paint(&mut self, ctx: &egui::Context, area: Rect, now: Instant) {
        let Some(opacity) = self.opacity(now) else {
            self.current = None;
            return;
        };
        let Some(toast) = self.current.as_ref() else {
            return;
        };
        let colors = ToastColors::new(&style::surface(ctx));
        let wrap = (area.width() - 2.0 * PAD.x - 16.0).clamp(80.0, MAX_WIDTH);
        let galley = ctx.fonts_mut(|f| {
            f.layout(
                toast.text.clone(),
                FontId::proportional(style::TEXT_SIZE),
                colors.text.gamma_multiply(opacity),
                wrap,
            )
        });
        let size = galley.size() + 2.0 * PAD;
        let bottom = (area.bottom() - BOTTOM_GAP).max(area.top() + size.y);
        let rect = Rect::from_min_size(pos2(area.center().x - size.x / 2.0, bottom - size.y), size);
        let painter = ctx.layer_painter(layer());
        let radius = CornerRadius::same(style::CARD_RADIUS as u8);
        let mut shadow = style::card_shadow(&style::surface(ctx));
        shadow.color = shadow.color.gamma_multiply(opacity);
        painter.add(shadow.as_shape(rect, radius));
        painter.rect(
            rect,
            radius,
            colors.fill.gamma_multiply(opacity),
            Stroke::new(1.0, colors.stroke.gamma_multiply(opacity)),
            egui::StrokeKind::Inside,
        );
        painter.galley(rect.min + PAD, galley, colors.text);
    }
}

/// Kolory dymka z motywu.
#[derive(Clone, Copy, Debug)]
pub struct ToastColors {
    /// Tło karty z alfą [`TOAST_ALPHA`].
    pub fill: Color32,
    pub stroke: Color32,
    pub text: Color32,
}

impl ToastColors {
    pub fn new(s: &Surface) -> Self {
        let alpha = (TOAST_ALPHA * 255.0).round() as u8;
        Self {
            fill: Color32::from_rgba_unmultiplied(s.card.r(), s.card.g(), s.card.b(), alpha),
            stroke: s.card_stroke,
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
        toasts.show("x", t0);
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

    #[test]
    fn kolejny_komunikat_zastepuje_poprzedni() {
        let t0 = Instant::now();
        let mut toasts = Toasts::default();
        toasts.show("pierwszy", t0);
        let t1 = t0 + Duration::from_secs(4);
        toasts.show("drugi", t1);
        assert_eq!(toasts.text(t1), Some("drugi"));
        // Czas liczony od nowego komunikatu.
        assert_eq!(toasts.opacity(t0 + TOAST_DURATION), Some(1.0));
        assert_eq!(toasts.text(t1 + TOAST_DURATION), None);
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
        toasts.show("Nagranie jest użyte w playlistach", Instant::now());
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
