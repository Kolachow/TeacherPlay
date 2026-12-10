//! Dymki z krĂłtkimi komunikatami (uwagi 13, 15 i 17, PLAN.md Â§13): tekst na prawie
//! nieprzezroczystej zaokrÄ…glonej karcie w stylu makiety A, kaĹĽdy sam znika po
//! [`TOAST_DURATION`] z krĂłtkim zanikaniem.
//!
//! Dymki niczego nie blokujÄ…: sÄ… tylko rysowane na osobnej warstwie (bez [`egui::Area`]
//! i bez widgetĂłw), wiÄ™c nie przejmujÄ… fokusu ani klawiatury, a klikniÄ™cia trafiajÄ… do
//! tego, co leĹĽy pod nimi.
//!
//! Ĺ»aden komunikat nie ginie niezauwaĹĽony: kilka rĂłĹĽnych komunikatĂłw naraz ukĹ‚ada siÄ™
//! w stos (najnowszy na dole), najwyĹĽej [`MAX_VISIBLE`]; kolejne czekajÄ… w kolejce na
//! zwolnienie miejsca i dopiero wtedy liczÄ… swoje 5 s. Ten sam tekst powtĂłrzony, gdy
//! jest widoczny, tylko odnawia czas (nic siÄ™ nie dubluje).
//!
//! PoĹ‚oĹĽenie (uwaga 17, [`ToastPlace`]): na wysokoĹ›ci listy â€žWczytane plikiâ€ť, nie w widmie.
//! â€žKlasycznyâ€ť â€“ dolna czÄ™Ĺ›Ä‡ karty â€žWczytane plikiâ€ť, pod jej nagĹ‚Ăłwkiem z â€ž+ Dodajâ€ť;
//! â€žStudioâ€ť i otwarta szuflada â€žLekcjiâ€ť â€“ panel boczny tuĹĽ pod nagĹ‚Ăłwkiem zakĹ‚adki;
//! â€žLekcjaâ€ť bez szuflady â€“ pod nagĹ‚Ăłwkiem â€žLekcjiâ€ť, po lewej, tam gdzie otwiera siÄ™
//! szuflada z listÄ…. Stos zawsze mieĹ›ci siÄ™ w oknie ([`stack_rects`]).
//!
//! Dwa rodzaje ([`ToastKind`]): informacja (obrys karty) i bĹ‚Ä…d â€“ gruby obrys i pasek
//! z lewej w kolorze bĹ‚Ä™du motywu. Kolory wyĹ‚Ä…cznie z motywu ([`Surface`]). OdĹ›wieĹĽanie
//! tylko wtedy, gdy dymek siÄ™ zmienia (start zanikania, klatki zanikania, koniec), w
//! spoczynku ĹĽadnych klatek.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, FontId, Id, LayerId, Order, Rect, Stroke, Vec2,
};

use crate::style;
use crate::theme::Surface;

/// Jak dĹ‚ugo dymek jest widoczny (razem z zanikaniem).
pub const TOAST_DURATION: Duration = Duration::from_secs(5);
/// Zanikanie na koĹ„cu [`TOAST_DURATION`].
pub const TOAST_FADE: Duration = Duration::from_millis(400);
/// Krycie tĹ‚a dymka (prawie peĹ‚ne â€“ tekst wyraĹşny na kaĹĽdym tle pod spodem, uwaga 17).
pub const TOAST_ALPHA: f32 = 0.95;
/// NajwiÄ™cej dymkĂłw widocznych naraz.
pub const MAX_VISIBLE: usize = 3;
/// OdstÄ™p miÄ™dzy klatkami zanikania.
const FADE_FRAME: Duration = Duration::from_millis(16);
/// Najszerszy dymek (punkty egui); dĹ‚uĹĽszy tekst siÄ™ zawija.
const MAX_WIDTH: f32 = 520.0;
/// NajwÄ™ĹĽsze zawijanie tekstu (bardzo wÄ…ska karta).
const MIN_WRAP: f32 = 100.0;
/// OdstÄ™p dymka od krawÄ™dzi okna i od bokĂłw obszaru.
const EDGE_GAP: f32 = 8.0;
/// OdstÄ™p stosu od nagĹ‚Ăłwka nad nim (gdy stos zaczyna siÄ™ od gĂłry obszaru).
const TOP_GAP: f32 = 4.0;
/// OdstÄ™p miÄ™dzy dymkami w stosie.
const STACK_GAP: f32 = 6.0;
const PAD: egui::Vec2 = vec2(14.0, 8.0);
/// Pasek z lewej i gruboĹ›Ä‡ obrysu dymka bĹ‚Ä™du.
const ERROR_BAR: f32 = 4.0;
const ERROR_STROKE: f32 = 2.0;

