//! Pasek sterowania układu klasycznego (PLAN.md §5). Widget niczego nie wykonuje –
//! zwraca [`BarEvent`], a wywołujący (okno główne) stosuje je do odtwarzacza i bazy.
//! Układ „Studio” używa tego samego paska, „Lekcja” – [`Bar::show_lesson`] (duże przyciski,
//! te same akcje, tooltipy i tabela skrótów).

use std::sync::Arc;

use eframe::egui::{self, Button, RichText, Ui};
use tp_i18n::I18n;

use super::actions::{Action, Keymap};
use super::icons::Icon;
use super::state::{format_tempo, history_key, ControlInput, TEMPO_STEPS};
use crate::layouts::{LESSON_BUTTON, LESSON_ICON, LESSON_PLAY_BUTTON};
use crate::style;

/// Zakres suwaka progu ciszy: przesunięcie poziomu względem głośnych fragmentów (dB).
pub const THRESHOLD_RANGE_DB: std::ops::RangeInclusive<f32> = -50.0..=-10.0;
/// Zakres minimalnej długości ciszy (s).
pub const MIN_SILENCE_RANGE_SECS: std::ops::RangeInclusive<f64> = 0.1..=5.0;

const ICON_SIZE: f32 = 18.0;
const BUTTON_SIZE: egui::Vec2 = egui::vec2(32.0, 28.0);

/// Bieżące wartości suwaków detekcji ciszy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SilenceControls {
    pub offset_db: f32,
    pub min_silence_ms: u32,
}

/// Wynik interakcji z paskiem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarEvent {
    Action(Action),
    SetTempo(f64),
    SetSilence(SilenceControls),
}

/// Dane potrzebne do narysowania paska.
pub struct Bar<'a> {
    pub input: &'a ControlInput,
    pub keymap: &'a Keymap,
    pub i18n: &'a I18n,
    pub silence: SilenceControls,
    pub message: Option<&'a str>,
    /// Informacja (nie błąd), np. wynik eksportu playlisty.
    pub notice: Option<&'a str>,
    /// Licznik czasu (pozycja, długość) – [`crate::layouts::bar_time`]; `None` bez nagrania.
    pub time: Option<(String, String)>,
}

enum Face {
    Icon,
    Text(String),
    IconText,
}

