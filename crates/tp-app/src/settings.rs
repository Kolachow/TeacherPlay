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
    /// Jednorazowo rozwiń „Klawisze pilota” (np. test układu).
    expand_remote: Option<bool>,
}

impl SettingsWindow {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.capturing = None;
        self.conflict = None;
    }

    /// Rozwija sekcję „Klawisze pilota” przy następnym rysowaniu.
    pub fn expand_remote_keys(&mut self) {
        self.expand_remote = Some(true);
    }

    /// Okno czeka na klawisz pilota – skróty programu są wtedy wyłączone.
    pub fn is_capturing(&self) -> bool {
        self.open && (self.capturing.is_some() || self.conflict.is_some())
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
            return events;
        }
        self.capture(ctx, controls.keymap, &mut events);
        let mut state = (self.capturing, self.conflict);
        let expand = self.expand_remote.take();
        // Okno mieści się na ekranie przy każdym skalowaniu: treść przewijana, długie
        // teksty zawijane do szerokości okna.
        let screen = ctx.content_rect();
        egui::Window::new(i18n.tr("set-title"))
            .id(egui::Id::unique("tp-settings"))
            .open(&mut self.open)
            .collapsible(false)
            .resizable(false)
            .vscroll(true)
            .max_width((screen.width() - 32.0).clamp(240.0, 560.0))
            .max_height((screen.height() - 64.0).max(160.0))
            .show(ctx, |ui| {
                ui.label(crate::style::heading(i18n.tr("set-appearance")));
                ui.add_space(4.0);
                ui.label(RichText::new(i18n.tr("set-layout")).strong());
                for kind in LayoutKind::ALL {
                    if ui.radio(layout == kind, i18n.tr(kind.name_key())).clicked()
                        && layout != kind
                    {
                        events.push(SettingsEvent::SetLayout(kind));
                    }
                    ui.indent(kind.id(), |ui| {
                        ui.weak(i18n.tr(kind.description_key()));
                    });
                }
                ui.add_space(8.0);
                ui.label(RichText::new(i18n.tr("set-mode")).strong());
                ui.horizontal(|ui| {
                    for mode in Mode::ALL {
                        if ui
                            .radio(theme.preference == mode, i18n.tr(mode.name_key()))
                            .clicked()
                            && theme.preference != mode
                        {
                            events.push(SettingsEvent::SetMode(mode));
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(i18n.tr("set-theme")).strong());
                egui::Grid::new("tp-settings-themes").show(ui, |ui| {
                    for (i, accent) in Accent::ALL.into_iter().enumerate() {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                            ui.painter()
                                .rect_filled(rect, 2.0, accent.color(theme.mode));
                            if ui
                                .radio(theme.accent == accent, i18n.tr(accent.name_key()))
                                .clicked()
                                && theme.accent != accent
                            {
                                events.push(SettingsEvent::SetAccent(accent));
                            }
                        });
                        if i % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(crate::style::heading(i18n.tr("set-language")));
                let current = i18n.language();
                egui::ComboBox::from_id_salt("tp-settings-language")
                    .selected_text(current.native_name())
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
                ui.add_space(8.0);
                controls_section(ui, controls, i18n, &mut state, expand, &mut events);
                ui.add_space(8.0);
                updates_section(ui, updates, i18n, &mut events);
                ui.add_space(8.0);
                about_section(ui, theme, i18n, &mut events);
            });
        (self.capturing, self.conflict) = state;
        if !self.open {
            self.capturing = None;
            self.conflict = None;
        }
        events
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

/// Sekcja „Sterowanie”: czas przewijania ±N s i klawisze pilota.
fn controls_section(
    ui: &mut egui::Ui,
    controls: &ControlSettings<'_>,
    i18n: &I18n,
    state: &mut (Option<Action>, Option<Conflict>),
    expand: Option<bool>,
    events: &mut Vec<SettingsEvent>,
) {
    ui.label(crate::style::heading(i18n.tr("set-controls")));
    ui.label(RichText::new(i18n.tr("set-jump")).strong());
    for base in JumpBase::ALL {
        if ui
            .radio(controls.jump_base == base, i18n.tr(base.name_key()))
            .clicked()
            && controls.jump_base != base
        {
            events.push(SettingsEvent::SetJumpBase(base));
        }
    }
    ui.add_space(4.0);
    egui::CollapsingHeader::new(RichText::new(i18n.tr("set-remote")).strong())
        .id_salt("tp-settings-remote")
        .open(expand)
        .show(ui, |ui| {
            ui.weak(i18n.tr("set-remote-hint"));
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
            egui::ScrollArea::vertical()
                .max_height(260.0)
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
        });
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
    if updates.auto_locked {
        ui.weak(i18n.tr("set-auto-update-admin"));
    }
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

/// Sekcja „O programie” (część okna ustawień; publiczna dla testu układu).
pub fn about_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    i18n: &I18n,
    events: &mut Vec<SettingsEvent>,
) {
    ui.label(crate::style::heading(i18n.tr("about-title")));
    ui.add_space(4.0);
    // Karta „O programie” (makieta A): logo, nazwa z wersją, autor i licencja.
    crate::style::card_frame(&theme.surface, 0.0, crate::style::CARD_PAD).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let height = 40.0;
        ui.add(
            egui::Image::new(about::logo(theme.dark))
                .fit_to_exact_size(egui::vec2(height * about::LOGO_ASPECT, height)),
        );
        ui.add_space(4.0);
        ui.label(crate::style::strong(i18n.tr_args(
            "about-name-version",
            &[
                ("name", about::APP_NAME.into()),
                ("version", about::version().into()),
            ],
        )));
        let weak = ui.visuals().weak_text_color();
        ui.label(
            RichText::new(i18n.tr_args("about-author", &[("author", about::AUTHOR.into())]))
                .color(weak),
        );
        ui.label(
            RichText::new(i18n.tr_args("about-license", &[("license", about::LICENSE_ID.into())]))
                .color(weak),
        );
    });
    ui.add_space(4.0);
    for link in AboutLink::ALL {
        if ui.link(i18n.tr(link.name_key())).clicked() {
            events.push(SettingsEvent::OpenLink(link));
        }
    }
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