/// Do ktĂłrej krawÄ™dzi obszaru przylega stos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Najnowszy przy dolnej krawÄ™dzi, starsze nad nim.
    Bottom,
    /// Najstarszy przy gĂłrnej krawÄ™dzi, nowsze pod nim.
    Top,
}

/// Gdzie rysowaÄ‡ stos dymkĂłw: obszar (wyĹ›rodkowany w nim w poziomie) i krawÄ™dĹş.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToastPlace {
    pub area: Rect,
    pub anchor: Anchor,
}

impl ToastPlace {
    /// â€žKlasycznyâ€ť: dolna czÄ™Ĺ›Ä‡ karty â€žWczytane plikiâ€ť (`card` â€“ wnÄ™trze karty) pod jej
    /// nagĹ‚Ăłwkiem (`header_bottom` â€“ dĂłĹ‚ wiersza z tytuĹ‚em i â€ž+ Dodajâ€ť).
    pub fn files_card(card: Rect, header_bottom: f32) -> Self {
        Self {
            area: below(card, header_bottom),
            anchor: Anchor::Bottom,
        }
    }

    /// â€žStudioâ€ť i szuflada â€žLekcjiâ€ť: panel boczny z listami, od gĂłry pod nagĹ‚Ăłwkiem
    /// zakĹ‚adki (`header_bottom`), czyli w gĂłrnym rzÄ™dzie okna.
    pub fn side_panel(panel: Rect, header_bottom: f32) -> Self {
        Self {
            area: below(panel, header_bottom),
            anchor: Anchor::Top,
        }
    }

    /// â€žLekcjaâ€ť bez szuflady: pod nagĹ‚Ăłwkiem (`header` â€“ jego obszar), po lewej, w kolumnie
    /// szerokoĹ›ci `width`, gdzie otwiera siÄ™ szuflada z listÄ… plikĂłw.
    pub fn lesson(header: Rect, width: f32, window: Rect) -> Self {
        let right = (header.left() + width).min(header.right());
        Self {
            area: Rect::from_min_max(
                pos2(header.left(), header.bottom()),
                pos2(right, window.bottom().max(header.bottom())),
            ),
            anchor: Anchor::Top,
        }
    }

    /// Bez ukĹ‚adu (zapas): u doĹ‚u okna.
    pub fn window(rect: Rect) -> Self {
        Self {
            area: rect,
            anchor: Anchor::Bottom,
        }
    }
}

/// CzÄ™Ĺ›Ä‡ `rect` poniĹĽej `top` (nie mniej niĹĽ pusty pasek na dole).
fn below(rect: Rect, top: f32) -> Rect {
    Rect::from_min_max(
        pos2(rect.left(), top.clamp(rect.top(), rect.bottom())),
        rect.max,
    )
}

/// SzerokoĹ›Ä‡ zawijania tekstu w miejscu `place` (bez paska bĹ‚Ä™du): szerokoĹ›Ä‡ obszaru,
/// najwyĹĽej [`MAX_WIDTH`] i nie wiÄ™cej niĹĽ okno `bounds`.
pub fn wrap_width(place: &ToastPlace, bounds: Rect) -> f32 {
    let inner = |w: f32| w - 2.0 * PAD.x - 2.0 * EDGE_GAP;
    inner(place.area.width())
        .clamp(MIN_WRAP, MAX_WIDTH)
        .min(inner(bounds.width()))
        .max(1.0)
}

