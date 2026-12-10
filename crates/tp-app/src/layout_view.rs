//! Rysowanie układów odporne na skalowanie (100–200%) i długie teksty (DE, FR):
//! panele dzielą wysokość okna tak, żeby środek (pliki, playlisty, widmo) nie znikał,
//! nagłówki skracają tytuł z „…” (pełny tekst w podpowiedzi), a przyciski, które się
//! nie mieszczą, trafiają do menu. Bez szerokości zależnych od języka – wszystko
//! mierzone na bieżącym tekście. Kolory wyłącznie z `Visuals` motywu.

use eframe::egui::{self, vec2, Align, Button, Id, Label, Layout, RichText, TextStyle, Ui};
use tp_i18n::I18n;

use crate::controls::icons::Icon;
use crate::layouts::{plan, LayoutKind, PlanInput, Region, SideTab, Slot, LESSON_MIN_BUTTON};
use crate::style;
use crate::update::{banner::Banner, view as update_view, BannerEvent};

/// Najmniejszy rozmiar okna (punkty egui, czyli przed skalowaniem ekranu). Przy 200%
/// to 1200×800 pikseli – mniej niż okno 1300×850 z zgłoszenia.
pub const MIN_WINDOW: [f32; 2] = [600.0, 400.0];

/// Najmniejsza wysokość panelu o zmiennym rozmiarze (widmo, linia szczegółowa).
const MIN_FLEX: f32 = 48.0;

/// Szerokość zostawiana środkowi okna przez panele boczne.
const CENTRAL_MIN_WIDTH: f32 = 200.0;
/// Najwęższy panel boczny (gdy okno jest bardzo małe).
const MIN_SIDE_WIDTH: f32 = 120.0;

/// Rezerwa środka w bardzo małym oknie ([`style::is_compact`]): nagłówek listy plików;
/// sama lista przewija się w tym, co zostanie.
const COMPACT_CENTRAL_RESERVE: f32 = 40.0;

/// Ile wysokości zostawić środkowi układu (pliki i playlisty, widmo).
fn central_reserve(kind: LayoutKind) -> f32 {
    match kind {
        LayoutKind::Classic => 120.0,
        LayoutKind::Studio => 110.0,
        LayoutKind::Lesson => 120.0,
    }
}

/// Najwęższy panel „Playlisty” w „Klasycznym” (nagłówek z przyciskami i stopka).
const PLAYLISTS_MIN_WIDTH: f32 = 240.0;

/// Rozmiary paneli: (zmienny rozmiar, domyślny, minimalny).
/// Rozmiary obejmują kartę (margines zewnętrzny i wewnętrzny, [`style::card_frame`]).
pub fn panel_size(kind: LayoutKind, region: Region) -> (bool, Option<f32>, Option<f32>) {
    match (kind, region) {
        (LayoutKind::Classic, Region::Detail) => (true, Some(190.0), Some(140.0)),
        (LayoutKind::Classic, Region::Waveform) => (true, Some(280.0), Some(160.0)),
        // Granica z „Zapisanymi fragmentami” przeciągana jak granica z plikami (uwaga 14).
        (LayoutKind::Classic, Region::Playlists) => (true, Some(300.0), Some(PLAYLISTS_MIN_WIDTH)),
        (LayoutKind::Classic, Region::DetailLists) => (true, Some(270.0), Some(190.0)),
        (LayoutKind::Studio, Region::Detail) => (true, Some(200.0), Some(140.0)),
        (_, Region::SideTabs) => (true, Some(310.0), Some(250.0)),
        _ => (false, None, None),
    }
}

/// Obszary rysowane na tle okna (bez karty): pasek z logo i nagłówek „Lekcji”.
fn is_strip(region: Region) -> bool {
    matches!(region, Region::Banner | Region::LessonHeader)
}

/// Ramka obszaru: karta (makieta A) albo pasek na tle okna. `m` – połowa odstępu kart.
fn region_frame(region: Region, s: &crate::theme::Surface, m: f32) -> egui::Frame {
    if is_strip(region) {
        style::strip_frame(m)
    } else {
        let pad = if m < style::CARD_GAP / 2.0 {
            style::CARD_PAD - 8.0
        } else {
            style::CARD_PAD
        };
        style::card_frame(s, m, pad)
    }
}

