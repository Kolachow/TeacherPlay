//! Motyw: wygląd egui i kolory własnych widgetów (PLAN.md §7 „Motywy”).
//!
//! Widgety nie mają własnych kolorów – wszystkie biorą je z [`Theme`]. Motyw to tryb
//! ([`Mode`]: jasny/ciemny) × akcent ([`Accent`]: 6 kamieni); [`Theme::new`] buduje
//! komplet kolorów, [`Theme::apply`] ustawia wygląd egui. Test kontrastu (WCAG 2.x)
//! sprawdza wszystkie 12 kombinacji: tekst ≥ 4,5:1, ważne elementy graficzne ≥ 3:1.
use eframe::egui::{self, Color32};

/// Kolory widgetu widma (i etykiet długości pod nim).
#[derive(Clone, Debug, PartialEq)]
pub struct WaveformColors {
    /// Tło obszaru widma.
    pub background: Color32,
    /// Linia zera (środek).
    pub axis: Color32,
    /// Przebieg fragmentu z dźwiękiem (kolor A z §5).
    pub sound: Color32,
    /// Wewnętrzna część przebiegu (RMS) fragmentu z dźwiękiem.
    pub sound_rms: Color32,
    /// Przebieg w pauzie (kolor B z §5).
    pub pause: Color32,
    /// Tło pauzy bez zmian.
    pub pause_band: Color32,
    /// Tło pauzy o zmienionej długości.
    pub pause_modified_band: Color32,
    /// Kreskowanie pauzy pominiętej.
    pub pause_skipped_hatch: Color32,
    /// Tło pauzy pominiętej (pod kreskowaniem).
    pub pause_skipped_band: Color32,
    /// Domyślny kolor znacznika (gdy znacznik nie ma własnego).
    pub marker: Color32,
    /// Kursor odtwarzania.
    pub cursor: Color32,
    /// Tło elementu etykiety pod wskaźnikiem myszy.
    pub hover: Color32,
    /// Tekst długości fragmentu/pauzy.
    pub label: Color32,
    /// Tekst długości pauzy pominiętej (przygaszony).
    pub label_weak: Color32,
    /// Tekst długości pauzy zmienionej.
    pub label_modified: Color32,
    /// Przycisk „×” (pauza odtwarzana).
    pub skip_button: Color32,
    /// Tło przycisku „×”, gdy pauza jest pominięta.
    pub skip_button_active: Color32,
    /// Krzyżyk na aktywnym przycisku „×”.
    pub skip_button_active_fg: Color32,
    /// Ramka pola edycji przy błędnej wartości.
    pub edit_error: Color32,
    /// Obramowanie na widmie fragmentu pokazanego w linii szczegółowej.
    pub detail_highlight: Color32,
    /// Tło etykiety znacznika w linii szczegółowej.
    pub marker_label_bg: Color32,
    /// Tekst etykiety znacznika.
    pub marker_label_fg: Color32,
    /// Znacznik przeciągany albo pod wskaźnikiem myszy.
    pub marker_active: Color32,
    /// Kreski podglądu auto-podziału (proponowane znaczniki „Część N”).
    pub part_preview: Color32,
    /// Kolory do wyboru dla znacznika (menu PPM); zapisywane jako 0xRRGGBB.
    pub marker_palette: Vec<Color32>,
    /// Tło zaznaczonej części albo pauzy na widmie (i zaznaczonej części linii szczegółowej).
    pub selection_band: Color32,
    /// Obramowanie zaznaczonego elementu.
    pub selection_stroke: Color32,
    /// Etykieta długości zaznaczonego elementu: tło i tekst.
    pub selection_label_bg: Color32,
    pub selection_label_fg: Color32,
    /// Linijka czasu nad widmem: tło, kreski, opisy.
    pub ruler_bg: Color32,
    pub ruler_tick: Color32,
    pub ruler_text: Color32,
    /// Znacznik „Start” na linii szczegółowej i tekst na nim.
    pub start_marker: Color32,
    pub start_marker_fg: Color32,
    /// Miejsce upuszczenia (wstawienia) części na linii szczegółowej.
    pub drop_indicator: Color32,
    /// Kolory nagrań na linii szczegółowej (części z różnych nagrań); pierwszy = dźwięk.
    pub recording_palette: Vec<Color32>,
}