impl Bar<'_> {
    /// Pasek makiety A: wiersz 1 – przejścia, okrągły PLAY, ±30/10/5 s, „Pomiń pauzę”,
    /// „Pomiń ścieżkę”, „Cofnij fragment”; wiersz 2 – tempo (suwak i wartość), cofnij/ponów,
    /// „Wykryj części”, próg ciszy, min. cisza i duży licznik czasu przy prawej krawędzie.
    /// Przy wąskim oknie wiersze się zawijają.
    pub fn show(&self, ui: &mut Ui) -> Vec<BarEvent> {
        let mut events = Vec::new();
        let compact = style::is_dense(ui);
        let row_h = ui.spacing().interact_size.y;
        // Bardzo małe okno: bez licznika (pozycję pokazuje kursor na linijce widma), żeby
        // pasek nie zajął miejsca kartom.
        let clock = (!compact)
            .then_some(self.time.as_ref())
            .flatten()
            .map(|t| self.clock_galleys(ui, t));
        let clock_w = clock
            .as_ref()
            .map_or(0.0, |(a, b)| a.size().x + b.size().x + 6.0);
        let play = if compact { 28.0 } else { style::PLAY_SIZE };
        ui.horizontal_wrapped(|ui| {
            // Wysokość wiersza = PLAY, żeby pozostałe przyciski były wyśrodkowane obok
            // okrągłego przycisku (wiersze zawijane wyrównują do `interact_size.y`).
            ui.spacing_mut().interact_size.y = play;
            self.transport_row(ui, compact, play, &mut events);
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            self.tempo(ui, &mut events);
            style::vsep(ui, row_h * 0.7);
            self.undo_redo(ui, &mut events);
            style::vsep(ui, row_h * 0.7);
            let face = if compact { Face::Icon } else { Face::IconText };
            self.action(ui, Action::DetectParts, face, &mut events);
            style::vsep(ui, row_h * 0.7);
            self.silence_controls(ui, &mut events);
            if let Some(msg) = self.message {
                style::vsep(ui, row_h * 0.7);
                ui.colored_label(ui.visuals().error_fg_color, msg);
            } else if let Some(note) = self.notice {
                style::vsep(ui, row_h * 0.7);
                ui.label(note);
            }
            // Licznik czasu przy prawej krawędzi (w ostatnim wierszu, gdy się mieści).
            if let Some(c) = &clock {
                let room = ui.max_rect().right() - ui.cursor().min.x;
                if room < clock_w + 3.0 * ui.spacing().item_spacing.x {
                    ui.end_row();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    paint_clock(ui, c)
                });
            }
        });
        events
    }

    fn transport_row(&self, ui: &mut Ui, compact: bool, play: f32, events: &mut Vec<BarEvent>) {
        let sep_h = BUTTON_SIZE.y * 0.7;
        self.action(ui, Action::PrevFile, Face::Icon, events);
        self.action(ui, Action::ToStart, Face::Icon, events);
        self.play_button(ui, play, events);
        self.action(ui, Action::NextFile, Face::Icon, events);
        style::vsep(ui, sep_h);
        for a in [Action::SeekBack30, Action::SeekBack10, Action::SeekBack5] {
            self.seek(ui, a, events);
        }
        ui.add_space(6.0);
        for a in [Action::SeekFwd5, Action::SeekFwd10, Action::SeekFwd30] {
            self.seek(ui, a, events);
        }
        style::vsep(ui, sep_h);
        self.action(ui, Action::SkipPause, Face::IconText, events);
        // Przy bardzo małym oknie same ikony (nazwy w podpowiedziach), żeby pasek nie
        // zawijał się na kilka wierszy.
        let face = || if compact { Face::Icon } else { Face::IconText };
        self.action(ui, Action::SkipTrack, face(), events);
        self.action(ui, Action::PrevPart, face(), events);
    }

    /// Okrągły PLAY w kolorze akcentu (biała ikona z SVG w rozdzielczości ekranu).
    fn play_button(&self, ui: &mut Ui, size: f32, events: &mut Vec<BarEvent>) {
        let action = Action::PlayPause;
        let icon = action.icon(self.input.playing).unwrap_or(Icon::Play);
        let tip = self.tooltip(action);
        let response = ui
            .add_enabled(
                self.input.enabled(action),
                style::round_button(ui, icon, size),
            )
            .on_hover_text(&tip)
            .on_disabled_hover_text(&tip);
        if response.clicked() {
            events.push(BarEvent::Action(action));
        }
    }

    /// Pozycja (duża, półgruba) i „/ długość” (przygaszona).
    fn clock_galleys(
        &self,
        ui: &Ui,
        (pos, total): &(String, String),
    ) -> (Arc<egui::Galley>, Arc<egui::Galley>) {
        let size = style::CLOCK_SIZE;
        let text = ui.visuals().text_color();
        let big = style::strong_galley(ui, pos.clone(), egui::FontId::proportional(size), text);
        let small = ui.painter().layout_no_wrap(
            format!("/ {total}"),
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        (big, small)
    }

    /// Duże przyciski układu „Lekcja” (PLAN.md §6 C): ⏮ −5 ⏯ +5 ⏭ i „Pomiń pauzę”,
    /// wyśrodkowane; pod nimi komunikat (błąd albo informacja).
    pub fn show_lesson(&self, ui: &mut Ui) -> Vec<BarEvent> {
        let mut events = Vec::new();
        let big = egui::vec2(LESSON_BUTTON, LESSON_BUTTON);
        let play = egui::vec2(LESSON_PLAY_BUTTON, LESSON_PLAY_BUTTON);
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            const GAP: f32 = 14.0;
            ui.style_mut().spacing.item_spacing = egui::vec2(GAP, GAP / 2.0);
            ui.style_mut().text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::proportional(LESSON_ICON * 0.7),
            );
            let actions = [
                (Action::PrevFile, big),
                (Action::SeekBack5, big),
                (Action::PlayPause, play),
                (Action::SeekFwd5, big),
                (Action::NextFile, big),
            ];
            let transport_w: f32 =
                actions.iter().map(|(_, s)| s.x).sum::<f32>() + GAP * (actions.len() - 1) as f32;
            // „POMIŃ PAUZĘ” mierzone na bieżącym tekście; gdy nie mieści się obok
            // przycisków, idzie do drugiego wiersza (bez nakładania przy DE/FR i 200%).
            let name = self.name(Action::SkipPause).to_uppercase();
            let skip_text_w = ui
                .painter()
                .layout_no_wrap(
                    name.clone(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    egui::Color32::PLACEHOLDER,
                )
                .size()
                .x;
            let avail = ui.available_width();
            let skip_w = (skip_text_w + 2.0 * ui.spacing().button_padding.x)
                .max(LESSON_BUTTON * 3.0)
                .min(avail);
            let one_row = transport_w + 2.0 * GAP + skip_w <= avail;
            let skip_size = egui::vec2(skip_w, LESSON_BUTTON);
            let pad = |ui: &Ui, width: f32| ((ui.available_width() - width) / 2.0).max(0.0);
            if one_row {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), play.y),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add_space(pad(ui, transport_w + 2.0 * GAP + skip_w));
                        self.lesson_transport(ui, &actions, play, &mut events);
                        ui.add_space(GAP);
                        self.skip_button(ui, &name, skip_size, &mut events);
                    },
                );
            } else {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), play.y),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add_space(pad(ui, transport_w));
                        self.lesson_transport(ui, &actions, play, &mut events);
                    },
                );
                ui.horizontal(|ui| {
                    ui.add_space(pad(ui, skip_w));
                    self.skip_button(ui, &name, skip_size, &mut events);
                });
            }
            if let Some(msg) = self.message {
                ui.colored_label(ui.visuals().error_fg_color, msg);
            } else if let Some(note) = self.notice {
                ui.label(note);
            }
        });
        ui.add_space(6.0);
        events
    }

    fn lesson_transport(
        &self,
        ui: &mut Ui,
        actions: &[(Action, egui::Vec2)],
        play: egui::Vec2,
        events: &mut Vec<BarEvent>,
    ) {
        for &(action, size) in actions {
            if size == play {
                // Duży okrągły PLAY w kolorze akcentu (jak na pasku Klasycznego).
                self.play_button(ui, size.x, events);
            } else {
                self.button(ui, action, Face::Icon, LESSON_ICON, size, events);
            }
        }
    }

    /// „POMIŃ PAUZĘ” w „Lekcji”: tekst zawijany, gdy węższy ekran niż napis.
    fn skip_button(&self, ui: &mut Ui, name: &str, size: egui::Vec2, events: &mut Vec<BarEvent>) {
        let action = Action::SkipPause;
        let mut button = Button::new(RichText::new(name)).wrap().min_size(size);
        if self.input.enabled(action) {
            let s = style::surface(ui.ctx());
            button = style::accent_soft_button(
                ui,
                Button::new(style::strong(name).color(s.accent_text))
                    .wrap()
                    .min_size(size),
            );
        }
        let response = ui
            .scope(|ui| {
                ui.set_max_width(size.x);
                ui.add_enabled(self.input.enabled(action), button)
            })
            .inner;
        let tip = self.tooltip(action);
        if response
            .on_hover_text(&tip)
            .on_disabled_hover_text(&tip)
            .clicked()
        {
            events.push(BarEvent::Action(action));
        }
    }

    fn name(&self, action: Action) -> String {
        self.i18n.tr(action.label_key(self.input.playing))
    }

    fn tooltip(&self, action: Action) -> String {
        let name = match action {
            Action::Undo => self.history_name(action, self.input.history.undo),
            Action::Redo => self.history_name(action, self.input.history.redo),
            _ => self.name(action),
        };
        self.keymap.tooltip(action, &name, self.i18n)
    }

    /// „Cofnij: Zmiana długości pauzy” – co dokładnie cofnie przycisk.
    fn history_name(&self, action: Action, kind: Option<tp_store::CommandKind>) -> String {
        let name = self.name(action);
        match kind {
            Some(kind) => self.i18n.tr_args(
                "tip-history",
                &[
                    ("action", name.into()),
                    ("what", self.i18n.tr(&history_key(kind)).into()),
                ],
            ),
            None => name,
        }
    }

    fn action(&self, ui: &mut Ui, action: Action, face: Face, events: &mut Vec<BarEvent>) {
        // Bardzo małe okno: niższe przyciski (wysokość z gęstszego stylu).
        let (icon, size) = if style::is_dense(ui) {
            (16.0, egui::vec2(28.0, 24.0))
        } else {
            (ICON_SIZE, BUTTON_SIZE)
        };
        self.button(ui, action, face, icon, size, events);
    }

    fn button(
        &self,
        ui: &mut Ui,
        action: Action,
        face: Face,
        icon_size: f32,
        min_size: egui::Vec2,
        events: &mut Vec<BarEvent>,
    ) {
        let enabled = self.input.enabled(action);
        let name = self.name(action);
        let icon = action.icon(self.input.playing);
        let image = icon.map(|i| i.image(icon_size));
        // „Pomiń pauzę” w pauzie (jedyny moment, gdy działa) – wyróżniony akcentem jak
        // na makiecie.
        let highlight = action == Action::SkipPause && enabled;
        let soft = style::surface(ui.ctx());
        let (name, image) = if highlight {
            (
                RichText::new(name).color(soft.accent_text),
                image.map(|i| i.tint(soft.accent_text)),
            )
        } else {
            (RichText::new(name), image)
        };
        let mut button = match (face, image) {
            (Face::Icon, Some(img)) => Button::image(img),
            (Face::IconText, Some(img)) => Button::image_and_text(img, name),
            (Face::Text(t), _) => Button::new(t),
            (_, None) => Button::new(name),
        }
        .image_tint_follows_text_color(!highlight)
        .min_size(min_size);
        if highlight {
            button = style::accent_soft_button(ui, button);
        }
        let tip = self.tooltip(action);
        let response = ui
            .add_enabled(enabled, button)
            .on_hover_text(&tip)
            .on_disabled_hover_text(&tip);
        if response.clicked() {
            events.push(BarEvent::Action(action));
        }
    }

    fn seek(&self, ui: &mut Ui, action: Action, events: &mut Vec<BarEvent>) {
        let secs = action.seek_secs().unwrap_or(0.0);
        let sign = if secs < 0.0 { '−' } else { '+' };
        let value = format!("{sign}{}", secs.abs() as u32);
        // „−30 s” – jednostka z klucza długości (`wf-seconds`), bez nowych tekstów; przy
        // bardzo małym oknie sama liczba (jak w 1.0), żeby pasek nie zajął pół okna.
        let label = if style::is_dense(ui) {
            value
        } else {
            self.i18n.tr_args("wf-seconds", &[("value", value.into())])
        };
        self.action(ui, action, Face::Text(label), events);
    }

    /// Tempo (makieta A): suwak po krokach 0,25–2,0× i wartość w pigułce; klik na
    /// wartości otwiera listę kroków. −/+ zostają pod skrótami `[` `]`.
    fn tempo(&self, ui: &mut Ui, events: &mut Vec<BarEvent>) {
        let sep = self.i18n.language().decimal_separator();
        let label = self.i18n.tr("ctl-tempo");
        let slider_w = ui.spacing().slider_width + 80.0;
        keep_together(ui, &label, slider_w);
        ui.add(egui::Label::new(style::strong(label)).extend());
        let current = self.input.tempo;
        let tip = self.i18n.tr("ctl-tempo-tip");
        let index = TEMPO_STEPS
            .iter()
            .position(|&s| (s - current).abs() < 1e-9)
            .unwrap_or(3);
        let mut value = index as f64;
        let max = (TEMPO_STEPS.len() - 1) as f64;
        let r = style::slider(
            ui,
            &mut value,
            0.0..=max,
            style::Scale::Linear { step: 1.0 },
            true,
        )
        .on_hover_text(self.tooltip_with(&tip, &[Action::TempoDown, Action::TempoUp]));
        if r.changed() {
            let step = TEMPO_STEPS[(value.round() as usize).min(TEMPO_STEPS.len() - 1)];
            events.push(BarEvent::SetTempo(step));
        }
        let pill = style::value_pill_button(ui, &format_tempo(current, sep));
        egui::Popup::menu(&pill)
            .id(ui.scope_id().with("tempo_steps"))
            .show(|ui| {
                for step in TEMPO_STEPS {
                    let selected = (step - current).abs() < 1e-9;
                    if ui
                        .selectable_label(selected, format_tempo(step, sep))
                        .clicked()
                    {
                        events.push(BarEvent::SetTempo(step));
                    }
                }
            });
        pill.on_hover_text(tip);
    }

    /// Podpowiedź z kluczami innych akcji (tempo −/+ na suwaku).
    fn tooltip_with(&self, base: &str, actions: &[Action]) -> String {
        let mut out = base.to_owned();
        for &a in actions {
            out.push('\n');
            out.push_str(&self.tooltip(a));
        }
        out
    }

    fn undo_redo(&self, ui: &mut Ui, events: &mut Vec<BarEvent>) {
        self.action(ui, Action::Undo, Face::Icon, events);
        self.action(ui, Action::Redo, Face::Icon, events);
    }

    fn silence_controls(&self, ui: &mut Ui, events: &mut Vec<BarEvent>) {
        let sep = self.i18n.language().decimal_separator();
        let mut s = self.silence;
        let enabled = self.input.has_file;
        let value_w = ui
            .painter()
            .layout_no_wrap(
                "−50 dB".into(),
                egui::TextStyle::Body.resolve(ui.style()),
                egui::Color32::PLACEHOLDER,
            )
            .size()
            .x;
        let slider_w = ui.spacing().slider_width + value_w + ui.spacing().item_spacing.x;
        // Próg ciszy: suwak (−50…−10 dB, krok 1 dB) i wartość obok (makieta A).
        let label = self.i18n.tr("ctl-silence-threshold");
        keep_together(ui, &label, slider_w);
        ui.add(egui::Label::new(style::strong(label)).extend());
        let mut db = f64::from(s.offset_db);
        let range = f64::from(*THRESHOLD_RANGE_DB.start())..=f64::from(*THRESHOLD_RANGE_DB.end());
        let changed = style::slider(
            ui,
            &mut db,
            range,
            style::Scale::Linear { step: 1.0 },
            enabled,
        )
        .on_hover_text(self.i18n.tr("ctl-silence-threshold-tip"))
        .changed();
        s.offset_db = db as f32;
        value_label(ui, &format!("{}{:.0} dB", minus(db), db.abs()), value_w);
        // Minimalna długość ciszy: suwak logarytmiczny 0,1–5 s.
        let label = self.i18n.tr("ctl-silence-min");
        keep_together(ui, &label, slider_w);
        ui.add(egui::Label::new(style::strong(label)).extend());
        let mut secs = f64::from(s.min_silence_ms) / 1000.0;
        let changed_min = style::slider(
            ui,
            &mut secs,
            MIN_SILENCE_RANGE_SECS,
            style::Scale::Log,
            enabled,
        )
        .on_hover_text(self.i18n.tr("ctl-silence-min-tip"))
        .changed();
        let text = format!("{secs:.1}").replace('.', &sep.to_string());
        value_label(ui, &format!("{text} s"), value_w);
        if changed || changed_min {
            s.min_silence_ms = ((secs * 10.0).round() * 100.0) as u32;
            events.push(BarEvent::SetSilence(s));
        }
    }
}