/// Największe wysokości paneli o zmiennym rozmiarze. `fixed` – wysokość paneli o stałym
/// rozmiarze (z poprzedniej klatki), `reserve` – miejsce dla środka. Wolne miejsce dzielone
/// proporcjonalnie do rozmiarów domyślnych, nie mniej niż [`MIN_FLEX`].
pub fn fit_heights(total: f32, fixed: f32, reserve: f32, defaults: &[f32]) -> Vec<f32> {
    let budget = (total - fixed - reserve).max(0.0);
    let sum: f32 = defaults.iter().sum();
    defaults
        .iter()
        .map(|d| {
            if sum > 0.0 {
                (budget * d / sum).max(MIN_FLEX)
            } else {
                MIN_FLEX
            }
        })
        .collect()
}

fn height_id(kind: LayoutKind, region: Region) -> Id {
    Id::unique(("tp-layout-height", kind.id(), region))
}

/// Rysuje panele układu `kind` w kolejności [`plan`]; `body` rysuje zawartość obszaru.
pub fn show_plan(
    ui: &mut Ui,
    kind: LayoutKind,
    input: PlanInput,
    mut body: impl FnMut(&mut Ui, Region),
) {
    let ctx = ui.ctx().clone();
    let surface = style::surface(&ctx);
    // Tło okna („mica”) pod kartami; karty z połową odstępu dookoła, okno z drugą połową.
    let outer = ui.available_rect_before_wrap();
    ui.painter().rect_filled(outer, 0.0, surface.window);
    let m = style::card_gap(outer.size()) / 2.0;
    let mut root = ui.new_child(egui::UiBuilder::new().max_rect(outer.shrink(m)));
    if style::is_compact(outer.size()) {
        style::apply_compact(root.style_mut());
    }
    let ui = &mut root;
    let total = ui.available_rect_before_wrap();
    let places = plan(kind, input);
    let vertical = |s: Slot| matches!(s, Slot::Top | Slot::Bottom);
    // Stałe panele (baner, pasek, nagłówek „Lekcji”) – wysokość z poprzedniej klatki.
    let fixed: f32 = places
        .iter()
        .filter(|p| vertical(p.slot) && !panel_size(kind, p.region).0)
        .map(|p| {
            ctx.data(|d| d.get_temp::<f32>(height_id(kind, p.region)))
                .unwrap_or(0.0)
        })
        .sum();
    let flex: Vec<Region> = places
        .iter()
        .filter(|p| vertical(p.slot) && panel_size(kind, p.region).0)
        .map(|p| p.region)
        .collect();
    let defaults: Vec<f32> = flex
        .iter()
        .map(|&r| panel_size(kind, r).1.unwrap_or(MIN_FLEX))
        .collect();
    // Bardzo małe okno: środkowi mniej (nagłówek listy plików), żeby widmo i linia
    // szczegółowa zmieściły się w swoich kartach.
    let reserve = if style::is_compact(outer.size()) {
        central_reserve(kind).min(COMPACT_CENTRAL_RESERVE)
    } else {
        central_reserve(kind)
    };
    let caps = fit_heights(total.height(), fixed, reserve, &defaults);
    // Panele boczne najwyżej do połowy szerokości, a razem tyle, żeby środkowi zostało
    // [`CENTRAL_MIN_WIDTH`] (dwa panele po prawej w „Klasycznym” przy małym oknie).
    let side_share = if style::is_compact(outer.size()) {
        0.4
    } else {
        0.5
    };
    let side_cap = (total.width() * side_share).max(160.0);
    let mut side_used = 0.0f32;
    let mut changed = false;
    for place in places {
        // Osobne identyfikatory paneli w każdym układzie (rozmiary pamiętane osobno).
        let id = ("tp-layout", kind.id(), place.region);
        let (resizable, default_size, min_size) = panel_size(kind, place.region);
        let panel = match place.slot {
            Slot::Top => egui::Panel::top(id),
            Slot::Bottom => egui::Panel::bottom(id),
            Slot::Left => egui::Panel::left(id),
            Slot::Right => egui::Panel::right(id),
            Slot::Central => {
                egui::CentralPanel::default()
                    .frame(region_frame(place.region, &surface, m))
                    .show(ui, |ui| body(ui, place.region));
                continue;
            }
        };
        let panel = panel
            .frame(region_frame(place.region, &surface, m))
            .show_separator_line(false);
        let cap = if vertical(place.slot) {
            flex.iter()
                .position(|&r| r == place.region)
                .map(|i| caps[i])
        } else {
            let left = total.width() - side_used - CENTRAL_MIN_WIDTH;
            Some(side_cap.min(left).max(MIN_SIDE_WIDTH))
        };
        let mut panel = panel.resizable(resizable);
        if let Some(cap) = cap {
            panel = panel.max_size(cap);
        }
        if let Some(size) = default_size {
            panel = panel.default_size(cap.map_or(size, |c| size.min(c)));
        }
        if let Some(size) = min_size {
            panel = panel.min_size(cap.map_or(size, |c| size.min(c)));
        }
        let response = panel.show(ui, |ui| body(ui, place.region)).response;
        if !vertical(place.slot) {
            side_used += response.rect.width();
        }
        if vertical(place.slot) && !resizable {
            let h = response.rect.height();
            let key = height_id(kind, place.region);
            let old: Option<f32> = ctx.data(|d| d.get_temp(key));
            if old.is_none_or(|o| (o - h).abs() > 0.5) {
                ctx.data_mut(|d| d.insert_temp(key, h));
                changed = true;
            }
        }
    }
    // Wysokość stałego panelu się zmieniła (np. pasek zawinął się do 3 wierszy) –
    // jeszcze jedna klatka z nowym podziałem. W spoczynku nic się nie odświeża.
    if changed {
        ctx.request_repaint();
    }
}

