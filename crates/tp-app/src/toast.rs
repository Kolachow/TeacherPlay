//! Dymki z krótkimi komunikatami (uwagi 13, 15 i 17, PLAN.md §13): tekst na prawie
//! nieprzezroczystej zaokrąglonej karcie w stylu makiety A, każdy sam znika po
//! [`TOAST_DURATION`] z krótkim zanikaniem.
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
//! Położenie (uwaga 17, [`ToastPlace`]): na wysokości listy „Wczytane pliki”, nie w widmie.
//! „Klasyczny” – dolna część karty „Wczytane pliki”, pod jej nagłówkiem z „+ Dodaj”;
//! „Studio” i otwarta szuflada „Lekcji” – panel boczny tuż pod nagłówkiem zakładki;
//! „Lekcja” bez szuflady – pod nagłówkiem „Lekcji”, po lewej, tam gdzie otwiera się
//! szuflada z listą. Stos zawsze mieści się w oknie ([`stack_rects`]).
//!
//! Dwa rodzaje ([`ToastKind`]): informacja (obrys karty) i błąd – gruby obrys i pasek
//! z lewej w kolorze błędu motywu. Kolory wyłącznie z motywu ([`Surface`]). Odświeżanie
//! tylko wtedy, gdy dymek się zmienia (start zanikania, klatki zanikania, koniec), w
//! spoczynku żadnych klatek.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, FontId, Id, LayerId, Order, Rect, Stroke, Vec2,
};

use crate::style;
use crate::theme::Surface;

/// Jak długo dymek jest widoczny (razem z zanikaniem).
pub const TOAST_DURATION: Duration = Duration::from_secs(5);
/// Zanikanie na końcu [`TOAST_DURATION`].
pub const TOAST_FADE: Duration = Duration::from_millis(400);
/// Krycie tła dymka (prawie pełne – tekst wyraźny na każdym tle pod spodem, uwaga 17).
pub const TOAST_ALPHA: f32 = 0.95;
/// Najwięcej dymków widocznych naraz.
pub const MAX_VISIBLE: usize = 3;
/// Odstęp między klatkami zanikania.
const FADE_FRAME: Duration = Duration::from_millis(16);
/// Najszerszy dymek (punkty egui); dłuższy tekst się zawija.
const MAX_WIDTH: f32 = 520.0;
/// Najwęższe zawijanie tekstu (bardzo wąska karta).
const MIN_WRAP: f32 = 100.0;
/// Odstęp dymka od krawędzi okna i od boków obszaru.
const EDGE_GAP: f32 = 8.0;
/// Odstęp stosu od nagłówka nad nim (gdy stos zaczyna się od góry obszaru).
const TOP_GAP: f32 = 4.0;
/// Odstęp między dymkami w stosie.
const STACK_GAP: f32 = 6.0;
const PAD: egui::Vec2 = vec2(14.0, 8.0);
/// Pasek z lewej i grubość obrysu dymka błędu.
const ERROR_BAR: f32 = 4.0;
const ERROR_STROKE: f32 = 2.0;

/// Do której krawędzi obszaru przylega stos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Najnowszy przy dolnej krawędzi, starsze nad nim.
    Bottom,
    /// Najstarszy przy górnej krawędzi, nowsze pod nim.
    Top,
}

/// Gdzie rysować stos dymków: obszar (wyśrodkowany w nim w poziomie) i krawędź.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToastPlace {
    pub area: Rect,
    pub anchor: Anchor,
}

impl ToastPlace {
    /// „Klasyczny”: dolna część karty „Wczytane pliki” (`card` – wnętrze karty) pod jej
    /// nagłówkiem (`header_bottom` – dół wiersza z tytułem i „+ Dodaj”).
    pub fn files_card(card: Rect, header_bottom: f32) -> Self {
        Self {
            area: below(card, header_bottom),
            anchor: Anchor::Bottom,
        }
    }

    /// „Studio” i szuflada „Lekcji”: panel boczny z listami, od góry pod nagłówkiem
    /// zakładki (`header_bottom`), czyli w górnym rzędzie okna.
    pub fn side_panel(panel: Rect, header_bottom: f32) -> Self {
        Self {
            area: below(panel, header_bottom),
            anchor: Anchor::Top,
        }
    }

    /// „Lekcja” bez szuflady: pod nagłówkiem (`header` – jego obszar), po lewej, w kolumnie
    /// szerokości `width`, gdzie otwiera się szuflada z listą plików.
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

    /// Bez układu (zapas): u dołu okna.
    pub fn window(rect: Rect) -> Self {
        Self {
            area: rect,
            anchor: Anchor::Bottom,
        }
    }
}

/// Część `rect` poniżej `top` (nie mniej niż pusty pasek na dole).
fn below(rect: Rect, top: f32) -> Rect {
    Rect::from_min_max(
        pos2(rect.left(), top.clamp(rect.top(), rect.bottom())),
        rect.max,
    )
}