/// Znak minus typograficzny dla wartości ujemnych.
fn minus(v: f64) -> &'static str {
    if v < -0.5 {
        "−"
    } else {
        ""
    }
}

/// Wartość suwaka obok niego (półgruba, stała szerokość – bez skakania wiersza).
fn value_label(ui: &mut Ui, text: &str, width: f32) {
    let galley = style::strong_galley(
        ui,
        text.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width.max(galley.size().x), ui.spacing().interact_size.y),
        egui::Sense::hover(),
    );
    let pos = egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, ui.visuals().text_color());
}

/// Licznik czasu: pozycja (duża) i „/ długość” wyrównane do linii bazowej.
fn paint_clock(ui: &mut Ui, (big, small): &(Arc<egui::Galley>, Arc<egui::Galley>)) {
    let size = egui::vec2(
        big.size().x + 6.0 + small.size().x,
        big.size().y.max(ui.spacing().interact_size.y),
    );
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let text = ui.visuals().text_color();
    let top = rect.center().y - big.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(rect.left(), top), big.clone(), text);
    // Dolna krawędź małego tekstu przy dolnej krawędzi dużego (wizualnie ta sama linia).
    let small_top = top + big.size().y - small.size().y - big.size().y * 0.08;
    ui.painter().galley(
        egui::pos2(rect.left() + big.size().x + 6.0, small_top),
        small.clone(),
        ui.visuals().weak_text_color(),
    );
}

/// W wierszu zawijanym: etykieta i jej kontrolka razem – gdy obie nie mieszczą się
/// w bieżącym wierszu, przejście do następnego (zamiast rozdzielenia albo nakładania).
fn keep_together(ui: &mut Ui, label: &str, control_w: f32) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, egui::Color32::PLACEHOLDER)
        .size()
        .x;
    let needed = text_w + control_w + 2.0 * ui.spacing().item_spacing.x;
    let row_start = ui.max_rect().left();
    if ui.available_size_before_wrap().x < needed && ui.cursor().left() > row_start + 1.0 {
        ui.end_row();
    }
}