/// Baner aktualizacji (układy Klasyczny i Studio): komunikaty zawijane po lewej,
/// „Ustawienia” po prawej. Zwraca (kliknięto „Ustawienia”, zdarzenia banera).
/// Pasek nad kartami (makieta A, zamiast własnego paska tytułu – ten zostaje systemowy):
/// logo z nazwą programu, kontekst („playlista · nagranie”, skracany) i „Ustawienia” po
/// prawej; komunikaty aktualizacji w wierszach pod spodem.
pub fn banner_bar(
    ui: &mut Ui,
    banners: &[Banner],
    context: Option<&str>,
    i18n: &I18n,
) -> (bool, Vec<BannerEvent>) {
    let mut open = false;
    let mut events = Vec::new();
    let weak = ui.visuals().weak_text_color();
    // „Ustawienia” jak inne przyciski: koło zębate i tekst (uwagi autora 1.1 pkt 6).
    let settings = |ui: &mut Ui| {
        ui.add(settings_button(ui, &i18n.tr("set-open"), 0.0))
            .on_hover_text(i18n.tr("set-open-tip"))
            .clicked()
    };
    // Bardzo małe okno z komunikatami: bez wiersza z logo (jak w 1.0), żeby karty
    // widma i linii szczegółowej zmieściły się w oknie.
    if !banners.is_empty() && style::is_dense(ui) {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                // Tu sama ikona koła zębatego (nazwa w podpowiedzi), żeby komunikaty
                // zmieściły się obok.
                let text = i18n.tr("set-open");
                open =
                    style::icon_button(ui, Icon::Settings, &text, &i18n.tr("set-open-tip"), true)
                        .clicked();
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    events = update_view::show_banners(ui, banners, i18n);
                });
            });
        });
        return (open, events);
    }
    ui.horizontal(|ui| {
        ui.set_min_height(ui.spacing().interact_size.y);
        let logo_h = 22.0;
        ui.add(
            egui::Image::new(crate::about::logo(ui.visuals().dark_mode))
                .fit_to_exact_size(vec2(logo_h * crate::about::LOGO_ASPECT, logo_h)),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            open = settings(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some(c) = context {
                    ui.add_space(16.0);
                    ui.add(Label::new(RichText::new(c).color(weak)).truncate());
                }
            });
        });
    });
    if !banners.is_empty() {
        events = update_view::show_banners(ui, banners, i18n);
    }
    (open, events)
}

