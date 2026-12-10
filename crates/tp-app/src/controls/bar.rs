//! Pasek sterowania układu klasycznego (PLAN.md §5). Widget niczego nie wykonuje –
//! zwraca [`BarEvent`], a wywołujący (okno główne) stosuje je do odtwarzacza i bazy.
//! Układ „Studio” używa tego samego paska, „Lekcja” – [`Bar::show_lesson`] (duże przyciski,
//! te same akcje, tooltipy i tabela skrótów).

use eframe::egui::{self, Button, RichText, Ui};
use tp_i18n::I18n;

use super::actions::{Action, Keymap};
use super::state::{format_tempo, history_key, ControlInput, TEMPO_STEPS};
use crate::layouts::{LESSON_BUTTON, LESSON_ICON, LESSON_PLAY_BUTTON};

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
}

enum Face {
    Icon,
    Text(String),
    IconText,
}

impl Bar<'_> {
    pub fn show(&self, ui: &mut Ui) -> Vec<BarEvent> {
        let mut events = Vec::new();
        ui.horizontal_wrapped(|ui| {
            self.action(ui, Action::PrevFile, Face::Icon, &mut events);
            self.action(ui, Action::ToStart, Face::Icon, &mut events);
            self.action(ui, Action::PlayPause, Face::Icon, &mut events);
            self.action(ui, Action::NextFile, Face::Icon, &mut events);
            ui.separator();
            for a in [Action::SeekBack30, Action::SeekBack10, Action::SeekBack5] {
                self.seek(ui, a, &mut events);
            }
            ui.separator();
            for a in [Action::SeekFwd5, Action::SeekFwd10, Action::SeekFwd30] {
                self.seek(ui, a, &mut events);
            }
            ui.separator();
            self.action(ui, Action::SkipPause, Face::IconText, &mut events);
            self.action(ui, Action::SkipTrack, Face::IconText, &mut events);
            self.action(ui, Action::PrevPart, Face::IconText, &mut events);
        });
        ui.horizontal_wrapped(|ui| {
            self.tempo(ui, &mut events);
            ui.separator();
            self.undo_redo(ui, &mut events);
            ui.separator();
            self.action(ui, Action::DetectParts, Face::IconText, &mut events);
            ui.separator();
            self.silence_controls(ui, &mut events);
            if let Some(msg) = self.message {
                ui.separator();
                ui.colored_label(ui.visuals().error_fg_color, msg);
            } else if let Some(note) = self.notice {
                ui.separator();
                ui.label(note);
            }
        });
        events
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
                ui.horizontal(|ui| {
                    ui.add_space(pad(ui, transport_w + 2.0 * GAP + skip_w));
                    self.lesson_transport(ui, &actions, play, &mut events);
                    ui.add_space(GAP);
                    self.skip_button(ui, &name, skip_size, &mut events);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.add_space(pad(ui, transport_w));
                    self.lesson_transport(ui, &actions, play, &mut events);
                });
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
            let icon = if size == play {
                LESSON_ICON * 1.4
            } else {
                LESSON_ICON
            };
            self.button(ui, action, Face::Icon, icon, size, events);
        }
    }

    /// „POMIŃ PAUZĘ” w „Lekcji”: tekst zawijany, gdy węższy ekran niż napis.
    fn skip_button(&self, ui: &mut Ui, name: &str, size: egui::Vec2, events: &mut Vec<BarEvent>) {
        let action = Action::SkipPause;
        let button = Button::new(RichText::new(name)).wrap().min_size(size);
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
        self.button(ui, action, face, ICON_SIZE, BUTTON_SIZE, events);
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
        let button = match (face, image) {
            (Face::Icon, Some(img)) => Button::image(img),
            (Face::IconText, Some(img)) => Button::image_and_text(img, name),
            (Face::Text(t), _) => Button::new(t),
            (_, None) => Button::new(name),
        }
        .image_tint_follows_text_color(true)
        .min_size(min_size);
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
        let label = format!("{sign}{}", secs.abs() as u32);
        self.action(ui, action, Face::Text(label), events);
    }

    fn tempo(&self, ui: &mut Ui, events: &mut Vec<BarEvent>) {
        let sep = self.i18n.language().decimal_separator();
        let label = self.i18n.tr("ctl-tempo");
        keep_together(ui, &label, 2.0 * BUTTON_SIZE.x + 80.0);
        ui.add(egui::Label::new(label).extend());
        self.action(ui, Action::TempoDown, Face::Icon, events);
        let current = self.input.tempo;
        egui::ComboBox::from_id_salt("tempo_combo")
            .selected_text(RichText::new(format_tempo(current, sep)).monospace())
            .width(80.0)
            .show_ui(ui, |ui| {
                for step in TEMPO_STEPS {
                    let selected = (step - current).abs() < 1e-9;
                    if ui
                        .selectable_label(selected, format_tempo(step, sep))
                        .clicked()
                    {
                        events.push(BarEvent::SetTempo(step));
                    }
                }
            })
            .response
            .on_hover_text(self.i18n.tr("ctl-tempo-tip"));
        self.action(ui, Action::TempoUp, Face::Icon, events);
    }

    fn undo_redo(&self, ui: &mut Ui, events: &mut Vec<BarEvent>) {
        self.action(ui, Action::Undo, Face::Icon, events);
        self.action(ui, Action::Redo, Face::Icon, events);
    }

    fn silence_controls(&self, ui: &mut Ui, events: &mut Vec<BarEvent>) {
        let sep = self.i18n.language().decimal_separator();
        let mut s = self.silence;
        let label = self.i18n.tr("ctl-silence-threshold");
        let slider_w = ui.spacing().slider_width + ui.spacing().interact_size.x * 1.5;
        keep_together(ui, &label, slider_w);
        ui.add(egui::Label::new(label).extend());
        let slider = egui::Slider::new(&mut s.offset_db, THRESHOLD_RANGE_DB)
            .suffix(" dB")
            .fixed_decimals(0)
            .show_value(true);
        let changed = ui
            .add_enabled(self.input.has_file, slider)
            .on_hover_text(self.i18n.tr("ctl-silence-threshold-tip"))
            .changed();
        let label = self.i18n.tr("ctl-silence-min");
        keep_together(ui, &label, ui.spacing().interact_size.x * 1.5);
        ui.add(egui::Label::new(label).extend());
        let mut secs = f64::from(s.min_silence_ms) / 1000.0;
        let drag = egui::DragValue::new(&mut secs)
            .range(MIN_SILENCE_RANGE_SECS)
            .speed(0.05)
            .custom_formatter(move |v, _| format!("{v:.1}").replace('.', &sep.to_string()))
            .custom_parser(|text| text.trim().replace(',', ".").parse::<f64>().ok())
            .suffix(" s");
        let changed_min = ui
            .add_enabled(self.input.has_file, drag)
            .on_hover_text(self.i18n.tr("ctl-silence-min-tip"))
            .changed();
        if changed || changed_min {
            s.min_silence_ms = (secs * 1000.0).round() as u32;
            events.push(BarEvent::SetSilence(s));
        }
    }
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
