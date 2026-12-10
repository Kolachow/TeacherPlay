//! Styl makiety A „Fluent Jasny” (design/proposals/v1.1/README.md): wymiary (promienie,
//! odstępy, rozmiary pisma) i wspólne elementy – karty, przycisk główny, okrągły PLAY,
//! suwak z wypełnieniem w kolorze akcentu, pigułka wartości.
//!
//! Kolory nie są tu zapisane: przychodzą z motywu ([`Surface`] w `theme.rs`), który
//! [`crate::theme::Theme::apply`] zapisuje w kontekście egui – widgety czytają je przez
//! [`surface`]. Struktura stylu (promienie, odstępy) jest wspólna dla 12 motywów.

use eframe::egui::{
    self, vec2, Button, Color32, CornerRadius, Frame, Margin, Response, RichText, Shadow, Stroke,
    TextStyle, Ui,
};

use crate::controls::icons::Icon;
use crate::theme::{Accent, Mode, Surface};

/// Promień kart i okien.
pub const CARD_RADIUS: f32 = 8.0;
/// Promień przycisków i list rozwijanych.
pub const BUTTON_RADIUS: f32 = 6.0;
/// Odstęp między kartami i margines okna (makieta: 16).
pub const CARD_GAP: f32 = 16.0;
/// Odstęp przy małym oknie (np. 200% na ekranie 1300×850 px).
pub const CARD_GAP_COMPACT: f32 = 6.0;
/// Wewnętrzny margines karty (makieta: 12–16).
pub const CARD_PAD: f32 = 12.0;
/// Wysokość wiersza listy (makieta: wiersze co 32).
pub const ROW_HEIGHT: f32 = 32.0;
/// Średnica okrągłego przycisku PLAY na pasku sterowania.
pub const PLAY_SIZE: f32 = 44.0;
/// Grubość „pogrubienia” nagłówków (oś `wght` Segoe UI Variable; przy zwykłej Segoe UI
/// bez osi zmiennych tekst zostaje zwykły).
pub const STRONG_WEIGHT: f32 = 600.0;

/// Rozmiary pisma (punkty egui = piksele przy 100%): tekst 14, etykiety 12, nagłówki 15.
pub const TEXT_SIZE: f32 = 14.0;
pub const SMALL_SIZE: f32 = 12.0;
pub const HEADING_SIZE: f32 = 15.0;
/// Duży licznik czasu na pasku sterowania.
pub const CLOCK_SIZE: f32 = 26.0;

fn surface_id() -> egui::Id {
    egui::Id::unique("tp-style-surface")
}

/// Zapisuje tokeny motywu w kontekście (wywołuje [`crate::theme::Theme::apply`]).
pub fn set_surface(ctx: &egui::Context, surface: Surface) {
    ctx.data_mut(|d| d.insert_temp(surface_id(), surface));
}

/// Tokeny bieżącego motywu (bez motywu – jasny szafirowy, jak domyślnie).
pub fn surface(ctx: &egui::Context) -> Surface {
    ctx.data(|d| d.get_temp(surface_id()))
        .unwrap_or_else(|| Surface::new(Mode::Light, Accent::Sapphire))
}

/// Odstępy i rozmiary pisma egui według makiety (wspólne dla wszystkich motywów).
pub fn apply_style(style: &mut egui::Style) {
    use egui::FontId;
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(SMALL_SIZE)),
        (TextStyle::Body, FontId::proportional(TEXT_SIZE)),
        (TextStyle::Button, FontId::proportional(TEXT_SIZE)),
        (TextStyle::Heading, FontId::proportional(HEADING_SIZE)),
        (TextStyle::Monospace, FontId::monospace(TEXT_SIZE)),
    ]
    .into();
    let s = &mut style.spacing;
    s.item_spacing = vec2(8.0, 6.0);
    s.button_padding = vec2(12.0, 4.0);
    s.interact_size = vec2(36.0, 30.0);
    s.slider_width = 140.0;
    s.slider_rail_height = 4.0;
    s.menu_margin = Margin::same(6);
    s.window_margin = Margin::same(16);
    s.combo_height = 300.0;
    s.icon_width = 16.0;
    s.icon_width_inner = 9.0;
}