/// Zakładki „Pliki | Playlisty” panelu bocznego (zawijane przy wąskim panelu).
pub fn side_tabs(ui: &mut Ui, tab: &mut SideTab, i18n: &I18n) {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(tab, SideTab::Files, i18n.tr("pnl-files-title"));
        ui.selectable_value(tab, SideTab::DetailLists, i18n.tr("dl-title"));
        ui.selectable_value(tab, SideTab::Playlists, i18n.tr("pnl-playlists-title"));
    });
    ui.separator();
}

/// Przycisk nagłówka panelu.
#[derive(Clone, Default)]
pub struct HeaderAction {
    pub label: String,
    pub tip: String,
    pub enabled: bool,
    /// Przycisk główny (tło akcentu, makieta: „+ Dodaj”).
    pub primary: bool,
    /// Ikona przed tekstem (SVG w rozdzielczości ekranu).
    pub icon: Option<Icon>,
    /// Przycisk graficzny: sama ikona, `label` dla czytników ekranu i w menu ☰, `tip` po
    /// najechaniu (uwagi autora 1.1 pkt 2).
    pub icon_only: bool,
}

impl HeaderAction {
    fn button(&self, ui: &Ui) -> Button<'static> {
        if self.primary {
            style::primary_button(ui, &self.label, self.icon)
        } else {
            match self.icon {
                Some(icon) => Button::image_and_text(icon.image(16.0), self.label.clone())
                    .image_tint_follows_text_color(true),
                None => Button::new(self.label.clone()),
            }
        }
    }

    fn is_icon_button(&self) -> bool {
        self.icon_only && self.icon.is_some() && !self.primary
    }

    /// Przycisk w nagłówku (graficzny albo z tekstem).
    fn show(&self, ui: &mut Ui) -> egui::Response {
        match self.icon.filter(|_| self.is_icon_button()) {
            Some(icon) => style::icon_button(ui, icon, &self.label, &self.tip, self.enabled),
            None => ui
                .add_enabled(self.enabled, self.button(ui))
                .on_hover_text(self.tip.as_str())
                .on_disabled_hover_text(self.tip.as_str()),
        }
    }

    /// Pozycja menu ☰ (z ikoną, gdy jest).
    fn menu_item(&self) -> Button<'static> {
        match self.icon {
            Some(icon) => Button::image_and_text(icon.image(16.0), self.label.clone())
                .image_tint_follows_text_color(true),
            None => Button::new(self.label.clone()),
        }
    }

    fn width(&self, ui: &Ui) -> f32 {
        if self.is_icon_button() {
            return ui.spacing().interact_size.y;
        }
        let icon = if self.icon.is_some() {
            16.0 + ui.spacing().icon_spacing
        } else {
            0.0
        };
        button_width(ui, &self.label) + icon
    }
}

/// Przycisk „Ustawienia”: ikona koła zębatego i tekst, `min_h` – najmniejsza wysokość.
fn settings_button(ui: &Ui, text: &str, min_h: f32) -> Button<'static> {
    Button::image_and_text(
        Icon::Settings.image(style::icon_side(ui).min(16.0)),
        text.to_owned(),
    )
    .image_tint_follows_text_color(true)
    .min_size(vec2(0.0, min_h))
}

/// Szerokość przycisku z tekstem (bieżąca czcionka i odstępy).
fn button_width(ui: &Ui, text: &str) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER);
    (galley.size().x + 2.0 * ui.spacing().button_padding.x).max(ui.spacing().interact_size.x)
}

fn heading_width(ui: &Ui, text: &str) -> f32 {
    let font = TextStyle::Heading.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER)
        .size()
        .x
}

