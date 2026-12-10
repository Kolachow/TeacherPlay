//! Okno „Ustawienia” (PLAN.md §6–7, §4.2–4.3): sekcja „Wygląd” (układ, tryb, motyw),
//! język, „Sterowanie” (czas przewijania ±N s, klawisze pilota – PLAN.md §2, §3.3)
//! „Aktualizacje” (wersja, „Sprawdź aktualizacje teraz”, aktualizacje automatyczne = tryb
//! „pinned”, powrót do poprzedniej wersji, ponowne uruchomienie) i „O programie” (logo,
//! wersja, autor, licencja, odnośniki – [`crate::about`]).
//! Widget niczego nie zapisuje –
//! zwraca [`SettingsEvent`], a okno główne stosuje je w locie.

use eframe::egui::{self, Key, RichText};
use tp_core::TimeBase;
use tp_i18n::{I18n, Language};

use crate::about::{self, AboutLink};
use crate::controls::actions::{binding_label, Binding, Mods, Source};
use crate::controls::{Action, Keymap, ACTIONS};
use crate::layouts::LayoutKind;
use crate::theme::{Accent, Mode, Theme};
use crate::update::UpdateSettings;

/// Zmiana wybrana w oknie ustawień.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsEvent {
    SetLayout(LayoutKind),
    SetMode(Mode),
    SetAccent(Accent),
    SetLanguage(Language),
    /// Aktualizacje automatyczne włączone (`pinned = false`) albo wyłączone.
    SetAutoUpdate(bool),
    /// „Wróć do poprzedniej wersji…” (z potwierdzeniem).
    RollBack,
    /// „Uruchom ponownie teraz” po zainstalowaniu nowej wersji.
    RestartNow,
    /// „Sprawdź aktualizacje teraz”.
    CheckUpdates,
    /// Odnośnik w „O programie” (otwierany w domyślnym programie).
    OpenLink(AboutLink),
    /// Czas przewijania ±N s.
    SetJumpBase(JumpBase),
    /// Dodanie klawisza pilota do akcji (konflikt już potwierdzony – klawisz zostanie
    /// odebrany innej akcji).
    AddRemoteKey {
        action: Action,
        key: Key,
        mods: Mods,
    },
    /// Usunięcie klawiszy pilota akcji.
    ClearRemoteKeys(Action),
    /// „Przywróć domyślne” klawisze pilota.
    ResetRemoteKeys,
}

/// W jakim czasie liczyć przewijanie ±5/10/30 s (PLAN.md §3.3). Zapis w sesji:
/// [`JumpBase::id`] w `ui.jump_base`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JumpBase {
    /// Czas po modyfikacjach pauz (domyślnie).
    #[default]
    Schedule,
    /// Czas oryginalnego nagrania.
    Original,
}

impl JumpBase {
    pub const ALL: [JumpBase; 2] = [JumpBase::Schedule, JumpBase::Original];

    pub fn id(self) -> &'static str {
        match self {
            JumpBase::Schedule => "schedule",
            JumpBase::Original => "original",
        }
    }

    /// Wartość z sesji; brak albo nieznana = domyślna.
    pub fn from_session(id: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|b| Some(b.id()) == id)
            .unwrap_or_default()
    }

    pub fn time_base(self) -> TimeBase {
        match self {
            JumpBase::Schedule => TimeBase::Schedule,
            JumpBase::Original => TimeBase::Original,
        }
    }

    fn name_key(self) -> &'static str {
        match self {
            JumpBase::Schedule => "set-jump-schedule",
            JumpBase::Original => "set-jump-original",
        }
    }
}

/// Sterowanie pokazywane w ustawieniach.
pub struct ControlSettings<'a> {
    pub keymap: &'a Keymap,
    pub jump_base: JumpBase,
}

/// Klawisz naciśnięty przy przypisywaniu, który ma już inna akcja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Conflict {
    action: Action,
    key: Key,
    mods: Mods,
    other: Action,
}

