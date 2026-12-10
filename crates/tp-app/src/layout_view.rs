//! Rysowanie układów odporne na skalowanie (100–200%) i długie teksty (DE, FR):
//! panele dzielą wysokość okna tak, żeby środek (pliki, playlisty, widmo) nie znikał,
//! nagłówki skracają tytuł z „…” (pełny tekst w podpowiedzi), a przyciski, które się
//! nie mieszczą, trafiają do menu. Bez szerokości zależnych od języka – wszystko
//! mierzone na bieżącym tekście. Kolory wyłącznie z `Visuals` motywu.

use eframe::egui::{self, vec2, Align, Button, Id, Label, Layout, RichText, TextStyle, Ui};
use tp_i18n::I18n;

use crate::controls::icons::Icon;
use crate::layouts::{plan, LayoutKind, PlanInput, Region, SideTab, Slot, LESSON_MIN_BUTTON};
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

/// Ile wysokości zostawić środkowi układu (pliki i playlisty, widmo).
fn central_reserve(kind: LayoutKind) -> f32 {
    match kind {
        LayoutKind::Classic => 120.0,
        LayoutKind::Studio => 110.0,
        LayoutKind::Lesson => 120.0,
    }
}

/// Rozmiary paneli: (zmienny rozmiar, domyślny, minimalny).
pub fn panel_size(kind: LayoutKind, region: Region) -> (bool, Option<f32>, Option<f32>) {
    match (kind, region) {
        (LayoutKind::Classic, Region::Detail) => (true, Some(140.0), Some(110.0)),
        (LayoutKind::Classic, Region::Waveform) => (true, Some(200.0), Some(120.0)),
        (LayoutKind::Classic, Region::Playlists) => (false, None, Some(260.0)),
        (LayoutKind::Classic, Region::DetailLists) => (true, Some(230.0), Some(160.0)),
        (LayoutKind::Studio, Region::Detail) => (true, Some(150.0), Some(110.0)),
        (_, Region::SideTabs) => (true, Some(280.0), Some(220.0)),
        _ => (false, None, None),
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
    let caps = fit_heights(total.height(), fixed, central_reserve(kind), &defaults);
    // Panele boczne najwyżej do połowy szerokości, a razem tyle, żeby środkowi zostało
    // [`CENTRAL_MIN_WIDTH`] (dwa panele po prawej w „Klasycznym” przy małym oknie).
    let side_cap = (total.width() * 0.5).max(160.0);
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
                egui::CentralPanel::default().show(ui, |ui| body(ui, place.region));
                continue;
            }
        };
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
pub fn banner_bar(ui: &mut Ui, banners: &[Banner], i18n: &I18n) -> (bool, Vec<BannerEvent>) {
    let mut open = false;
    let mut events = Vec::new();
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            open = ui
                .button(i18n.tr("set-open"))
                .on_hover_text(i18n.tr("set-open-tip"))
                .clicked();
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                events = update_view::show_banners(ui, banners, i18n);
            });
        });
    });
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
#[derive(Clone)]
pub struct HeaderAction {
    pub label: String,
    pub tip: String,
    pub enabled: bool,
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
pub fn panel_header(ui: &mut Ui, title: &str, actions: &[HeaderAction]) -> Option<usize> {
    let mut clicked = None;
    let spacing = ui.spacing().item_spacing.x;
    let buttons: f32 = actions
        .iter()
        .map(|a| button_width(ui, &a.label) + spacing)
        .sum();
    // Tytuł może się skrócić, ale nie do kilku liter.
    let title_min = heading_width(ui, title).min(heading_width(ui, "MMMMMM"));
    let inline = ui.available_width() >= title_min + buttons;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if inline {
                for (i, a) in actions.iter().enumerate().rev() {
                    if ui
                        .add_enabled(a.enabled, Button::new(a.label.as_str()))
                        .on_hover_text(a.tip.as_str())
                        .clicked()
                    {
                        clicked = Some(i);
                    }
                }
            } else if !actions.is_empty() {
                ui.menu_image_button(Icon::Menu.image(16.0), |ui| {
                    for (i, a) in actions.iter().enumerate() {
                        if ui
                            .add_enabled(a.enabled, Button::new(a.label.as_str()))
                            .on_hover_text(a.tip.as_str())
                            .clicked()
                        {
                            clicked = Some(i);
                        }
                    }
                });
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(title).heading()).truncate());
            });
        });
    });
    clicked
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
                    .add(Button::new(settings_text.as_str()).min_size(vec2(0.0, row_h)))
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
                        Icon::Menu.image(20.0),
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
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                update_view::show_lesson_banner(ui, b, self.i18n)
            })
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