/// ProstokÄ…ty dymkĂłw o rozmiarach `sizes` (od najstarszego) w miejscu `place`, w oknie
/// `bounds`. Stos przylega do krawÄ™dzi obszaru; gdy siÄ™ w nim nie mieĹ›ci (maĹ‚e okno,
/// duĹĽe skalowanie), zaczyna siÄ™ od gĂłrnej krawÄ™dzi obszaru (pod nagĹ‚Ăłwkiem) i schodzi
/// niĹĽej, ale nie poza okno. W poziomie â€“ Ĺ›rodek obszaru, przesuniÄ™ty do wnÄ™trza okna.
pub fn stack_rects(place: &ToastPlace, bounds: Rect, sizes: &[Vec2]) -> Vec<Rect> {
    if sizes.is_empty() {
        return Vec::new();
    }
    let total = stack_height(sizes);
    let area = place.area;
    // Obszar to wnÄ™trze karty (margines karty juĹĽ jest), wiÄ™c przy dolnej krawÄ™dzi bez
    // dodatkowego odstÄ™pu; pod nagĹ‚Ăłwkiem maĹ‚y odstÄ™p.
    let mut top = if place.anchor == Anchor::Bottom && total <= area.height() {
        area.bottom() - total
    } else {
        area.top() + TOP_GAP
    };
    // Nie poza dĂłĹ‚ okna; w ostatecznoĹ›ci (stos wyĹĽszy niĹĽ okno) nie poza gĂłrÄ™.
    top = top
        .min(bounds.bottom() - EDGE_GAP - total)
        .max(bounds.top() + EDGE_GAP);
    let mut out = Vec::with_capacity(sizes.len());
    for size in sizes {
        let max_left = (bounds.right() - EDGE_GAP - size.x).max(bounds.left() + EDGE_GAP);
        let left = (area.center().x - size.x / 2.0).clamp(bounds.left() + EDGE_GAP, max_left);
        out.push(Rect::from_min_size(pos2(left, top), *size));
        top += size.y + STACK_GAP;
    }
    out
}

/// WysokoĹ›Ä‡ stosu dymkĂłw o rozmiarach `sizes` (z odstÄ™pami).
fn stack_height(sizes: &[Vec2]) -> f32 {
    sizes.iter().map(|s| s.y).sum::<f32>() + STACK_GAP * sizes.len().saturating_sub(1) as f32
}

/// Czy stos o wysokoĹ›ci `total` mieĹ›ci siÄ™ pod gĂłrnÄ… krawÄ™dziÄ… obszaru, w oknie.
fn fits_below_top(place: &ToastPlace, bounds: Rect, total: f32) -> bool {
    total <= bounds.bottom() - EDGE_GAP - place.area.top() - TOP_GAP
}

/// Szersze zawijanie, gdy stos w wÄ…skim obszarze byĹ‚by za wysoki: szerokoĹ›Ä‡ okna,
/// najwyĹĽej [`MAX_WIDTH`].
fn wide_wrap(bounds: Rect) -> f32 {
    (bounds.width() - 2.0 * PAD.x - 2.0 * EDGE_GAP).clamp(1.0, MAX_WIDTH)
}

/// Warstwa dymkĂłw (nad oknami, bez obszaru do klikania).
fn layer() -> LayerId {
    LayerId::new(Order::Tooltip, Id::unique("tp-toast"))
}

/// Rodzaj dymka.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    /// Informacja bez decyzji.
    Info,
    /// BĹ‚Ä…d, ktĂłry wymaga uwagi (wyraĹşny wyglÄ…d bĹ‚Ä™du).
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

/// Widoczne dymki (stos) i kolejka czekajÄ…cych.
#[derive(Default, Debug)]
pub struct Toasts {
    visible: Vec<Toast>,
    queue: VecDeque<(String, ToastKind)>,
}

impl Toasts {
    /// Pokazuje `text` od chwili `now` (albo w kolejce, gdy stos jest peĹ‚ny). Ten sam
    /// widoczny lub czekajÄ…cy komunikat nie jest dodawany drugi raz â€“ widoczny odnawia czas.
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

    /// Usuwa dymki, ktĂłrych czas minÄ…Ĺ‚, i wpuszcza czekajÄ…ce na wolne miejsca.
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

    /// Teksty widocznych dymkĂłw (od najstarszego) z rodzajem.
    pub fn visible(&self, now: Instant) -> Vec<(&str, ToastKind)> {
        self.visible
            .iter()
            .filter(|t| t.opacity(now).is_some())
            .map(|t| (t.text.as_str(), t.kind))
            .collect()
    }

    /// Wszystkie komunikaty: widoczne (od najstarszego), potem czekajÄ…ce w kolejce.
    pub fn pending(&self, now: Instant) -> Vec<(&str, ToastKind)> {
        let mut all = self.visible(now);
        all.extend(self.queue.iter().map(|(t, k)| (t.as_str(), *k)));
        all
    }