/// Okno ustawień (stan: otwarte/zamknięte).
#[derive(Debug, Default)]
pub struct SettingsWindow {
    pub open: bool,
    /// Akcja, dla której czekamy na klawisz pilota.
    capturing: Option<Action>,
    conflict: Option<Conflict>,
    /// Jednorazowo otwórz okno „Klawisze pilota” (np. test układu).
    expand_remote: Option<bool>,
    /// Okno „Klawisze pilota” otwarte.
    remote_open: bool,
}

impl SettingsWindow {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.remote_open = false;
        self.capturing = None;
        self.conflict = None;
    }

    /// Otwiera okno „Klawisze pilota” przy następnym rysowaniu.
    pub fn expand_remote_keys(&mut self) {
        self.expand_remote = Some(true);
    }

    /// Okno czeka na klawisz pilota – skróty programu są wtedy wyłączone.
    pub fn is_capturing(&self) -> bool {
        self.open && self.remote_open && (self.capturing.is_some() || self.conflict.is_some())
    }

    /// Klawisz naciśnięty przy przypisywaniu (zdarzenie usuwane z wejścia). Konflikt
    /// z inną akcją czeka na potwierdzenie.
    fn capture(&mut self, ctx: &egui::Context, keymap: &Keymap, events: &mut Vec<SettingsEvent>) {
        let Some(action) = self.capturing else {
            return;
        };
        let pressed = ctx.input_mut(|i| {
            let found = i.events.iter().position(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            })?;
            match i.events.remove(found) {
                egui::Event::Key { key, modifiers, .. } => Some((key, Mods::from_egui(&modifiers))),
                _ => None,
            }
        });
        let Some((key, mods)) = pressed else {
            return;
        };
        self.capturing = None;
        match capture_result(keymap, action, key, mods) {
            Ok(Some(ev)) => events.push(ev),
            Ok(None) => {}
            Err(conflict) => self.conflict = Some(conflict),
        }
    }

    /// Rysuje okno (gdy otwarte). `layout`, `theme` = bieżące ustawienia.
    ///
    /// Układ makiety A (uwagi autora 1.1 pkt 6): karty w siatce 3 kolumn (2 i 1 przy
    /// wąskim oknie), wszystkie ustawienia widoczne naraz – bez zwijanych sekcji i, od okna
    /// 1280×720 px przy 100–200%, bez przewijania. Tabela klawiszy pilota (25 akcji) ma
    /// własne okno otwierane przyciskiem „Klawisze pilota…”.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        layout: LayoutKind,
        theme: &Theme,
        i18n: &I18n,
        updates: &UpdateSettings,
        controls: &ControlSettings<'_>,
    ) -> Vec<SettingsEvent> {
        let mut events = Vec::new();
        if !self.open {
            self.remote_open = false;
            return events;
        }
        self.capture(ctx, controls.keymap, &mut events);
        let screen = ctx.content_rect();
        let s = &theme.surface;
        let margin = if screen.height() < 560.0 { 4.0 } else { 16.0 };
        let max = egui::vec2(
            (screen.width() - 2.0 * margin).clamp(240.0, MAX_WIDTH),
            (screen.height() - 2.0 * margin).max(160.0),
        );
        let compact = crate::style::is_compact(screen.size());
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(s.window)
            .inner_margin(if compact { 8 } else { 12 });
        let mut open_remote = false;
        egui::Window::new(i18n.tr("set-title"))
            .id(egui::Id::unique("tp-settings"))
            .open(&mut self.open)
            .collapsible(false)
            .resizable(false)
            // Przewijanie tylko w wąskim oknie (mniej niż 3 kolumny kart); przy 3 kolumnach
            // (od 1280×720 px przy 100–200%) treść mieści się bez przewijania.
            .vscroll(column_count(max.x - 24.0) < 3)
            .frame(frame)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .max_width(max.x)
            .max_height(max.y)
            .show(ctx, |ui| {
                if compact {
                    crate::style::apply_compact(ui.style_mut());
                }
                ui.set_width(max.x - 2.0 * frame.inner_margin.left as f32);
                let gap = if compact { 6.0 } else { 12.0 };
                ui.spacing_mut().item_spacing.x = gap;
                let width = ui.available_width();
                let columns = column_count(width);
                let cards = Cards {
                    layout,
                    theme,
                    i18n,
                    updates,
                    controls,
                    pad: if compact { 8.0 } else { crate::style::CARD_PAD },
                };
                ui.columns(columns, |cols| {
                    for (col, list) in cols.iter_mut().zip(card_columns(columns)) {
                        col.spacing_mut().item_spacing.y = if compact { 4.0 } else { 6.0 };
                        for (i, card) in list.iter().enumerate() {
                            if i > 0 {
                                col.add_space(gap / 2.0);
                            }
                            cards.show(col, *card, &mut events, &mut open_remote);
                        }
                    }
                });
                ui.add_space(gap / 2.0);
                cards.card(ui, |ui| about_row(ui, theme, i18n, &mut events));
            });
        if open_remote {
            self.remote_open = true;
        }
        if self.open {
            self.show_remote_keys(ctx, i18n, controls, &mut events);
        }
        if !self.open || !self.remote_open {
            self.capturing = None;
            self.conflict = None;
        }
        events
    }

    /// Okno „Klawisze pilota” (gdy otwarte; publiczne dla testu układu).
    pub fn show_remote_keys(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        controls: &ControlSettings<'_>,
        events: &mut Vec<SettingsEvent>,
    ) {
        if self.expand_remote.take() == Some(true) {
            self.remote_open = true;
        }
        if !self.remote_open {
            return;
        }
        let screen = ctx.content_rect();
        let mut state = (self.capturing, self.conflict);
        let mut remote_open = true;
        egui::Window::new(i18n.tr("set-remote"))
            .id(egui::Id::unique("tp-settings-remote"))
            .open(&mut remote_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .max_width((screen.width() - 32.0).clamp(240.0, 640.0))
            .max_height((screen.height() - 64.0).max(160.0))
            .show(ctx, |ui| {
                remote_keys(ui, controls, i18n, &mut state, events)
            });
        (self.capturing, self.conflict) = state;
        self.remote_open = remote_open;
    }
}