/// Gęstszy styl dla bardzo małego okna (np. 1300×850 px przy 200% albo okno minimalne):
/// pismo i odstępy jak w 1.0, żeby pasek, widmo i listy zmieściły się bez nakładania.
/// Ustawiany tylko w `Ui` układu ([`crate::layout_view::show_plan`]), nie globalnie.
pub fn apply_compact(style: &mut egui::Style) {
    use egui::FontId;
    for (ts, size) in [
        (TextStyle::Small, 11.0),
        (TextStyle::Body, 12.5),
        (TextStyle::Button, 12.5),
        (TextStyle::Heading, 14.0),
    ] {
        style.text_styles.insert(ts, FontId::proportional(size));
    }
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.5));
    let s = &mut style.spacing;
    s.item_spacing = vec2(6.0, 4.0);
    s.button_padding = vec2(6.0, 2.0);
    s.interact_size = vec2(32.0, 24.0);
    s.slider_width = 80.0;
}

/// Czy `ui` ma gęsty styl [`apply_compact`] (rozpoznawany po odstępie w przyciskach,
/// którego układ nie zmienia lokalnie – w odróżnieniu od wysokości wiersza).
pub fn is_dense(ui: &Ui) -> bool {
    ui.spacing().button_padding.x < 10.0
}

/// Czy okno jest tak małe, że układ używa [`apply_compact`] i węższych odstępów kart.
pub fn is_compact(available: egui::Vec2) -> bool {
    available.x < 900.0 || available.y < 560.0
}

/// Tekst pogrubiony (półgruby krój zmienny Segoe UI Variable).
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text.into())
        .strong()
        .variation(b"wght", STRONG_WEIGHT)
}

/// Tekst półgruby do rysowania farbą (wiersze list, etykiety długości na widmie).
pub fn strong_galley(
    ui: &Ui,
    text: String,
    font: egui::FontId,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    painter_strong_galley(ui.painter(), text, font, color)
}

/// Jak [`strong_galley`], z samym malarzem.
pub fn painter_strong_galley(
    painter: &egui::Painter,
    text: String,
    font: egui::FontId,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let format = egui::TextFormat {
        coords: egui::epaint::text::VariationCoords::new([(b"wght", STRONG_WEIGHT)]),
        ..egui::TextFormat::simple(font, color)
    };
    painter.layout_job(egui::text::LayoutJob::single_section(text, format))
}

/// Nagłówek panelu: 15 pt, półgruby.
pub fn heading(text: impl Into<String>) -> RichText {
    strong(text).text_style(TextStyle::Heading)
}

/// Odstęp kart dla dostępnego miejsca (mniejszy przy bardzo małym oknie).
pub fn card_gap(available: egui::Vec2) -> f32 {
    if is_compact(available) {
        CARD_GAP_COMPACT
    } else {
        CARD_GAP
    }
}

/// Cień karty: dwie warstwy z makiety (alfa 0,07 y+1 r9 i 0,042 y+4 r10) w jednej.
pub fn card_shadow(s: &Surface) -> Shadow {
    Shadow {
        offset: [0, 2],
        blur: 8,
        spread: 0,
        color: s.shadow,
    }
}

/// Biała karta z obrysem, promieniem 8 i cieniem. `outer` – połowa odstępu między kartami.
pub fn card_frame(s: &Surface, outer: f32, pad: f32) -> Frame {
    Frame {
        inner_margin: Margin::same(pad.round() as i8),
        outer_margin: Margin::same(outer.round() as i8),
        fill: s.card,
        stroke: Stroke::new(1.0, s.card_stroke),
        corner_radius: CornerRadius::same(CARD_RADIUS as u8),
        shadow: card_shadow(s),
    }
}