/// Nagłówek panelu: tytuł (skracany z „…”, pełny w podpowiedzi) i przyciski po prawej.
/// Gdy przyciski nie mieszczą się obok tytułu, trafiają do menu ☰. Zwraca indeks
/// klikniętego przycisku.
pub fn panel_header(
    ui: &mut Ui,
    title: &str,
    actions: &[HeaderAction],
    i18n: &I18n,
) -> Option<usize> {
    let menu_label = i18n.tr("pnl-more");
    let menu_label = menu_label.as_str();
    let mut clicked = None;
    let spacing = ui.spacing().item_spacing.x;
    let buttons: f32 = actions.iter().map(|a| a.width(ui) + spacing).sum();
    // Tytuł może się skrócić, ale nie do kilku liter.
    let title_min = heading_width(ui, title).min(heading_width(ui, "MMMMMM"));
    let inline = ui.available_width() >= title_min + buttons;
    ui.horizontal(|ui| {
        ui.set_min_height(ui.spacing().interact_size.y);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if inline {
                for (i, a) in actions.iter().enumerate().rev() {
                    if a.show(ui).clicked() {
                        clicked = Some(i);
                    }
                }
            } else if !actions.is_empty() {
                style::menu_button(ui, menu_label, |ui| {
                    for (i, a) in actions.iter().enumerate() {
                        if ui
                            .add_enabled(a.enabled, a.menu_item())
                            .on_hover_text(a.tip.as_str())
                            .clicked()
                        {
                            clicked = Some(i);
                        }
                    }
                });
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(style::heading(title)).truncate());
            });
        });
    });
    ui.add_space(2.0);
    let bottom = ui.cursor().top();
    ui.ctx()
        .data_mut(|d| d.insert_temp(header_bottom_id(), bottom));
    clicked
}

fn header_bottom_id() -> Id {
    Id::unique("tp-panel-header-bottom")
}

/// Dół nagłówka ostatnio narysowanego panelu ([`panel_header`]) w tej klatce – czytany
/// zaraz po narysowaniu panelu (położenie dymków pod nagłówkiem, uwaga 17).
pub fn last_header_bottom(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp(header_bottom_id()))
}

/// Nagłówek układu „Lekcja”: [☰ playlista ▼] · nazwa pliku · czas · komunikat · Ustawienia.
pub struct LessonHeader<'a> {
    /// Nazwa otwartej playlisty (albo „Wczytane pliki”).
    pub list: &'a str,
    pub file: Option<&'a str>,
    /// „1:12 / 4:05”, gdy plik jest wczytany.
    pub time: Option<String>,
    pub drawer_open: bool,
    /// Jeden komunikat aktualizacji (małym tekstem).
    pub banner: Option<&'a Banner>,
    pub i18n: &'a I18n,
}

/// Co kliknięto w nagłówku „Lekcji”.
#[derive(Debug, Default)]
pub struct LessonHeaderOut {
    pub toggle_drawer: bool,
    pub open_settings: bool,
    pub banner: Option<BannerEvent>,
}