/// Szerokość zawijania tekstu w miejscu `place` (bez paska błędu): szerokość obszaru,
/// najwyżej [`MAX_WIDTH`] i nie więcej niż okno `bounds`.
pub fn wrap_width(place: &ToastPlace, bounds: Rect) -> f32 {
    let inner = |w: f32| w - 2.0 * PAD.x - 2.0 * EDGE_GAP;
    inner(place.area.width())
        .clamp(MIN_WRAP, MAX_WIDTH)
        .min(inner(bounds.width()))
        .max(1.0)
}

/// Prostokąty dymków o rozmiarach `sizes` (od najstarszego) w miejscu `place`, w oknie
/// `bounds`. Stos przylega do krawędzi obszaru; gdy się w nim nie mieści (małe okno,
/// duże skalowanie), zaczyna się od górnej krawędzi obszaru (pod nagłówkiem) i schodzi
/// niżej, ale nie poza okno. W poziomie – środek obszaru, przesunięty do wnętrza okna.
pub fn stack_rects(place: &ToastPlace, bounds: Rect, sizes: &[Vec2]) -> Vec<Rect> {
    if sizes.is_empty() {
        return Vec::new();
    }
    let total = stack_height(sizes);
    let area = place.area;
    // Obszar to wnętrze karty (margines karty już jest), więc przy dolnej krawędzi bez
    // dodatkowego odstępu; pod nagłówkiem mały odstęp.
    let mut top = if place.anchor == Anchor::Bottom && total <= area.height() {
        area.bottom() - total
    } else {
        area.top() + TOP_GAP
    };
    // Nie poza dół okna; w ostateczności (stos wyższy niż okno) nie poza górę.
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

/// Wysokość stosu dymków o rozmiarach `sizes` (z odstępami).
fn stack_height(sizes: &[Vec2]) -> f32 {
    sizes.iter().map(|s| s.y).sum::<f32>() + STACK_GAP * sizes.len().saturating_sub(1) as f32
}

/// Czy stos o wysokości `total` mieści się pod górną krawędzią obszaru, w oknie.
fn fits_below_top(place: &ToastPlace, bounds: Rect, total: f32) -> bool {
    total <= bounds.bottom() - EDGE_GAP - place.area.top() - TOP_GAP
}

/// Szersze zawijanie, gdy stos w wąskim obszarze byłby za wysoki: szerokość okna,
/// najwyżej [`MAX_WIDTH`].
fn wide_wrap(bounds: Rect) -> f32 {
    (bounds.width() - 2.0 * PAD.x - 2.0 * EDGE_GAP).clamp(1.0, MAX_WIDTH)
}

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
///
/// Czas dymków płynie tylko wtedy, gdy okno jest widoczne (D4 z `docs/review-faza9b.md`):
/// przy zminimalizowanym oknie zegar stoi ([`Self::set_window_visible`]), więc raport,
/// który przyszedł w tym czasie (np. koniec długiego importu), dostaje pełne 5 s po
/// przywróceniu okna, a dymek widoczny przed minimalizacją – resztę swojego czasu.
#[derive(Default, Debug)]
pub struct Toasts {
    visible: Vec<Toast>,
    queue: VecDeque<(String, ToastKind)>,
    /// Od kiedy okno jest niewidoczne (zminimalizowane); `None` – widoczne.
    hidden_since: Option<Instant>,
}

impl Toasts {
    /// Okno widoczne albo nie (zminimalizowane) w chwili `now`. Przy przywróceniu czas
    /// dymków przesuwa się o czas ukrycia.
    pub fn set_window_visible(&mut self, visible: bool, now: Instant) {
        match (visible, self.hidden_since) {
            (false, None) => self.hidden_since = Some(now),
            (true, Some(since)) => {
                let hidden = now.saturating_duration_since(since);
                for t in &mut self.visible {
                    t.shown += hidden;
                }
                self.hidden_since = None;
            }
            _ => {}
        }
    }

    /// Zegar dymków: przy niewidocznym oknie zatrzymany w chwili ukrycia.
    fn clock(&self, now: Instant) -> Instant {
        self.hidden_since.map_or(now, |since| since.min(now))
    }

    /// Pokazuje `text` od chwili `now` (albo w kolejce, gdy stos jest pełny). Ten sam
    /// widoczny lub czekający komunikat nie jest dodawany drugi raz – widoczny odnawia czas.
    pub fn show(&mut self, text: impl Into<String>, kind: ToastKind, now: Instant) {
        let text = text.into();
        let now = self.clock(now);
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
        let now = self.clock(now);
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
        let now = self.clock(now);
        self.visible.iter().rev().find_map(|t| t.opacity(now))
    }

    /// Kiedy narysować następną klatkę: najbliższy start zanikania albo klatka zanikania
    /// (koniec dymka wpuszcza też czekający); bez dymków albo przy niewidocznym oknie –
    /// nigdy (przywrócenie okna samo rysuje klatkę).
    pub fn next_repaint(&self, now: Instant) -> Option<Duration> {
        if self.hidden_since.is_some() {
            return None;
        }
        let next = self
            .visible
            .iter()
            .filter_map(|t| t.next_repaint(now))
            .min();
        // Czekający bez widocznych (np. przed pierwszą klatką) – od razu.
        next.or_else(|| (!self.queue.is_empty()).then_some(Duration::ZERO))
    }

    /// Rysuje stos dymków w miejscu `place` (zob. [`stack_rects`]; bez zaplanowania klatek –
    /// zob. [`Self::next_repaint`]); usuwa dymki, których czas minął. Zwraca prostokąty
    /// narysowanych dymków (od najstarszego).
    pub fn paint(&mut self, ctx: &egui::Context, place: ToastPlace, now: Instant) -> Vec<Rect> {
        let now = self.clock(now);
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
        // Wąski obszar i mało miejsca pod nagłówkiem (małe okno, duże skalowanie): szersze
        // dymki są niższe, więc stos nie wchodzi na nagłówek.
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

    /// D4: raport, który przyszedł przy zminimalizowanym oknie, czeka na jego powrót
    /// i dostaje pełne 5 s; dymek widoczny przed minimalizacją – resztę swojego czasu.
    #[test]
    fn czas_plynie_tylko_przy_widocznym_oknie() {
        let s = Duration::from_secs;
        let t0 = Instant::now();
        let mut toasts = Toasts::default();
        toasts.show("przed", ToastKind::Info, t0);
        // 1 s widoczny, potem okno zminimalizowane na 60 s.
        toasts.set_window_visible(false, t0 + s(1));
        assert_eq!(toasts.next_repaint(t0 + s(1)), None, "bez klatek w tle");
        // Raport z importu w trakcie minimalizacji.
        toasts.show("raport", ToastKind::Info, t0 + s(30));
        toasts.set_window_visible(false, t0 + s(40));
        assert_eq!(toasts.visible(t0 + s(59)).len(), 2, "w tle nic nie wygasa");
        let back = t0 + s(61);
        toasts.set_window_visible(true, back);
        assert_eq!(
            toasts.visible(back),
            vec![("przed", ToastKind::Info), ("raport", ToastKind::Info)]
        );
        assert_eq!(toasts.opacity(back), Some(1.0));
        assert!(toasts.next_repaint(back).is_some());
        // „przed” miał jeszcze 4 s, „raport” – pełne 5 s od powrotu okna.
        let after4 = back + s(4);
        assert_eq!(toasts.visible(after4), vec![("raport", ToastKind::Info)]);
        assert!(toasts.visible(back + TOAST_DURATION - FADE_FRAME).len() == 1);
        assert!(toasts.visible(back + TOAST_DURATION).is_empty());
        // Ponowne „widoczne” bez ukrycia nic nie przesuwa.
        toasts.set_window_visible(true, back + s(100));
        assert!(toasts.visible(back + TOAST_DURATION).is_empty());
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

    /// Klasyczny: karta „Wczytane pliki” pod nagłówkiem – stos u dołu karty, wyśrodkowany,
    /// najnowszy na dole, nic nad dołem nagłówka.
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

    /// Stos 3 wysokich dymków przy małym oknie i skalowaniu 100–200% (okno w punktach
    /// egui) w każdym miejscu: w całości w oknie, bez nachodzenia na siebie, pod nagłówkiem
    /// zawsze, gdy w oknie jest na to miejsce; zawijanie nie szersze niż okno.
    #[test]
    fn stos_miesci_sie_w_oknie() {
        let mut errors = Vec::new();
        for ppp in [1.0f32, 1.25, 1.5, 2.0] {
            for (w, h) in [(600.0, 400.0), (1300.0 / ppp, 850.0 / ppp), (800.0, 500.0)] {
                let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
                let header = Rect::from_min_max(pos2(6.0, 6.0), pos2(w - 6.0, 70.0));
                let places = [
                    // Karta plików prawie bez miejsca pod nagłówkiem (bardzo małe okno).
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
                            errors.push(format!("{w}x{h}@{ppp} {place:?}: {i} na nagłówku {r:?}"));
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
            // Przycisk na całe okno – dymek leży dokładnie nad nim.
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
        assert!(clicked, "kliknięcie przeszło przez dymek do przycisku");
        assert!(toasts.text(Instant::now()).is_some());
        assert!(!ctx.egui_wants_keyboard_input());
        // Fokus (jeśli jest) należy do przycisku, nie do dymka.
        let layer = layer();
        assert_ne!(ctx.layer_id_at(at), Some(layer));
    }
}