/// Pasek na tle okna (nagłówek z logo, nagłówek „Lekcji”) – bez karty.
pub fn strip_frame(outer: f32) -> Frame {
    Frame {
        inner_margin: Margin::symmetric(CARD_PAD as i8, 2),
        outer_margin: Margin::symmetric(outer.round() as i8, 0),
        ..Frame::NONE
    }
}

/// Przycisk główny (makieta: „+ Dodaj”, „Sprawdź aktualizacje teraz”): tło akcentu,
/// tekst w kolorze kontrastowym.
pub fn primary_button(ui: &Ui, text: &str, icon: Option<Icon>) -> Button<'static> {
    let s = surface(ui.ctx());
    let label = strong(text).color(s.on_accent);
    let button = match icon {
        Some(icon) => Button::image_and_text(icon.image(16.0).tint(s.on_accent), label),
        None => Button::new(label),
    };
    button.fill(s.accent).stroke(Stroke::new(1.0, s.accent))
}

/// Ramka pola tekstowego: zawsze widoczny obrys (po kliknięciu – w kolorze akcentu), tło
/// pola z motywu. Domyślny obrys egui przy fokusie ma kolor `selection.stroke` (tekst na
/// akcencie, w jasnym motywie biały), więc na białym polu ramka znikała (uwagi 1.1 pkt 1).
pub fn text_field_frame(ui: &Ui, focused: bool) -> Frame {
    let s = surface(ui.ctx());
    let stroke = if focused {
        Stroke::new(1.5, s.accent)
    } else {
        Stroke::new(1.0, s.button_stroke)
    };
    Frame {
        inner_margin: Margin::symmetric(6, 4),
        fill: s.field,
        stroke,
        corner_radius: CornerRadius::same(BUTTON_RADIUS as u8),
        ..Frame::NONE
    }
}

/// Rozmiar ikony w przycisku graficznym.
pub const ICON_BUTTON_ICON: f32 = 18.0;

/// Przycisk graficzny (sama ikona, uwagi autora 1.1 pkt 2): kwadrat o wysokości przycisku,
/// ikona w kolorze tekstu (wyszarzona, gdy nieaktywny), podpowiedź `tip` po najechaniu
/// (także na nieaktywnym) i nazwa `label` dla czytników ekranu (AccessKit). Fokus z
/// klawiatury (Tab) i Enter/Spacja jak w zwykłym przycisku.
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str, tip: &str, enabled: bool) -> Response {
    let side = ui.spacing().interact_size.y;
    let button = Button::image(icon.image(icon_side(ui)))
        .image_tint_follows_text_color(true)
        .min_size(vec2(side, side));
    let response = ui.add_enabled(enabled, button);
    label_for_screen_reader(&response, label, enabled);
    response.on_hover_text(tip).on_disabled_hover_text(tip)
}

/// Ikona przycisku graficznego: [`ICON_BUTTON_ICON`], ale nie wyższa niż wiersz przycisku
/// (w trybie kompaktowym przycisk nie podnosi wysokości nagłówka).
pub fn icon_side(ui: &Ui) -> f32 {
    let sp = ui.spacing();
    ICON_BUTTON_ICON
        .min(sp.interact_size.y - 2.0 * sp.button_padding.y)
        .max(10.0)
}

/// Nazwa przycisku bez tekstu dla czytników ekranu.
pub fn label_for_screen_reader(response: &Response, label: &str, enabled: bool) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
}