/// Najszersze okno ustawień (punkty).
const MAX_WIDTH: f32 = 1080.0;

/// Karty okna ustawień (bez „O programie” – wiersz na dole okna).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    Appearance,
    Language,
    Controls,
    Updates,
}

/// Liczba kolumn kart dla szerokości treści okna (punkty).
pub fn column_count(width: f32) -> usize {
    if width >= 600.0 {
        3
    } else if width >= 400.0 {
        2
    } else {
        1
    }
}

/// Które karty w której kolumnie (od lewej, z góry na dół).
pub fn card_columns(columns: usize) -> Vec<Vec<Card>> {
    use Card::*;
    match columns {
        3 => vec![vec![Appearance], vec![Language, Controls], vec![Updates]],
        2 => vec![vec![Appearance, Language], vec![Controls, Updates]],
        _ => vec![vec![Appearance, Language, Controls, Updates]],
    }
}

struct Cards<'a> {
    layout: LayoutKind,
    theme: &'a Theme,
    i18n: &'a I18n,
    updates: &'a UpdateSettings,
    controls: &'a ControlSettings<'a>,
    pad: f32,
}

impl Cards<'_> {
    /// Karta makiety A (tło, obrys, promień 8) na całą szerokość kolumny.
    fn card(&self, ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
        crate::style::card_frame(&self.theme.surface, 0.0, self.pad).show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
    }

    fn show(
        &self,
        ui: &mut egui::Ui,
        card: Card,
        events: &mut Vec<SettingsEvent>,
        open_remote: &mut bool,
    ) {
        let i18n = self.i18n;
        self.card(ui, |ui| match card {
            Card::Appearance => appearance(ui, self.layout, self.theme, i18n, events),
            Card::Language => {
                ui.label(crate::style::heading(i18n.tr("set-language")));
                language(ui, i18n, events);
            }
            Card::Controls => {
                *open_remote |= controls_card(ui, self.controls, i18n, events);
            }
            Card::Updates => updates_section(ui, self.updates, i18n, events),
        });
    }
}