/// Wymiary rysowania własnych widgetów (promienie, odstępy) – razem z kolorami należą do
/// motywu, żeby nowy wygląd (makieta A) zmieniał je w jednym miejscu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// Promień małych elementów (tła wierszy, etykiety, pola).
    pub corner: f32,
    /// Promień kart i obszarów (części na linii szczegółowej).
    pub card_corner: f32,
    /// Promień „pigułek” (etykieta długości zaznaczonego elementu, znacznik Start).
    pub pill_corner: f32,
    /// Odstęp między elementami.
    pub gap: f32,
    /// Wewnętrzny margines etykiet.
    pub pad: f32,
    /// Wysokość linijki czasu.
    pub ruler_height: f32,
    /// Wysokość wiersza opisów (znaczniki, podpisy części).
    pub caption_height: f32,
    /// Grubość obramowania zaznaczenia.
    pub selection_stroke: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            corner: 3.0,
            card_corner: 4.0,
            pill_corner: 8.0,
            gap: 4.0,
            pad: 4.0,
            ruler_height: 18.0,
            caption_height: 18.0,
            selection_stroke: 2.0,
        }
    }
}

/// Tryb jasny / ciemny / systemowy (za motywem Windows).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Light,
    Dark,
    System,
}

impl Mode {
    /// Wszystkie tryby do wyboru w Ustawieniach.
    pub const ALL: [Mode; 3] = [Mode::Light, Mode::Dark, Mode::System];
    /// Tryby z własną paletą (Systemowy korzysta z jednego z nich).
    pub const RESOLVED: [Mode; 2] = [Mode::Light, Mode::Dark];

    /// Tryb faktycznie użyty: Systemowy → jasny/ciemny według systemu (nieznany → jasny).
    pub fn resolve(self, system: Option<egui::Theme>) -> Mode {
        match self {
            Mode::System => match system {
                Some(egui::Theme::Dark) => Mode::Dark,
                _ => Mode::Light,
            },
            m => m,
        }
    }

    /// Identyfikator w `session_state.ui.mode` (nie zmieniać – zgodność zapisu).
    pub fn id(self) -> &'static str {
        match self {
            Mode::Light => "light",
            Mode::Dark => "dark",
            Mode::System => "system",
        }
    }

    /// Tryb z zapisu sesji; brak lub nieznany → jasny.
    pub fn from_session(id: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|m| Some(m.id()) == id)
            .unwrap_or_default()
    }

    /// Klucz Fluent nazwy trybu.
    pub fn name_key(self) -> &'static str {
        match self {
            Mode::Light => "mode-light",
            Mode::Dark => "mode-dark",
            Mode::System => "mode-system",
        }
    }
}

/// Akcent motywu (PLAN.md §7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Accent {
    Ruby,
    #[default]
    Sapphire,
    Emerald,
    Amethyst,
    Citrine,
    Onyx,
}

impl Accent {
    pub const ALL: [Accent; 6] = [
        Accent::Ruby,
        Accent::Sapphire,
        Accent::Emerald,
        Accent::Amethyst,
        Accent::Citrine,
        Accent::Onyx,
    ];

    /// Identyfikator w `session_state.ui.theme` (nie zmieniać – zgodność zapisu).
    pub fn id(self) -> &'static str {
        match self {
            Accent::Ruby => "ruby",
            Accent::Sapphire => "sapphire",
            Accent::Emerald => "emerald",
            Accent::Amethyst => "amethyst",
            Accent::Citrine => "citrine",
            Accent::Onyx => "onyx",
        }
    }

    /// Akcent z zapisu sesji; brak lub nieznany → szafirowy.
    pub fn from_session(id: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|a| Some(a.id()) == id)
            .unwrap_or_default()
    }

    /// Klucz Fluent nazwy motywu.
    pub fn name_key(self) -> &'static str {
        match self {
            Accent::Ruby => "theme-ruby",
            Accent::Sapphire => "theme-sapphire",
            Accent::Emerald => "theme-emerald",
            Accent::Amethyst => "theme-amethyst",
            Accent::Citrine => "theme-citrine",
            Accent::Onyx => "theme-onyx",
        }
    }

    /// Kolor akcentu w danym trybie. W ciemnym – jaśniejsze warianty. Cytryn w jasnym
    /// jest przyciemniony (#D9A400 ma za mały kontrast z jasnym tłem).
    pub fn color(self, mode: Mode) -> Color32 {
        let rgb = match (self, mode) {
            (a, Mode::System) => return a.color(Mode::Light),
            (Accent::Ruby, Mode::Light) => 0xB0103A,
            (Accent::Sapphire, Mode::Light) => 0x1F4FB0,
            (Accent::Emerald, Mode::Light) => 0x0F7A54,
            (Accent::Amethyst, Mode::Light) => 0x7B3FB5,
            (Accent::Citrine, Mode::Light) => 0x8A6800,
            (Accent::Onyx, Mode::Light) => 0x2B2B2E,
            (Accent::Ruby, Mode::Dark) => 0xF0577A,
            (Accent::Sapphire, Mode::Dark) => 0x6E9BF0,
            (Accent::Emerald, Mode::Dark) => 0x3FCB93,
            (Accent::Amethyst, Mode::Dark) => 0xB98AE8,
            (Accent::Citrine, Mode::Dark) => 0xF2C94C,
            (Accent::Onyx, Mode::Dark) => 0xC8C8D0,
        };
        rgb_color(rgb)
    }

    /// Kursor i znacznik – akcenty odróżniające się od koloru dźwięku.
    fn companions(self) -> (Accent, Accent, Accent) {
        // (kursor, znacznik, podgląd części)
        match self {
            Accent::Ruby => (Accent::Sapphire, Accent::Amethyst, Accent::Emerald),
            Accent::Sapphire => (Accent::Ruby, Accent::Amethyst, Accent::Emerald),
            Accent::Emerald => (Accent::Ruby, Accent::Sapphire, Accent::Amethyst),
            Accent::Amethyst => (Accent::Ruby, Accent::Emerald, Accent::Sapphire),
            Accent::Citrine => (Accent::Ruby, Accent::Sapphire, Accent::Emerald),
            Accent::Onyx => (Accent::Ruby, Accent::Sapphire, Accent::Emerald),
        }
    }
}