/// Przycisk menu ☰ (panele zwinięte przy małym oknie, uwagi 1.1 pkt 3): tło akcentu i biała
/// ikona jak inne przyciski główne – dobrze widoczny w każdym motywie i trybie.
pub fn menu_button<R>(
    ui: &mut Ui,
    label: &str,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Response {
    let s = surface(ui.ctx());
    let side = ui.spacing().interact_size.y;
    let button = Button::image(Icon::Menu.image(icon_side(ui)).tint(s.on_accent))
        .fill(s.accent)
        .stroke(Stroke::new(1.0, s.accent))
        .min_size(vec2(side, side));
    let (response, _) =
        egui::containers::menu::MenuButton::from_button(button).ui(ui, add_contents);
    label_for_screen_reader(&response, label, true);
    response.on_hover_text(label)
}

/// Przycisk przełączany / wyróżniony (makieta: „Pomiń pauzę” w pauzie): jasne tło akcentu,
/// obrys i tekst w kolorze akcentu.
pub fn accent_soft_button(ui: &Ui, button: Button<'static>) -> Button<'static> {
    let s = surface(ui.ctx());
    button
        .fill(s.accent_soft)
        .stroke(Stroke::new(1.0, s.accent))
}

/// Okrągły przycisk PLAY w kolorze akcentu z białą ikoną (rysowaną z SVG w rozdzielczości
/// ekranu).
pub fn round_button(ui: &Ui, icon: Icon, size: f32) -> Button<'static> {
    let s = surface(ui.ctx());
    Button::image(icon.image((size * 0.42).round()).tint(s.on_accent))
        .fill(s.accent)
        .stroke(Stroke::new(1.0, s.accent))
        .corner_radius(CornerRadius::same((size / 2.0).floor() as u8))
        .min_size(vec2(size, size))
}

/// Skala suwaka: liniowa z krokiem albo logarytmiczna.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    Linear { step: f64 },
    Log,
}

/// Suwak w stylu makiety (Fluent): ścieżka 4 pt, część do uchwytu w kolorze akcentu,
/// okrągły uchwyt (biała obwódka, środek akcentu). Przeciąganie, klik i strzałki ←/→
/// (z fokusem). Wartość pokazuje wywołujący obok. `changed()` przy każdej zmianie.
pub fn slider(
    ui: &mut Ui,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    scale: Scale,
    enabled: bool,
) -> Response {
    let s = surface(ui.ctx());
    let (lo, hi) = (*range.start(), *range.end());
    let to_t = |v: f64| match scale {
        Scale::Log => (v.max(lo).ln() - lo.ln()) / (hi.ln() - lo.ln()),
        Scale::Linear { .. } => (v - lo) / (hi - lo),
    };
    let from_t = |t: f64| {
        let t = t.clamp(0.0, 1.0);
        match scale {
            Scale::Log => (lo.ln() + t * (hi.ln() - lo.ln())).exp(),
            Scale::Linear { step } if step > 0.0 => {
                (lo + ((t * (hi - lo)) / step).round() * step).clamp(lo, hi)
            }
            Scale::Linear { .. } => lo + t * (hi - lo),
        }
    };
    let size = vec2(ui.spacing().slider_width, ui.spacing().interact_size.y);
    let sense = if enabled {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(size, sense);
    const HANDLE: f32 = 8.0;
    let (x0, x1) = (rect.left() + HANDLE, rect.right() - HANDLE);
    if enabled {
        let mut t = to_t(*value);
        let mut moved = false;
        if response.dragged() || response.clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                t = f64::from(((p.x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0));
                moved = true;
            }
        }
        if response.has_focus() {
            let step = match scale {
                Scale::Linear { step } if step > 0.0 => step / (hi - lo),
                _ => 0.02,
            };
            let (left, right) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                )
            });
            if left || right {
                t += if right { step } else { -step };
                moved = true;
            }
        }
        if moved {
            let new = from_t(t);
            if (new - *value).abs() > 1e-9 {
                *value = new;
                response.mark_changed();
            }
        }
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
        let y = rect.center().y;
        let rail = egui::Rect::from_min_max(egui::pos2(x0, y - 2.0), egui::pos2(x1, y + 2.0));
        p.rect_filled(rail, CornerRadius::same(2), fade(s.rail));
        let hx = x0 + (x1 - x0) * to_t(*value).clamp(0.0, 1.0) as f32;
        let fill = egui::Rect::from_min_max(rail.min, egui::pos2(hx, rail.max.y));
        p.rect_filled(fill, CornerRadius::same(2), fade(s.accent));
        let c = egui::pos2(hx, y);
        p.circle(c, HANDLE, s.card, Stroke::new(1.0, fade(s.rail)));
        let inner = if response.hovered() || response.dragged() {
            5.5
        } else {
            4.5
        };
        p.circle_filled(c, inner, fade(s.accent));
        if response.has_focus() {
            p.circle_stroke(c, HANDLE + 2.0, Stroke::new(1.5, s.accent));
        }
    }
    response
}