/// Etykieta pola (półgruba, zawijana).
fn field_label(ui: &mut egui::Ui, text: String) {
    ui.add(egui::Label::new(RichText::new(text).strong()).wrap());
}

/// Lista rozwijana na całą szerokość karty z tekstem skracanym „…”.
fn combo(id: &str, selected: String) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id)
        .selected_text(selected)
        .truncate()
}

/// Karta „Wygląd”: układ okna, tryb i motyw (kolorowe próbki z nazwą w podpowiedzi).
fn appearance(
    ui: &mut egui::Ui,
    layout: LayoutKind,
    theme: &Theme,
    i18n: &I18n,
    events: &mut Vec<SettingsEvent>,
) {
    ui.label(crate::style::heading(i18n.tr("set-appearance")));
    field_label(ui, i18n.tr("set-layout"));
    let w = ui.available_width();
    combo("tp-settings-layout", i18n.tr(layout.name_key()))
        .width(w)
        .show_ui(ui, |ui| {
            for kind in LayoutKind::ALL {
                if ui
                    .selectable_label(layout == kind, i18n.tr(kind.name_key()))
                    .on_hover_text(i18n.tr(kind.description_key()))
                    .clicked()
                    && layout != kind
                {
                    events.push(SettingsEvent::SetLayout(kind));
                }
            }
        })
        .response
        .on_hover_text(i18n.tr(layout.description_key()));
    field_label(ui, i18n.tr("set-mode"));
    combo("tp-settings-mode", i18n.tr(theme.preference.name_key()))
        .width(w)
        .show_ui(ui, |ui| {
            for mode in Mode::ALL {
                if ui
                    .selectable_label(theme.preference == mode, i18n.tr(mode.name_key()))
                    .clicked()
                    && theme.preference != mode
                {
                    events.push(SettingsEvent::SetMode(mode));
                }
            }
        });
    field_label(ui, i18n.tr("set-theme"));
    ui.horizontal_wrapped(|ui| {
        for accent in Accent::ALL {
            if swatch(
                ui,
                accent.color(theme.mode),
                theme.accent == accent,
                &i18n.tr(accent.name_key()),
            )
            .clicked()
                && theme.accent != accent
            {
                events.push(SettingsEvent::SetAccent(accent));
            }
        }
    });
}

/// Próbka koloru motywu: kwadrat w kolorze akcentu, wybrany – z obwódką w kolorze tekstu.
/// Nazwa motywu w podpowiedzi i dla czytników ekranu; fokus z klawiatury, Enter wybiera.
fn swatch(ui: &mut egui::Ui, color: egui::Color32, selected: bool, name: &str) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    crate::style::label_for_screen_reader(&response, name, true);
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let r = egui::CornerRadius::same(crate::style::BUTTON_RADIUS as u8);
        ui.painter().rect_filled(rect.shrink(3.0), r, color);
        if selected || response.hovered() || response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(0.5),
                r,
                egui::Stroke::new(if selected { 2.0 } else { 1.0 }, visuals.text_color()),
                egui::StrokeKind::Inside,
            );
        }
    }
    response.on_hover_text(name)
}

/// Lista języków.
fn language(ui: &mut egui::Ui, i18n: &I18n, events: &mut Vec<SettingsEvent>) {
    let current = i18n.language();
    combo("tp-settings-language", current.native_name().to_owned())
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for lang in Language::ALL {
                if ui
                    .selectable_label(lang == current, lang.native_name())
                    .clicked()
                    && lang != current
                {
                    events.push(SettingsEvent::SetLanguage(lang));
                }
            }
        });
}