impl LessonHeader<'_> {
    pub fn show(&self, ui: &mut Ui) -> LessonHeaderOut {
        let i18n = self.i18n;
        let mut out = LessonHeaderOut::default();
        let row_h = LESSON_MIN_BUTTON;
        ui.add_space(4.0);
        // Komunikat dostaje własny wiersz, gdy nie mieści się obok (szerokość z poprzedniej
        // klatki, bez skoków przy zwykłej szerokości okna).
        let banner_id = ui.scope_id().with("tp-lesson-banner-w");
        let banner_w: f32 = ui.ctx().data(|d| d.get_temp(banner_id)).unwrap_or(0.0);
        let settings_text = i18n.tr("set-open");
        // Nazwy listy i pliku w pełnej długości, ale najwyżej 60% szerokości – dłuższe
        // i tak są skracane; komunikat nie może ich ścisnąć bardziej.
        let names_w = (heading_width(ui, &format!("{}  ▼", self.list))
            + 20.0
            + 4.0 * ui.spacing().button_padding.x
            + self.file.map_or(0.0, |f| heading_width(ui, f) + 12.0))
        .min(ui.available_width() * 0.6);
        let fixed_w = button_width(ui, &settings_text)
            + style::ICON_BUTTON_ICON
            + ui.spacing().icon_spacing
            + self
                .time
                .as_deref()
                .map_or(0.0, |t| heading_width(ui, t) + 16.0)
            + names_w;
        let banner_inline =
            self.banner.is_some() && banner_w > 0.0 && ui.available_width() >= fixed_w + banner_w;
        ui.horizontal(|ui| {
            ui.set_min_height(row_h);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(settings_button(ui, &settings_text, row_h))
                    .on_hover_text(i18n.tr("set-open-tip"))
                    .clicked()
                {
                    out.open_settings = true;
                }
                if let (true, Some(b)) = (banner_inline, self.banner) {
                    ui.add_space(8.0);
                    let r = ui.allocate_ui_with_layout(
                        vec2(banner_w, row_h),
                        Layout::left_to_right(Align::Center),
                        |ui| update_view::show_lesson_banner(ui, b, i18n),
                    );
                    out.banner = r.inner;
                }
                if let Some(time) = &self.time {
                    ui.add_space(8.0);
                    ui.add(Label::new(RichText::new(time).heading().monospace()).extend());
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    // Przycisk listy najwyżej do połowy miejsca – nazwa pliku też ma być widoczna.
                    let max_w = if self.file.is_some() {
                        ui.available_width() * 0.5
                    } else {
                        ui.available_width()
                    };
                    let menu = Button::image_and_text(
                        Icon::Menu.image(20.0).tint(style::surface(ui.ctx()).accent),
                        RichText::new(format!("{}  ▼", self.list)).heading(),
                    )
                    .truncate()
                    .selected(self.drawer_open)
                    .min_size(vec2(0.0, row_h));
                    let r = ui
                        .scope(|ui| {
                            ui.set_max_width(max_w.max(row_h));
                            ui.add(menu)
                        })
                        .inner;
                    if r.on_hover_text(format!("{}\n{}", self.list, i18n.tr("lesson-menu-tip")))
                        .clicked()
                    {
                        out.toggle_drawer = true;
                    }
                    if let Some(name) = self.file {
                        ui.add_space(12.0);
                        ui.add(Label::new(RichText::new(name).heading().strong()).truncate());
                    }
                });
            });
        });
        if let (false, Some(b)) = (banner_inline, self.banner) {
            ui.horizontal_wrapped(|ui| self.banner_row(ui, b, banner_id, &mut out));
        }
        ui.add_space(4.0);
        out
    }

    /// Komunikat we własnym wierszu; zapamiętuje jego szerokość (czy zmieści się obok).
    fn banner_row(&self, ui: &mut Ui, b: &Banner, width_id: Id, out: &mut LessonHeaderOut) {
        let r = ui.scope(|ui| {
            ui.with_layout(
                Layout::left_to_right(Align::Center).with_main_wrap(true),
                |ui| update_view::show_lesson_banner(ui, b, self.i18n),
            )
            .inner
        });
        if let Some(e) = r.inner {
            out.banner = Some(e);
        }
        let w = r.response.rect.width();
        let old: f32 = ui.ctx().data(|d| d.get_temp(width_id)).unwrap_or(0.0);
        if (old - w).abs() > 0.5 && w > old {
            // Zapamiętujemy największą szerokość – bez przełączania tam i z powrotem.
            ui.ctx().data_mut(|d| d.insert_temp(width_id, w));
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn podzial_wysokosci() {
        // Duże okno: panele mogą rosnąć ponad rozmiar domyślny.
        let caps = fit_heights(900.0, 100.0, 120.0, &[140.0, 200.0]);
        assert!(caps[0] >= 140.0 && caps[1] >= 200.0, "{caps:?}");
        // Małe okno (200%): środek zachowuje rezerwę.
        let caps = fit_heights(410.0, 120.0, 120.0, &[140.0, 200.0]);
        assert!(
            caps.iter().sum::<f32>() <= 410.0 - 120.0 - 120.0 + 0.1,
            "{caps:?}"
        );
        // Brak miejsca: minimum, nie zero.
        let caps = fit_heights(100.0, 200.0, 120.0, &[140.0, 200.0]);
        assert_eq!(caps, vec![MIN_FLEX, MIN_FLEX]);
    }
}