fn rgb_color(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Mieszanie liniowe w sRGB: `t = 0` → `a`, `t = 1` → `b`.
pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Względna luminancja WCAG 2.x.
pub fn luminance(c: Color32) -> f64 {
    let ch = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

/// Współczynnik kontrastu WCAG (1–21).
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Biały albo prawie czarny – co lepiej widać na `bg`.
fn on_color(bg: Color32) -> Color32 {
    let dark = rgb_color(0x1B1D22);
    if contrast(Color32::WHITE, bg) >= contrast(dark, bg) {
        Color32::WHITE
    } else {
        dark
    }
}

/// Komplet kolorów programu.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Tryb wybrany przez użytkownika (może być `System`).
    pub preference: Mode,
    /// Tryb faktycznie użyty (zawsze jasny albo ciemny).
    pub mode: Mode,
    pub accent: Accent,
    pub dark: bool,
    /// Tło paneli i okien egui.
    pub panel: Color32,
    /// Tekst zwykły i przygaszony (egui).
    pub text: Color32,
    pub text_weak: Color32,
    /// Tło zaznaczenia i tekst na nim.
    pub selection_bg: Color32,
    pub selection_fg: Color32,
    pub waveform: WaveformColors,
    /// Promienie i odstępy własnych widgetów.
    pub metrics: Metrics,
}

impl Theme {
    /// Motyw domyślny: jasny, szafirowy.
    pub fn base() -> Self {
        Self::new(Mode::default(), Accent::default())
    }

    /// Motyw dla wybranego trybu (`System` rozstrzygany przez `system`) i akcentu.
    pub fn resolve(preference: Mode, accent: Accent, system: Option<egui::Theme>) -> Self {
        Self {
            preference,
            ..Self::new(preference.resolve(system), accent)
        }
    }

    /// Motyw dla trybu i akcentu (`System` bez informacji o systemie → jasny).
    pub fn new(mode: Mode, accent: Accent) -> Self {
        let mode = mode.resolve(None);
        let c = |rgb: u32| rgb_color(rgb);
        let light = mode == Mode::Light;
        let sound = accent.color(mode);
        let (cursor_a, marker_a, part_a) = accent.companions();
        let cursor = cursor_a.color(mode);
        let marker = marker_a.color(mode);
        // Znacznik „Start” – ciepły akcent, inny niż dźwięk.
        let start = if accent == Accent::Citrine {
            Accent::Ruby
        } else {
            Accent::Citrine
        };
        let n = |l: u32, d: u32| if light { c(l) } else { c(d) };
        let background = n(0xFAFBFD, 0x1B1D22);
        let label = n(0x2B2B2E, 0xE6E8EC);
        let waveform = WaveformColors {
            background,
            axis: n(0xD5DAE3, 0x3A3F4A),
            sound,
            sound_rms: mix(
                sound,
                if light {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                },
                0.35,
            ),
            pause: n(0x6B7384, 0x9AA3B5),
            pause_band: n(0xE9ECF2, 0x262A31),
            pause_modified_band: n(0xFBEBC8, 0x3D3420),
            pause_skipped_hatch: n(0x7E8594, 0x6B7384),
            pause_skipped_band: n(0xF2F3F6, 0x202328),
            marker,
            cursor,
            hover: mix(background, sound, 0.15),
            label,
            label_weak: n(0x5F6571, 0xA3A9B4),
            label_modified: n(0x8A5200, 0xF2B84B),
            skip_button: n(0x6B707A, 0xA3A9B4),
            skip_button_active: cursor,
            skip_button_active_fg: on_color(cursor),
            edit_error: n(0xC41E1E, 0xFF6B6B),
            detail_highlight: marker,
            marker_label_bg: n(0xFFFFFF, 0x2A2E36),
            marker_label_fg: label,
            marker_active: cursor,
            part_preview: part_a.color(mode),
            marker_palette: Accent::ALL.iter().map(|a| a.color(mode)).collect(),
            selection_band: mix(background, sound, if light { 0.16 } else { 0.22 }),
            selection_stroke: sound,
            selection_label_bg: sound,
            selection_label_fg: on_color(sound),
            ruler_bg: n(0xF1F3F7, 0x22252B),
            ruler_tick: n(0x737985, 0x7A8190),
            ruler_text: n(0x5F6571, 0xA3A9B4),
            start_marker: start.color(mode),
            start_marker_fg: on_color(start.color(mode)),
            drop_indicator: cursor,
            recording_palette: std::iter::once(sound)
                .chain(
                    Accent::ALL
                        .iter()
                        .filter(|a| **a != accent && **a != Accent::Onyx)
                        .map(|a| a.color(mode)),
                )
                .collect(),
        };
        let panel = n(0xF8F8F8, 0x1B1B1B);
        Self {
            preference: mode,
            mode,
            accent,
            dark: !light,
            panel,
            text: n(0x2B2B2E, 0xE6E8EC),
            text_weak: n(0x5F6571, 0xA3A9B4),
            selection_bg: sound,
            selection_fg: on_color(sound),
            waveform,
            metrics: Metrics::default(),
        }
    }

    /// Ustawia wygląd egui zgodny z motywem.
    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_visuals(self.visuals());
    }

    /// Wygląd egui dla motywu (bez kontekstu – do testów).
    pub fn visuals(&self) -> egui::Visuals {
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.override_text_color = Some(self.text);
        v.weak_text_color = Some(self.text_weak);
        v.hyperlink_color = self.selection_bg;
        v.selection.bg_fill = self.selection_bg;
        v.selection.stroke = egui::Stroke::new(1.0, self.selection_fg);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: f64 = 4.5;
    const GRAPHIC: f64 = 3.0;

    fn all() -> Vec<Theme> {
        Mode::RESOLVED
            .into_iter()
            .flat_map(|m| Accent::ALL.into_iter().map(move |a| Theme::new(m, a)))
            .collect()
    }

    fn check(errors: &mut Vec<String>, t: &Theme, what: &str, fg: Color32, bg: Color32, min: f64) {
        let r = contrast(fg, bg);
        if r < min {
            errors.push(format!(
                "{}/{}: {what} {r:.2} < {min}",
                t.mode.id(),
                t.accent.id()
            ));
        }
    }

    #[test]
    fn kontrast_wszystkich_12_motywow() {
        let mut e = Vec::new();
        for t in all() {
            let w = &t.waveform;
            let v = t.visuals();
            // Tekst ≥ 4,5:1.
            check(
                &mut e,
                &t,
                "tekst/panel",
                v.text_color(),
                v.panel_fill,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "tekst przygaszony/panel",
                v.weak_text_color(),
                v.panel_fill,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "tekst/okno",
                v.text_color(),
                v.window_fill,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "tekst/pole",
                v.text_color(),
                v.extreme_bg_color,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "zaznaczenie",
                t.selection_fg,
                t.selection_bg,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "link/panel",
                v.hyperlink_color,
                v.panel_fill,
                TEXT,
            );
            for (name, ws) in [
                ("przycisk", &v.widgets.inactive),
                ("przycisk hover", &v.widgets.hovered),
                ("przycisk aktywny", &v.widgets.active),
            ] {
                check(&mut e, &t, name, v.text_color(), ws.weak_bg_fill, TEXT);
            }
            for (name, bg) in [
                ("tło", w.background),
                ("pauza", w.pause_band),
                ("pauza zmieniona", w.pause_modified_band),
                ("pauza pominięta", w.pause_skipped_band),
                ("hover", w.hover),
            ] {
                check(&mut e, &t, &format!("etykieta/{name}"), w.label, bg, TEXT);
            }
            check(
                &mut e,
                &t,
                "etykieta przygaszona",
                w.label_weak,
                w.background,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "etykieta przygaszona/pominięta",
                w.label_weak,
                w.pause_skipped_band,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "etykieta zmieniona",
                w.label_modified,
                w.pause_modified_band,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "etykieta zmieniona/tło",
                w.label_modified,
                w.background,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "etykieta znacznika",
                w.marker_label_fg,
                w.marker_label_bg,
                TEXT,
            );
            check(
                &mut e,
                &t,
                "× aktywny",
                w.skip_button_active_fg,
                w.skip_button_active,
                TEXT,
            );
            // Ważne elementy graficzne ≥ 3:1 (WCAG 1.4.11).
            for (name, fg) in [
                ("dźwięk", w.sound),
                ("kursor", w.cursor),
                ("znacznik", w.marker),
                ("znacznik aktywny", w.marker_active),
                ("podgląd części", w.part_preview),
                ("obramowanie szczegółu", w.detail_highlight),
                ("błąd edycji", w.edit_error),
                ("przycisk ×", w.skip_button),
                ("× aktywny", w.skip_button_active),
            ] {
                check(&mut e, &t, name, fg, w.background, GRAPHIC);
            }
            check(
                &mut e,
                &t,
                "pauza/tło pauzy",
                w.pause,
                w.pause_band,
                GRAPHIC,
            );
            check(
                &mut e,
                &t,
                "kreskowanie",
                w.pause_skipped_hatch,
                w.pause_skipped_band,
                GRAPHIC,
            );
            check(&mut e, &t, "kursor/pauza", w.cursor, w.pause_band, GRAPHIC);
            check(
                &mut e,
                &t,
                "znacznik/pauza",
                w.marker,
                w.pause_band,
                GRAPHIC,
            );
            check(
                &mut e,
                &t,
                "etykieta zaznaczenia",
                w.selection_label_fg,
                w.selection_label_bg,
                TEXT,
            );
            check(&mut e, &t, "Start", w.start_marker_fg, w.start_marker, TEXT);
            check(&mut e, &t, "linijka", w.ruler_text, w.ruler_bg, TEXT);
            check(
                &mut e,
                &t,
                "etykieta/zaznaczenie",
                w.label,
                w.selection_band,
                TEXT,
            );
            for (name, fg, bg) in [
                (
                    "obramowanie zaznaczenia",
                    w.selection_stroke,
                    w.selection_band,
                ),
                ("dźwięk/zaznaczenie", w.sound, w.selection_band),
                ("kreski linijki", w.ruler_tick, w.ruler_bg),
                ("Start/tło", w.start_marker, w.background),
                ("miejsce upuszczenia", w.drop_indicator, w.background),
            ] {
                check(&mut e, &t, name, fg, bg, GRAPHIC);
            }
            for (i, &p) in w.recording_palette.iter().enumerate() {
                check(
                    &mut e,
                    &t,
                    &format!("nagranie[{i}]"),
                    p,
                    w.background,
                    GRAPHIC,
                );
            }
            for (i, &p) in w.marker_palette.iter().enumerate() {
                check(
                    &mut e,
                    &t,
                    &format!("paleta[{i}]"),
                    p,
                    w.background,
                    GRAPHIC,
                );
            }
        }
        assert!(e.is_empty(), "za mały kontrast:\n{}", e.join("\n"));
    }

    #[test]
    fn motywy_sa_rozne_i_kursor_odroznia_sie_od_dzwieku() {
        let themes = all();
        assert_eq!(themes.len(), 12);
        for (i, a) in themes.iter().enumerate() {
            assert_ne!(a.waveform.cursor, a.waveform.sound);
            assert_ne!(a.waveform.marker, a.waveform.sound);
            for b in &themes[i + 1..] {
                assert_ne!(a.waveform, b.waveform);
            }
        }
    }

    #[test]
    fn identyfikatory_sesji() {
        for a in Accent::ALL {
            assert_eq!(Accent::from_session(Some(a.id())), a);
        }
        for m in Mode::ALL {
            assert_eq!(Mode::from_session(Some(m.id())), m);
        }
        assert_eq!(Accent::from_session(Some("x")), Accent::Sapphire);
        assert_eq!(Mode::from_session(None), Mode::Light);
        assert_eq!(Mode::System.resolve(Some(egui::Theme::Dark)), Mode::Dark);
        assert_eq!(Mode::System.resolve(None), Mode::Light);
        let t = Theme::resolve(Mode::System, Accent::Ruby, Some(egui::Theme::Dark));
        assert_eq!(t.preference, Mode::System);
        assert_eq!(t.waveform, Theme::new(Mode::Dark, Accent::Ruby).waveform);
    }
}