/// Karta „Sterowanie”: czas przewijania ±N s i przycisk „Klawisze pilota…” (własne okno).
/// Zwraca `true` po kliknięciu przycisku.
fn controls_card(
    ui: &mut egui::Ui,
    controls: &ControlSettings<'_>,
    i18n: &I18n,
    events: &mut Vec<SettingsEvent>,
) -> bool {
    ui.label(crate::style::heading(i18n.tr("set-controls")));
    field_label(ui, i18n.tr("set-jump"));
    combo("tp-settings-jump", i18n.tr(controls.jump_base.name_key()))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for base in JumpBase::ALL {
                if ui
                    .selectable_label(controls.jump_base == base, i18n.tr(base.name_key()))
                    .clicked()
                    && controls.jump_base != base
                {
                    events.push(SettingsEvent::SetJumpBase(base));
                }
            }
        });
    ui.add_space(2.0);
    ui.add(egui::Button::new(i18n.tr("set-remote-edit")).wrap())
        .on_hover_text(i18n.tr("set-remote-hint"))
        .clicked()
}

/// Okno „Klawisze pilota”: tabela akcji z klawiszami, „Dodaj klawisz”, „Wyczyść”,
/// „Przywróć domyślne”.
fn remote_keys(
    ui: &mut egui::Ui,
    controls: &ControlSettings<'_>,
    i18n: &I18n,
    state: &mut (Option<Action>, Option<Conflict>),
    events: &mut Vec<SettingsEvent>,
) {
    ui.add(egui::Label::new(RichText::new(i18n.tr("set-remote-hint")).weak()).wrap());
    let (capturing, conflict) = state;
    if let Some(c) = *conflict {
        let key = binding_label(&remote_binding(c.key, c.mods), i18n);
        ui.colored_label(
            ui.visuals().warn_fg_color,
            i18n.tr_args(
                "set-remote-conflict",
                &[
                    ("key", key.into()),
                    ("action", i18n.tr(c.other.def().name_key).into()),
                ],
            ),
        );
        ui.horizontal(|ui| {
            if ui.button(i18n.tr("set-remote-assign")).clicked() {
                events.push(SettingsEvent::AddRemoteKey {
                    action: c.action,
                    key: c.key,
                    mods: c.mods,
                });
                *conflict = None;
            }
            if ui.button(i18n.tr("set-remote-cancel")).clicked() {
                *conflict = None;
            }
        });
    }
    let reserve = ui.spacing().interact_size.y + 2.0 * ui.spacing().item_spacing.y;
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() - reserve).max(80.0))
        .show(ui, |ui| {
            egui::Grid::new("tp-settings-remote-grid")
                .striped(true)
                .show(ui, |ui| {
                    for d in ACTIONS {
                        ui.label(i18n.tr(d.name_key));
                        let keys: Vec<String> = controls
                            .keymap
                            .remote_for(d.action)
                            .iter()
                            .map(|b| binding_label(b, i18n))
                            .collect();
                        if keys.is_empty() {
                            ui.weak(i18n.tr("set-remote-none"));
                        } else {
                            ui.label(keys.join(" / "));
                        }
                        if *capturing == Some(d.action) {
                            if ui.button(i18n.tr("set-remote-cancel")).clicked() {
                                *capturing = None;
                            }
                            ui.label(RichText::new(i18n.tr("set-remote-press")).strong());
                        } else {
                            if ui
                                .add_enabled(
                                    conflict.is_none(),
                                    egui::Button::new(i18n.tr("set-remote-add")),
                                )
                                .clicked()
                            {
                                *capturing = Some(d.action);
                            }
                            if ui
                                .add_enabled(
                                    !keys.is_empty(),
                                    egui::Button::new(i18n.tr("set-remote-clear")),
                                )
                                .clicked()
                            {
                                events.push(SettingsEvent::ClearRemoteKeys(d.action));
                            }
                        }
                        ui.end_row();
                    }
                });
        });
    let changed = !controls.keymap.remote_overrides().is_empty();
    if ui
        .add_enabled(changed, egui::Button::new(i18n.tr("set-remote-reset")))
        .clicked()
    {
        *capturing = None;
        *conflict = None;
        events.push(SettingsEvent::ResetRemoteKeys);
    }
}