    /// Tekst najnowszego widocznego dymka.
    pub fn text(&self, now: Instant) -> Option<&str> {
        self.visible(now).last().map(|(t, _)| *t)
    }

    /// Liczba komunikatĂłw czekajÄ…cych na miejsce w stosie.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Krycie najnowszego dymka w chwili `now` (1 do poczÄ…tku zanikania, potem liniowo
    /// do 0); `None` â€“ dymka nie ma.
    pub fn opacity(&self, now: Instant) -> Option<f32> {
        self.visible.iter().rev().find_map(|t| t.opacity(now))
    }

    /// Kiedy narysowaÄ‡ nastÄ™pnÄ… klatkÄ™: najbliĹĽszy start zanikania albo klatka zanikania
    /// (koniec dymka wpuszcza teĹĽ czekajÄ…cy); bez dymkĂłw â€“ nigdy.
    pub fn next_repaint(&self, now: Instant) -> Option<Duration> {
        let next = self
            .visible
            .iter()
            .filter_map(|t| t.next_repaint(now))
            .min();
        // CzekajÄ…cy bez widocznych (np. przed pierwszÄ… klatkÄ…) â€“ od razu.
        next.or_else(|| (!self.queue.is_empty()).then_some(Duration::ZERO))
    }

    /// Rysuje stos dymkĂłw w miejscu `place` (zob. [`stack_rects`]; bez zaplanowania klatek â€“
    /// zob. [`Self::next_repaint`]); usuwa dymki, ktĂłrych czas minÄ…Ĺ‚. Zwraca prostokÄ…ty
    /// narysowanych dymkĂłw (od najstarszego).
    pub fn paint(&mut self, ctx: &egui::Context, place: ToastPlace, now: Instant) -> Vec<Rect> {
        self.expire(now);
        let shown: Vec<(&Toast, f32)> = self
            .visible
            .iter()
            .filter_map(|t| t.opacity(now).map(|o| (t, o)))
            .collect();
        if shown.is_empty() {
            return Vec::new();
        }
        let surface = style::surface(ctx);
        let bounds = ctx.content_rect();
        let lead = |kind| {
            if kind == ToastKind::Error {
                ERROR_BAR + 4.0
            } else {
                0.0
            }
        };
        let measure = |wrap: f32| {
            let galleys: Vec<_> = shown
                .iter()
                .map(|(toast, opacity)| {
                    let colors = ToastColors::of(&surface, toast.kind);
                    ctx.fonts_mut(|f| {
                        f.layout(
                            toast.text.clone(),
                            FontId::proportional(style::TEXT_SIZE),
                            colors.text.gamma_multiply(*opacity),
                            (wrap - lead(toast.kind)).max(1.0),
                        )
                    })
                })
                .collect::<Vec<_>>();
            let sizes: Vec<Vec2> = shown
                .iter()
                .zip(&galleys)
                .map(|((toast, _), g)| g.size() + 2.0 * PAD + vec2(lead(toast.kind), 0.0))
                .collect();
            (galleys, sizes)
        };
        let wrap = wrap_width(&place, bounds);
        let (mut galleys, mut sizes) = measure(wrap);
        // WÄ…ski obszar i maĹ‚o miejsca pod nagĹ‚Ăłwkiem (maĹ‚e okno, duĹĽe skalowanie): szersze
        // dymki sÄ… niĹĽsze, wiÄ™c stos nie wchodzi na nagĹ‚Ăłwek.
        let wide = wide_wrap(bounds);
        if wide > wrap + 1.0 && !fits_below_top(&place, bounds, stack_height(&sizes)) {
            (galleys, sizes) = measure(wide);
        }
        let rects = stack_rects(&place, bounds, &sizes);
        let painter = ctx.layer_painter(layer());
        let radius = CornerRadius::same(style::CARD_RADIUS as u8);
        for (((toast, opacity), galley), rect) in shown.iter().zip(galleys).zip(&rects) {
            let (opacity, rect) = (*opacity, *rect);
            let colors = ToastColors::of(&surface, toast.kind);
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
            painter.galley(
                rect.min + PAD + vec2(lead(toast.kind), 0.0),
                galley,
                colors.text,
            );
        }
        rects
    }
}