/// Wartość w „pigułce” (makieta: tempo „1,00×”): jasne tło akcentu, tekst akcentu.
pub fn value_pill(ui: &mut Ui, text: &str) -> Response {
    let s = surface(ui.ctx());
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        TextStyle::Body.resolve(ui.style()),
        s.accent_text,
    );
    let size = galley.size() + vec2(20.0, 10.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(BUTTON_RADIUS as u8), s.accent_soft);
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, s.accent_text);
    }
    response
}

/// Klikana wartość w pigułce (tempo „1,00×” otwiera listę kroków).
pub fn value_pill_button(ui: &mut Ui, text: &str) -> Response {
    let s = surface(ui.ctx());
    ui.add(
        Button::new(strong(text).color(s.accent_text))
            .fill(s.accent_soft)
            .stroke(Stroke::NONE),
    )
}

/// Pionowa kreska oddzielająca grupy przycisków (kolor obrysu karty).
pub fn vsep(ui: &mut Ui, height: f32) {
    let s = surface(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, height), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0, s.card_stroke),
    );
}

/// Kolor tekstu wiersza i tło: wiersz zaznaczony – jasne tło akcentu z paskiem akcentu
/// po lewej (makieta: lista plików i playlist).
pub fn paint_row(ui: &Ui, rect: egui::Rect, selected: bool, hovered: bool) {
    let s = surface(ui.ctx());
    let r = CornerRadius::same(BUTTON_RADIUS as u8);
    if selected {
        ui.painter().rect_filled(rect, r, s.accent_soft);
        let bar = egui::Rect::from_min_size(
            rect.left_top() + vec2(0.0, rect.height() * 0.25),
            vec2(3.0, rect.height() * 0.5),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), s.accent);
    } else if hovered {
        ui.painter().rect_filled(rect, r, s.button);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        clicked: &mut bool,
    ) -> egui::FullOutput {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(400.0, 300.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            if icon_button(ui, Icon::Save, "Zapisz", "Zapisz bieżącą linię", true).clicked() {
                *clicked = true;
            }
        });
        // Bez renderera: tekstury tylko liczone, nie wysyłane.
        out.textures_delta.clear();
        out
    }

    /// Przycisk graficzny: nazwa dla czytnika ekranu (AccessKit) i obsługa z klawiatury
    /// (Tab – fokus, Enter – klik).
    #[test]
    fn przycisk_graficzny_z_nazwa_i_z_klawiatury() {
        let ctx = egui::Context::default();
        crate::controls::icons::install(&ctx);
        ctx.enable_accesskit();
        let mut clicked = false;
        let out = frame(&ctx, Vec::new(), &mut clicked);
        let update = out
            .platform_output
            .accesskit_update
            .expect("drzewo AccessKit");
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, n)| n.role() == egui::accesskit::Role::Button
                    && n.label() == Some("Zapisz")),
            "brak przycisku „Zapisz” w drzewie dostępności"
        );
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            vec![key(egui::Key::Tab, true), key(egui::Key::Tab, false)],
            &mut clicked,
        );
        frame(&ctx, Vec::new(), &mut clicked);
        assert!(!clicked);
        frame(
            &ctx,
            vec![key(egui::Key::Enter, true), key(egui::Key::Enter, false)],
            &mut clicked,
        );
        assert!(clicked, "Enter na przycisku z fokusem nie zadziałał");
    }
}