/// Wynik naciśnięcia klawisza przy przypisywaniu: zdarzenie do wykonania, nic (klawisz
/// już ma ta akcja) albo konflikt do potwierdzenia.
fn capture_result(
    keymap: &Keymap,
    action: Action,
    key: Key,
    mods: Mods,
) -> Result<Option<SettingsEvent>, Conflict> {
    if keymap
        .remote_for(action)
        .iter()
        .any(|b| b.key == key && b.mods == mods)
    {
        return Ok(None);
    }
    match keymap.conflict(key, mods, action) {
        Some(other) => Err(Conflict {
            action,
            key,
            mods,
            other,
        }),
        None => Ok(Some(SettingsEvent::AddRemoteKey { action, key, mods })),
    }
}

fn remote_binding(key: Key, mods: Mods) -> Binding {
    Binding {
        key,
        mods,
        source: Source::Remote,
    }
}

/// Sekcja „Aktualizacje”.
fn updates_section(
    ui: &mut egui::Ui,
    updates: &UpdateSettings,
    i18n: &I18n,
    events: &mut Vec<SettingsEvent>,
) {
    ui.label(crate::style::heading(i18n.tr("set-updates")));
    ui.label(i18n.tr_args(
        "set-version",
        &[("version", updates.version.clone().into())],
    ));
    if !updates.managed {
        ui.weak(i18n.tr("set-updates-unmanaged"));
        return;
    }
    check_row(ui, updates, i18n, events);
    let mut auto = updates.auto;
    // „Dla wszystkich” bez uprawnień administratora: przełącznik nieaktywny.
    let response = ui
        .add_enabled(
            !updates.auto_locked,
            egui::Checkbox::new(&mut auto, i18n.tr("set-auto-update")),
        )
        .on_hover_text(i18n.tr("set-auto-update-tip"))
        .on_disabled_hover_text(i18n.tr("set-auto-update-admin"));
    if response.changed() {
        events.push(SettingsEvent::SetAutoUpdate(auto));
    }
    if let Some(version) = &updates.roll_back_to {
        if ui
            .button(i18n.tr_args("set-roll-back", &[("version", version.clone().into())]))
            .clicked()
        {
            events.push(SettingsEvent::RollBack);
        }
    }
    if updates.restart_ready && ui.button(i18n.tr("upd-restart")).clicked() {
        events.push(SettingsEvent::RestartNow);
    }
}

/// „Sprawdź aktualizacje teraz” i wynik pod przyciskiem. W trakcie przycisk jest
/// nieaktywny, a postęp to tekst (i pasek przy pobieraniu) – okno odświeża się tylko po
/// zmianie etapu (wywołanie zwrotne wątku aktualizacji), bez animacji.
fn check_row(
    ui: &mut egui::Ui,
    updates: &UpdateSettings,
    i18n: &I18n,
    events: &mut Vec<SettingsEvent>,
) {
    let busy = updates.check.as_ref().is_some_and(|c| c.busy());
    if ui
        .add_enabled(
            !busy,
            crate::style::primary_button(ui, &i18n.tr("upd-check-now"), None),
        )
        .clicked()
    {
        events.push(SettingsEvent::CheckUpdates);
    }
    let Some(status) = &updates.check else {
        return;
    };
    let text = match status.version() {
        Some(v) => i18n.tr_args(status.key(), &[("version", v.to_owned().into())]),
        None => i18n.tr(status.key()),
    };
    if status.is_problem() {
        ui.colored_label(ui.visuals().warn_fg_color, text);
    } else {
        ui.label(text);
    }
    if let crate::update::CheckStatus::Downloading {
        percent: Some(p), ..
    } = status
    {
        ui.add(egui::ProgressBar::new(f32::from(*p) / 100.0).desired_height(6.0));
    }
}