/// Kolory dymka z motywu.
#[derive(Clone, Copy, Debug)]
pub struct ToastColors {
    /// TĹ‚o karty z alfÄ… [`TOAST_ALPHA`].
    pub fill: Color32,
    /// Obrys (przy bĹ‚Ä™dzie â€“ kolor bĹ‚Ä™du, teĹĽ pasek z lewej).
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
        // Do poczÄ…tku zanikania jedna klatka zaplanowana na jego start, bez rysowania co klatkÄ™.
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

    /// Dwa rĂłĹĽne komunikaty naraz: oba widoczne (stos), ĹĽaden nie ginie; ten sam tekst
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
        // KaĹĽdy liczy swoje 5 s.
        assert_eq!(
            toasts.visible(t0 + TOAST_DURATION),
            vec![("drugi", ToastKind::Error)]
        );
        assert!(toasts.visible(t1 + TOAST_DURATION).is_empty());
        // PowtĂłrzony tekst nie dubluje dymka, tylko odnawia czas.
        let mut toasts = Toasts::default();
        toasts.show("x", ToastKind::Info, t0);
        toasts.show("x", ToastKind::Info, t1);
        assert_eq!(toasts.visible(t1).len(), 1);
        assert_eq!(toasts.text(t0 + TOAST_DURATION), Some("x"));
    }

    /// WiÄ™cej komunikatĂłw niĹĽ miejsc: nadmiar czeka w kolejce i pokazuje siÄ™ po
    /// znikniÄ™ciu starszych, z peĹ‚nymi 5 s.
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
            toasts.paint(ui.ctx(), ToastPlace::window(ui.ctx().content_rect()), later);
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

    /// Tekst na tle dymka (tĹ‚o z alfÄ… na oknie, karcie, akcencie, czerni i bieli â€“ skrajne
    /// tĹ‚a pod spodem) ma kontrast co najmniej 4,5 we wszystkich 12 motywach.
    #[test]
    fn kontrast_tekstu_dymka() {
        let mut errors = Vec::new();
        for mode in Mode::RESOLVED {
            for accent in Accent::ALL {
                let t = Theme::new(mode, accent);
                let s = Surface::new(mode, accent);
                let c = ToastColors::new(&s);
                let e = ToastColors::of(&s, ToastKind::Error);
                // Obrys i pasek bĹ‚Ä™du odrĂłĹĽniajÄ… siÄ™ od karty (kontrast elementu â‰Ą 3).
                let card = mix(
                    s.window,
                    Color32::from_rgb(e.fill.r(), e.fill.g(), e.fill.b()),
                    TOAST_ALPHA,
                );
                if contrast(e.stroke, card) < 3.0 {
                    errors.push(format!("bĹ‚Ä…d {}/{}: obrys", t.mode.id(), t.accent.id()));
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

    /// Klasyczny: karta â€žWczytane plikiâ€ť pod nagĹ‚Ăłwkiem â€“ stos u doĹ‚u karty, wyĹ›rodkowany,
    /// najnowszy na dole, nic nad doĹ‚em nagĹ‚Ăłwka.
    #[test]
    fn stos_u_dolu_karty_plikow() {
        let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(1300.0, 850.0));
        let card = Rect::from_min_max(pos2(20.0, 60.0), pos2(600.0, 330.0));
        let header = 100.0;
        let place = ToastPlace::files_card(card, header);
        let sizes = [vec2(200.0, 34.0), vec2(300.0, 52.0), vec2(150.0, 34.0)];
        let rects = stack_rects(&place, window, &sizes);
        assert_eq!(rects.len(), 3);
        assert!((rects[2].bottom() - card.bottom()).abs() < 0.01);
        for (r, s) in rects.iter().zip(sizes) {
            assert_eq!(r.size(), s);
            assert!((r.center().x - card.center().x).abs() < 0.01, "{r:?}");
            assert!(card.contains_rect(*r) && r.top() > header, "{r:?}");
        }
        assert!(rects[0].bottom() < rects[1].top() && rects[1].bottom() < rects[2].top());
    }

    /// Stos 3 wysokich dymkĂłw przy maĹ‚ym oknie i skalowaniu 100â€“200% (okno w punktach
    /// egui) w kaĹĽdym miejscu: w caĹ‚oĹ›ci w oknie, bez nachodzenia na siebie, pod nagĹ‚Ăłwkiem
    /// zawsze, gdy w oknie jest na to miejsce; zawijanie nie szersze niĹĽ okno.
    #[test]
    fn stos_miesci_sie_w_oknie() {
        let mut errors = Vec::new();
        for ppp in [1.0f32, 1.25, 1.5, 2.0] {
            for (w, h) in [(600.0, 400.0), (1300.0 / ppp, 850.0 / ppp), (800.0, 500.0)] {
                let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
                let header = Rect::from_min_max(pos2(6.0, 6.0), pos2(w - 6.0, 70.0));
                let places = [
                    // Karta plikĂłw prawie bez miejsca pod nagĹ‚Ăłwkiem (bardzo maĹ‚e okno).
                    ToastPlace::files_card(
                        Rect::from_min_max(pos2(6.0, 40.0), pos2(w * 0.4, 80.0)),
                        72.0,
                    ),
                    ToastPlace::files_card(
                        Rect::from_min_max(pos2(6.0, 40.0), pos2(w * 0.4, h * 0.45)),
                        72.0,
                    ),
                    ToastPlace::side_panel(
                        Rect::from_min_max(pos2(6.0, 40.0), pos2(310.0, h - 6.0)),
                        72.0,
                    ),
                    ToastPlace::lesson(header, 310.0, window),
                    ToastPlace::window(window),
                ];
                for place in places {
                    let wrap = wrap_width(&place, window);
                    if wrap + 2.0 * PAD.x > w - 2.0 * EDGE_GAP + 0.01 {
                        errors.push(format!("{w}x{h}@{ppp}: zawijanie {wrap}"));
                    }
                    let size = vec2(wrap + 2.0 * PAD.x, 70.0);
                    let rects = stack_rects(&place, window, &[size; MAX_VISIBLE]);
                    let header_bottom = place.area.top();
                    for (i, r) in rects.iter().enumerate() {
                        if !window.shrink(EDGE_GAP - 0.01).contains_rect(*r) {
                            errors.push(format!("{w}x{h}@{ppp} {place:?}: {i} poza oknem {r:?}"));
                        }
                        if r.top() < header_bottom {
                            errors
                                .push(format!("{w}x{h}@{ppp} {place:?}: {i} na nagĹ‚Ăłwku {r:?}"));
                        }
                        if rects.get(i + 1).is_some_and(|n| n.intersects(*r)) {
                            errors.push(format!("{w}x{h}@{ppp} {place:?}: {i} nachodzi"));
                        }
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
            // Przycisk na caĹ‚e okno â€“ dymek leĹĽy dokĹ‚adnie nad nim.
            clicked = ui
                .add_sized(ui.available_size(), egui::Button::new("pod dymkiem"))
                .clicked();
            toasts.paint(
                ui.ctx(),
                ToastPlace::window(ui.ctx().content_rect()),
                Instant::now(),
            );
        });
        out.textures_delta.clear();
        clicked
    }

    /// Dymek nie przejmuje klikniÄ™Ä‡, fokusu ani klawiatury.
    #[test]
    fn dymek_nie_blokuje_wejscia() {
        let ctx = egui::Context::default();
        let mut toasts = Toasts::default();
        toasts.show(
            "Nagranie jest uĹĽyte w playlistach",
            ToastKind::Info,
            Instant::now(),
        );
        toasts.show("Brak pliku", ToastKind::Error, Instant::now());
        frame(&ctx, Vec::new(), &mut toasts);
        // Ĺšrodek dymka: u doĹ‚u Ĺ›rodka okna.
        let at = pos2(400.0, 600.0 - EDGE_GAP - 10.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&ctx, vec![egui::Event::PointerMoved(at)], &mut toasts);
        frame(&ctx, vec![press(true)], &mut toasts);
        let clicked = frame(&ctx, vec![press(false)], &mut toasts);
        assert!(clicked, "klikniÄ™cie przeszĹ‚o przez dymek do przycisku");
        assert!(toasts.text(Instant::now()).is_some());
        assert!(!ctx.egui_wants_keyboard_input());
        // Fokus (jeĹ›li jest) naleĹĽy do przycisku, nie do dymka.
        let layer = layer();
        assert_ne!(ctx.layer_id_at(at), Some(layer));
    }
}