/// „O programie” (karta na dole okna ustawień, makieta A): logo, nazwa z wersją, autor,
/// licencja i odnośniki w zawijanym wierszu (publiczna dla testu układu).
pub fn about_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    i18n: &I18n,
    events: &mut Vec<SettingsEvent>,
) {
    let weak = ui.visuals().weak_text_color();
    ui.horizontal_wrapped(|ui| {
        // Każdy element w całości w jednym wierszu (zawija się cały, nie w środku).
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.label(crate::style::heading(i18n.tr("about-title")));
        let height = 24.0;
        ui.add(
            egui::Image::new(about::logo(theme.dark))
                .fit_to_exact_size(egui::vec2(height * about::LOGO_ASPECT, height)),
        );
        ui.label(crate::style::strong(i18n.tr_args(
            "about-name-version",
            &[
                ("name", about::APP_NAME.into()),
                ("version", about::version().into()),
            ],
        )));
        ui.label(
            RichText::new(i18n.tr_args("about-author", &[("author", about::AUTHOR.into())]))
                .color(weak),
        );
        ui.label(
            RichText::new(i18n.tr_args("about-license", &[("license", about::LICENSE_ID.into())]))
                .color(weak),
        );
        for link in AboutLink::ALL {
            if ui.link(i18n.tr(link.name_key())).clicked() {
                events.push(SettingsEvent::OpenLink(link));
            }
        }
    });
}

/// Wiersz „O programie” w oknie ustawień.
fn about_row(ui: &mut egui::Ui, theme: &Theme, i18n: &I18n, events: &mut Vec<SettingsEvent>) {
    about_section(ui, theme, i18n, events);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_core::{PauseAction, PauseOverride, Schedule, Segment, SegmentKind};

    #[test]
    fn czas_przewijania_z_sesji() {
        assert_eq!(JumpBase::from_session(None), JumpBase::Schedule);
        assert_eq!(JumpBase::from_session(Some("x")), JumpBase::Schedule);
        for base in JumpBase::ALL {
            assert_eq!(JumpBase::from_session(Some(base.id())), base);
        }
    }

    /// 1 kHz: dźwięk 0–1000, pauza 1000–2000 (pominięta), dźwięk 2000–3000.
    fn schedule() -> Schedule {
        let segs = vec![
            Segment {
                start: 0,
                end: 1000,
                kind: SegmentKind::Sound,
            },
            Segment {
                start: 1000,
                end: 2000,
                kind: SegmentKind::Pause,
            },
            Segment {
                start: 2000,
                end: 3000,
                kind: SegmentKind::Sound,
            },
        ];
        Schedule::from_segments(
            &segs,
            1000,
            3000,
            &[PauseOverride::for_segment(&segs[1], PauseAction::Skip)],
        )
    }

    #[test]
    fn przewijanie_w_czasie_harmonogramu_i_oryginalu() {
        let s = schedule();
        assert_eq!(s.len(), 2000);
        // +1,5 s od 500: w harmonogramie 2000 (koniec), w oryginale 2000 → 1000 w harmonogramie.
        assert_eq!(s.jump(500, 1.5, JumpBase::Schedule.time_base()), 2000);
        assert_eq!(s.jump(500, 1.5, JumpBase::Original.time_base()), 1000);
        // −1 s od 1500 (= 2500 w oryginale): harmonogram 500, oryginał 1500 → pauza pominięta → 1000.
        assert_eq!(s.jump(1500, -1.0, JumpBase::Schedule.time_base()), 500);
        assert_eq!(s.jump(1500, -1.0, JumpBase::Original.time_base()), 1000);
    }

    #[test]
    fn przypisanie_klawisza_pilota_z_konfliktem() {
        let k = Keymap::default();
        // Wolny klawisz – od razu zdarzenie.
        assert_eq!(
            capture_result(&k, Action::SkipTrack, Key::Q, Mods::NONE),
            Ok(Some(SettingsEvent::AddRemoteKey {
                action: Action::SkipTrack,
                key: Key::Q,
                mods: Mods::NONE
            }))
        );
        // Klawisz już tej akcji – nic.
        assert_eq!(
            capture_result(&k, Action::SkipPause, Key::PageDown, Mods::NONE),
            Ok(None)
        );
        // Klawisz innej akcji (także klawiatury) – konflikt do potwierdzenia.
        let c = capture_result(&k, Action::SkipTrack, Key::Space, Mods::NONE).unwrap_err();
        assert_eq!(c.other, Action::PlayPause);
    }
}
