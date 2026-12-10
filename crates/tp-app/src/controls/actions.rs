//! Jedna tabela akcji sterowania (PLAN.md §7 „Skróty”): z niej korzystają skróty
//! klawiszowe, pilot prezentacyjny, przyciski paska i tooltipy. Bez okna – testowane w całości.

use eframe::egui::{Key, Modifiers};
use tp_i18n::I18n;

use super::icons::Icon;

/// Akcja użytkownika dostępna z paska, klawiatury lub pilota.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    OpenFile,
    PlayPause,
    ToStart,
    PrevFile,
    NextFile,
    SeekBack30,
    SeekBack10,
    SeekBack5,
    SeekFwd5,
    SeekFwd10,
    SeekFwd30,
    SkipPause,
    SkipTrack,
    PrevPart,
    TempoDown,
    TempoUp,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    /// „Wykryj części” – podgląd auto-podziału na części zadania.
    DetectParts,
    /// Esc: usuń zaznaczenie na widmie (PLAY znów gra całe nagranie).
    ClearSelection,
    /// Delete: usuń zaznaczoną część linii szczegółowej albo zapisaną listę fragmentów.
    DeleteSelected,
    /// F2: zmień nazwę zaznaczonej zapisanej listy fragmentów.
    Rename,
}

/// Skąd pochodzi skrót (do podpowiedzi „pilot: …”).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Keyboard,
    /// Pilot prezentacyjny wysyła zwykłe klawisze (PageUp/PageDown, B, `.`, F5).
    Remote,
}

/// Modyfikatory skrótu (dopasowanie dokładne: Shift+Enter to nie Enter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Mods {
    pub const NONE: Mods = Mods {
        ctrl: false,
        shift: false,
        alt: false,
    };
    pub const CTRL: Mods = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    pub const SHIFT: Mods = Mods {
        shift: true,
        ..Mods::NONE
    };
    pub const ALT: Mods = Mods {
        alt: true,
        ..Mods::NONE
    };
    pub const CTRL_SHIFT: Mods = Mods {
        ctrl: true,
        shift: true,
        alt: false,
    };

    /// Ctrl na Windows/Linux (`command` w egui to Ctrl albo Cmd).
    pub fn from_egui(m: &Modifiers) -> Self {
        Self {
            ctrl: m.ctrl || m.command,
            shift: m.shift,
            alt: m.alt,
        }
    }
}

/// Jedno przypisanie klawisza do akcji.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Binding {
    pub key: Key,
    pub mods: Mods,
    pub source: Source,
}

const fn kb(key: Key, mods: Mods) -> Binding {
    Binding {
        key,
        mods,
        source: Source::Keyboard,
    }
}

const fn remote(key: Key, mods: Mods) -> Binding {
    Binding {
        key,
        mods,
        source: Source::Remote,
    }
}

/// Opis akcji w tabeli.
#[derive(Clone, Copy, Debug)]
pub struct ActionDef {
    pub action: Action,
    /// Klucz Fluent nazwy (tooltip, menu). `PlayPause` ma też `act-pause` (patrz [`label_key`]).
    pub name_key: &'static str,
    pub icon: Option<Icon>,
    pub bindings: &'static [Binding],
}

/// Tabela domyślnych skrótów (PLAN.md §7). Mapowanie można nadpisać w [`Keymap`].
pub const ACTIONS: &[ActionDef] = &[
    ActionDef {
        action: Action::OpenFile,
        name_key: "act-open-file",
        icon: Some(Icon::Open),
        bindings: &[kb(Key::O, Mods::CTRL)],
    },
    ActionDef {
        action: Action::PlayPause,
        name_key: "act-play",
        icon: Some(Icon::Play),
        bindings: &[
            kb(Key::Space, Mods::NONE),
            remote(Key::B, Mods::NONE),
            remote(Key::Period, Mods::NONE),
            remote(Key::F5, Mods::NONE),
            remote(Key::F5, Mods::SHIFT),
        ],
    },
    ActionDef {
        action: Action::ToStart,
        name_key: "act-to-start",
        icon: Some(Icon::ToStart),
        bindings: &[kb(Key::Home, Mods::NONE)],
    },
    ActionDef {
        action: Action::PrevFile,
        name_key: "act-prev-file",
        icon: Some(Icon::PrevFile),
        bindings: &[kb(Key::ArrowLeft, Mods::CTRL)],
    },
    ActionDef {
        action: Action::NextFile,
        name_key: "act-next-file",
        icon: Some(Icon::NextFile),
        bindings: &[kb(Key::ArrowRight, Mods::CTRL)],
    },
    ActionDef {
        action: Action::SeekBack30,
        name_key: "act-seek-back-30",
        icon: Some(Icon::Back30),
        bindings: &[kb(Key::ArrowLeft, Mods::ALT)],
    },
    ActionDef {
        action: Action::SeekBack10,
        name_key: "act-seek-back-10",
        icon: Some(Icon::Back10),
        bindings: &[kb(Key::ArrowLeft, Mods::SHIFT)],
    },
    ActionDef {
        action: Action::SeekBack5,
        name_key: "act-seek-back-5",
        icon: Some(Icon::Back5),
        bindings: &[kb(Key::ArrowLeft, Mods::NONE)],
    },
    ActionDef {
        action: Action::SeekFwd5,
        name_key: "act-seek-fwd-5",
        icon: Some(Icon::Fwd5),
        bindings: &[kb(Key::ArrowRight, Mods::NONE)],
    },
    ActionDef {
        action: Action::SeekFwd10,
        name_key: "act-seek-fwd-10",
        icon: Some(Icon::Fwd10),
        bindings: &[kb(Key::ArrowRight, Mods::SHIFT)],
    },
    ActionDef {
        action: Action::SeekFwd30,
        name_key: "act-seek-fwd-30",
        icon: Some(Icon::Fwd30),
        bindings: &[kb(Key::ArrowRight, Mods::ALT)],
    },
    ActionDef {
        action: Action::SkipPause,
        name_key: "act-skip-pause",
        icon: Some(Icon::SkipPause),
        bindings: &[
            kb(Key::Enter, Mods::NONE),
            remote(Key::PageDown, Mods::NONE),
        ],
    },
    ActionDef {
        action: Action::SkipTrack,
        name_key: "act-skip-track",
        icon: Some(Icon::SkipTrack),
        bindings: &[kb(Key::Enter, Mods::CTRL)],
    },
    ActionDef {
        action: Action::PrevPart,
        name_key: "act-prev-part",
        icon: Some(Icon::PrevPart),
        bindings: &[
            kb(Key::Backspace, Mods::NONE),
            remote(Key::PageUp, Mods::NONE),
        ],
    },
    ActionDef {
        action: Action::TempoDown,
        name_key: "act-tempo-down",
        icon: Some(Icon::TempoDown),
        bindings: &[kb(Key::OpenBracket, Mods::NONE)],
    },
    ActionDef {
        action: Action::TempoUp,
        name_key: "act-tempo-up",
        icon: Some(Icon::TempoUp),
        bindings: &[kb(Key::CloseBracket, Mods::NONE)],
    },
    ActionDef {
        action: Action::Undo,
        name_key: "act-undo",
        icon: Some(Icon::Undo),
        bindings: &[kb(Key::Z, Mods::CTRL)],
    },
    ActionDef {
        action: Action::Redo,
        name_key: "act-redo",
        icon: Some(Icon::Redo),
        bindings: &[kb(Key::Y, Mods::CTRL), kb(Key::Z, Mods::CTRL_SHIFT)],
    },
    ActionDef {
        action: Action::ZoomIn,
        name_key: "act-zoom-in",
        icon: Some(Icon::ZoomIn),
        bindings: &[kb(Key::Equals, Mods::CTRL), kb(Key::Plus, Mods::CTRL)],
    },
    ActionDef {
        action: Action::ZoomOut,
        name_key: "act-zoom-out",
        icon: Some(Icon::ZoomOut),
        bindings: &[kb(Key::Minus, Mods::CTRL)],
    },
    ActionDef {
        action: Action::DetectParts,
        name_key: "act-detect-parts",
        icon: Some(Icon::DetectParts),
        bindings: &[kb(Key::D, Mods::CTRL)],
    },
    ActionDef {
        action: Action::ClearSelection,
        name_key: "act-clear-selection",
        icon: None,
        bindings: &[kb(Key::Escape, Mods::NONE)],
    },
    ActionDef {
        action: Action::DeleteSelected,
        name_key: "act-delete-selected",
        icon: None,
        bindings: &[kb(Key::Delete, Mods::NONE)],
    },
    ActionDef {
        action: Action::Rename,
        name_key: "act-rename",
        icon: None,
        bindings: &[kb(Key::F2, Mods::NONE)],
    },
];

impl Action {
    /// Stały identyfikator akcji w zapisie ustawień (klawisze pilota).
    pub fn id(self) -> &'static str {
        match self {
            Action::OpenFile => "open_file",
            Action::PlayPause => "play_pause",
            Action::ToStart => "to_start",
            Action::PrevFile => "prev_file",
            Action::NextFile => "next_file",
            Action::SeekBack30 => "seek_back_30",
            Action::SeekBack10 => "seek_back_10",
            Action::SeekBack5 => "seek_back_5",
            Action::SeekFwd5 => "seek_fwd_5",
            Action::SeekFwd10 => "seek_fwd_10",
            Action::SeekFwd30 => "seek_fwd_30",
            Action::SkipPause => "skip_pause",
            Action::SkipTrack => "skip_track",
            Action::PrevPart => "prev_part",
            Action::TempoDown => "tempo_down",
            Action::TempoUp => "tempo_up",
            Action::Undo => "undo",
            Action::Redo => "redo",
            Action::ZoomIn => "zoom_in",
            Action::ZoomOut => "zoom_out",
            Action::DetectParts => "detect_parts",
            Action::ClearSelection => "clear_selection",
            Action::DeleteSelected => "delete_selected",
            Action::Rename => "rename",
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        ACTIONS.iter().map(|d| d.action).find(|a| a.id() == id)
    }

    pub fn def(self) -> &'static ActionDef {
        ACTIONS
            .iter()
            .find(|d| d.action == self)
            .expect("każda akcja jest w tabeli ACTIONS")
    }

    /// Przewinięcie w sekundach (ujemne = wstecz) dla akcji ±5/10/30 s.
    pub fn seek_secs(self) -> Option<f64> {
        Some(match self {
            Action::SeekBack30 => -30.0,
            Action::SeekBack10 => -10.0,
            Action::SeekBack5 => -5.0,
            Action::SeekFwd5 => 5.0,
            Action::SeekFwd10 => 10.0,
            Action::SeekFwd30 => 30.0,
            _ => return None,
        })
    }

    /// Czy przytrzymanie klawisza ma powtarzać akcję (tylko przewijanie).
    pub fn repeats(self) -> bool {
        self.seek_secs().is_some()
    }

    /// Klucz Fluent nazwy z uwzględnieniem stanu (Odtwórz / Wstrzymaj).
    pub fn label_key(self, playing: bool) -> &'static str {
        match (self, playing) {
            (Action::PlayPause, true) => "act-pause",
            _ => self.def().name_key,
        }
    }

    /// Ikona z uwzględnieniem stanu (Play / Pause).
    pub fn icon(self, playing: bool) -> Option<Icon> {
        match (self, playing) {
            (Action::PlayPause, true) => Some(Icon::Pause),
            _ => self.def().icon,
        }
    }
}

/// Aktywna mapa klawiszy (domyślna z [`ACTIONS`], z możliwością nadpisania w ustawieniach).
#[derive(Clone, Debug)]
pub struct Keymap {
    entries: Vec<(Binding, Action)>,
}

impl Default for Keymap {
    fn default() -> Self {
        let entries = ACTIONS
            .iter()
            .flat_map(|d| d.bindings.iter().map(move |b| (*b, d.action)))
            .collect();
        Self { entries }
    }
}

impl Keymap {
    /// Akcja przypisana do klawisza z modyfikatorami (dopasowanie dokładne).
    pub fn resolve(&self, key: Key, mods: Mods) -> Option<Action> {
        self.entries
            .iter()
            .find(|(b, _)| b.key == key && b.mods == mods)
            .map(|(_, a)| *a)
    }

    pub fn bindings_for(&self, action: Action) -> Vec<Binding> {
        self.entries
            .iter()
            .filter(|(_, a)| *a == action)
            .map(|(b, _)| *b)
            .collect()
    }

    /// Zastępuje wszystkie przypisania akcji (konfiguracja w ustawieniach). Klawisze
    /// zajęte przez inne akcje są im odbierane, żeby jeden skrót miał jedną akcję.
    pub fn rebind(&mut self, action: Action, bindings: &[Binding]) {
        self.entries.retain(|(b, a)| {
            *a != action && !bindings.iter().any(|n| n.key == b.key && n.mods == b.mods)
        });
        self.entries.extend(bindings.iter().map(|b| (*b, action)));
    }

    /// Klawisze pilota akcji.
    pub fn remote_for(&self, action: Action) -> Vec<Binding> {
        self.bindings_for(action)
            .into_iter()
            .filter(|b| b.source == Source::Remote)
            .collect()
    }

    /// Inna akcja, która ma już ten klawisz (klawiatura albo pilot) – konflikt.
    pub fn conflict(&self, key: Key, mods: Mods, action: Action) -> Option<Action> {
        self.resolve(key, mods).filter(|a| *a != action)
    }

    /// Zastępuje klawisze pilota akcji (skróty klawiatury zostają). Klawisz zajęty przez
    /// inną akcję jest jej odbierany – jeden skrót ma jedną akcję.
    pub fn set_remote(&mut self, action: Action, keys: &[(Key, Mods)]) {
        self.entries.retain(|(b, a)| {
            !(*a == action && b.source == Source::Remote)
                && !keys.iter().any(|(k, m)| *k == b.key && *m == b.mods)
        });
        self.entries
            .extend(keys.iter().map(|(key, mods)| (remote(*key, *mods), action)));
    }

    /// Mapa z klawiszami pilota zmienionymi w ustawieniach (identyfikator akcji → skróty
    /// tekstowo, jak w [`binding_to_text`]). Nieznane akcje i skróty są pomijane.
    pub fn with_remote_overrides(
        overrides: &std::collections::BTreeMap<String, Vec<String>>,
    ) -> Self {
        let mut map = Self::default();
        for d in ACTIONS {
            if let Some(list) = overrides.get(d.action.id()) {
                let keys: Vec<(Key, Mods)> =
                    list.iter().filter_map(|t| binding_from_text(t)).collect();
                map.set_remote(d.action, &keys);
            }
        }
        map
    }

    /// Klawisze pilota różne od domyślnych – do zapisu w ustawieniach (pusta mapa, gdy
    /// wszystko jest domyślne).
    pub fn remote_overrides(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        let default = Keymap::default();
        ACTIONS
            .iter()
            .filter(|d| self.remote_for(d.action) != default.remote_for(d.action))
            .map(|d| {
                let keys = self
                    .remote_for(d.action)
                    .iter()
                    .map(|b| binding_to_text(b.key, b.mods))
                    .collect();
                (d.action.id().to_owned(), keys)
            })
            .collect()
    }

    /// Tekst skrótów do tooltipu, np. „Enter · pilot: PageDown” (pusty, gdy brak skrótu).
    pub fn shortcut_text(&self, action: Action, i18n: &I18n) -> String {
        let join = |source: Source| -> String {
            self.bindings_for(action)
                .iter()
                .filter(|b| b.source == source)
                .map(|b| binding_label(b, i18n))
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let keys = join(Source::Keyboard);
        let remote = join(Source::Remote);
        match (keys.is_empty(), remote.is_empty()) {
            (true, true) => String::new(),
            (false, true) => keys,
            (true, false) => i18n.tr_args("tip-remote", &[("keys", remote.into())]),
            (false, false) => format!(
                "{keys} · {}",
                i18n.tr_args("tip-remote", &[("keys", remote.into())])
            ),
        }
    }

    /// Cały tooltip: nazwa akcji + skróty w nawiasie.
    pub fn tooltip(&self, action: Action, name: &str, i18n: &I18n) -> String {
        let shortcuts = self.shortcut_text(action, i18n);
        if shortcuts.is_empty() {
            name.to_owned()
        } else {
            format!("{name} ({shortcuts})")
        }
    }
}

/// Skrót w zapisie ustawień: `"Ctrl+Alt+Shift+PageDown"` (nazwy klawiszy egui, niezależne
/// od języka).
pub fn binding_to_text(key: Key, mods: Mods) -> String {
    let mut s = String::new();
    for (on, name) in [
        (mods.ctrl, "Ctrl+"),
        (mods.alt, "Alt+"),
        (mods.shift, "Shift+"),
    ] {
        if on {
            s.push_str(name);
        }
    }
    s.push_str(key.name());
    s
}

/// Odczyt [`binding_to_text`]; `None` dla nieznanego klawisza.
pub fn binding_from_text(text: &str) -> Option<(Key, Mods)> {
    let mut mods = Mods::NONE;
    let mut rest = text;
    loop {
        if let Some(r) = rest.strip_prefix("Ctrl+") {
            mods.ctrl = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Alt+") {
            mods.alt = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Shift+") {
            mods.shift = true;
            rest = r;
        } else {
            break;
        }
    }
    Key::from_name(rest).map(|k| (k, mods))
}

/// Czytelna nazwa klawisza (Spacja tłumaczona, reszta jak na klawiaturze).
pub fn key_label(key: Key, i18n: &I18n) -> String {
    match key {
        Key::Space => i18n.tr("key-space"),
        Key::ArrowLeft => "←".into(),
        Key::ArrowRight => "→".into(),
        Key::ArrowUp => "↑".into(),
        Key::ArrowDown => "↓".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Period => ".".into(),
        Key::Equals => "=".into(),
        Key::Plus => "+".into(),
        Key::Minus => "−".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        other => other.name().to_owned(),
    }
}

/// „Ctrl+Shift+Z”, „Alt+←”, „Spacja”.
pub fn binding_label(b: &Binding, i18n: &I18n) -> String {
    let mut s = String::new();
    if b.mods.ctrl {
        s.push_str("Ctrl+");
    }
    if b.mods.alt {
        s.push_str("Alt+");
    }
    if b.mods.shift {
        s.push_str("Shift+");
    }
    s.push_str(&key_label(b.key, i18n));
    s
}

/// Znajduje akcję dla zdarzeń klawiatury z jednej klatki: zwraca akcje do wykonania i
/// indeksy zdarzeń do skonsumowania (żeby egui nie użyło ich do nawigacji fokusu).
pub fn match_events(keymap: &Keymap, events: &[eframe::egui::Event]) -> Vec<(usize, Action)> {
    let mut out = Vec::new();
    for (i, ev) in events.iter().enumerate() {
        if let eframe::egui::Event::Key {
            key,
            pressed: true,
            repeat,
            modifiers,
            ..
        } = ev
        {
            if let Some(action) = keymap.resolve(*key, Mods::from_egui(modifiers)) {
                if !*repeat || action.repeats() {
                    out.push((i, action));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event;
    use std::collections::HashSet;
    use tp_i18n::Language;

    fn key_event(key: Key, mods: Mods, repeat: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers {
                ctrl: mods.ctrl,
                command: mods.ctrl,
                shift: mods.shift,
                alt: mods.alt,
                ..Modifiers::NONE
            },
        }
    }

    #[test]
    fn tabela_ma_kazda_akcje_raz() {
        let all: HashSet<_> = ACTIONS.iter().map(|d| d.action).collect();
        assert_eq!(all.len(), ACTIONS.len());
        for d in ACTIONS {
            assert_eq!(d.action.def().action, d.action);
        }
    }

    #[test]
    fn skrot_ma_jedna_akcje() {
        let mut seen = HashSet::new();
        for d in ACTIONS {
            for b in d.bindings {
                assert!(
                    seen.insert((b.key, b.mods)),
                    "skrót {:?} {:?} użyty dwa razy",
                    b.key,
                    b.mods
                );
            }
        }
    }

    #[test]
    fn domyslne_skroty_zgodne_z_planem() {
        let k = Keymap::default();
        let r = |key, mods| k.resolve(key, mods);
        assert_eq!(r(Key::Space, Mods::NONE), Some(Action::PlayPause));
        assert_eq!(r(Key::B, Mods::NONE), Some(Action::PlayPause));
        assert_eq!(r(Key::Period, Mods::NONE), Some(Action::PlayPause));
        assert_eq!(r(Key::F5, Mods::NONE), Some(Action::PlayPause));
        assert_eq!(r(Key::ArrowLeft, Mods::CTRL), Some(Action::PrevFile));
        assert_eq!(r(Key::ArrowRight, Mods::CTRL), Some(Action::NextFile));
        assert_eq!(r(Key::Home, Mods::NONE), Some(Action::ToStart));
        assert_eq!(r(Key::ArrowLeft, Mods::NONE), Some(Action::SeekBack5));
        assert_eq!(r(Key::ArrowLeft, Mods::SHIFT), Some(Action::SeekBack10));
        assert_eq!(r(Key::ArrowLeft, Mods::ALT), Some(Action::SeekBack30));
        assert_eq!(r(Key::ArrowRight, Mods::NONE), Some(Action::SeekFwd5));
        assert_eq!(r(Key::ArrowRight, Mods::SHIFT), Some(Action::SeekFwd10));
        assert_eq!(r(Key::ArrowRight, Mods::ALT), Some(Action::SeekFwd30));
        assert_eq!(r(Key::Enter, Mods::NONE), Some(Action::SkipPause));
        assert_eq!(r(Key::PageDown, Mods::NONE), Some(Action::SkipPause));
        assert_eq!(r(Key::Enter, Mods::CTRL), Some(Action::SkipTrack));
        assert_eq!(r(Key::Backspace, Mods::NONE), Some(Action::PrevPart));
        assert_eq!(r(Key::PageUp, Mods::NONE), Some(Action::PrevPart));
        assert_eq!(r(Key::OpenBracket, Mods::NONE), Some(Action::TempoDown));
        assert_eq!(r(Key::CloseBracket, Mods::NONE), Some(Action::TempoUp));
        assert_eq!(r(Key::Z, Mods::CTRL), Some(Action::Undo));
        assert_eq!(r(Key::Y, Mods::CTRL), Some(Action::Redo));
        assert_eq!(r(Key::Z, Mods::CTRL_SHIFT), Some(Action::Redo));
        assert_eq!(r(Key::Equals, Mods::CTRL), Some(Action::ZoomIn));
        assert_eq!(r(Key::Minus, Mods::CTRL), Some(Action::ZoomOut));
        assert_eq!(r(Key::D, Mods::CTRL), Some(Action::DetectParts));
        // Od 1.1: zaznaczenie, linia szczegółowa i zapisane fragmenty.
        assert_eq!(r(Key::Escape, Mods::NONE), Some(Action::ClearSelection));
        assert_eq!(r(Key::Delete, Mods::NONE), Some(Action::DeleteSelected));
        assert_eq!(r(Key::F2, Mods::NONE), Some(Action::Rename));
    }

    #[test]
    fn dopasowanie_jest_dokladne() {
        let k = Keymap::default();
        // Shift+Enter ani Ctrl+Shift+Enter nie są „Pomiń pauzę”.
        assert_eq!(k.resolve(Key::Enter, Mods::SHIFT), None);
        assert_eq!(k.resolve(Key::Enter, Mods::CTRL_SHIFT), None);
        assert_eq!(k.resolve(Key::Space, Mods::CTRL), None);
    }

    #[test]
    fn zdarzenia_z_klatki() {
        let k = Keymap::default();
        let events = vec![
            key_event(Key::A, Mods::NONE, false),
            key_event(Key::Space, Mods::NONE, false),
            key_event(Key::Space, Mods::NONE, true),
            key_event(Key::ArrowRight, Mods::NONE, true),
            key_event(Key::Enter, Mods::CTRL, false),
        ];
        let m = match_events(&k, &events);
        assert_eq!(
            m,
            vec![
                (1, Action::PlayPause),
                (3, Action::SeekFwd5),
                (4, Action::SkipTrack)
            ],
            "powtórzona spacja pominięta, powtórzona strzałka przewija dalej"
        );
    }

    #[test]
    fn przewijanie_w_sekundach() {
        assert_eq!(Action::SeekBack30.seek_secs(), Some(-30.0));
        assert_eq!(Action::SeekFwd10.seek_secs(), Some(10.0));
        assert_eq!(Action::SkipPause.seek_secs(), None);
        let secs: Vec<_> = ACTIONS
            .iter()
            .filter_map(|d| d.action.seek_secs())
            .collect();
        assert_eq!(secs.len(), 6);
    }

    #[test]
    fn przenaczanie_odbiera_zajety_klawisz() {
        let mut k = Keymap::default();
        k.rebind(
            Action::SkipTrack,
            &[Binding {
                key: Key::Enter,
                mods: Mods::NONE,
                source: Source::Keyboard,
            }],
        );
        assert_eq!(k.resolve(Key::Enter, Mods::NONE), Some(Action::SkipTrack));
        assert_eq!(k.resolve(Key::Enter, Mods::CTRL), None);
        // Pilot nadal ma „Pomiń pauzę”.
        assert_eq!(
            k.resolve(Key::PageDown, Mods::NONE),
            Some(Action::SkipPause)
        );
    }

    #[test]
    fn identyfikatory_akcji_unikalne_i_odwracalne() {
        let ids: HashSet<_> = ACTIONS.iter().map(|d| d.action.id()).collect();
        assert_eq!(ids.len(), ACTIONS.len());
        for d in ACTIONS {
            assert_eq!(Action::from_id(d.action.id()), Some(d.action));
        }
        assert_eq!(Action::from_id("nie_ma"), None);
    }

    #[test]
    fn skrot_tekstowo_w_obie_strony() {
        for (key, mods) in [
            (Key::PageDown, Mods::NONE),
            (Key::F5, Mods::SHIFT),
            (Key::Period, Mods::NONE),
            (Key::Z, Mods::CTRL_SHIFT),
            (Key::ArrowLeft, Mods::ALT),
        ] {
            let text = binding_to_text(key, mods);
            assert_eq!(binding_from_text(&text), Some((key, mods)), "{text}");
        }
        assert_eq!(binding_to_text(Key::Z, Mods::CTRL_SHIFT), "Ctrl+Shift+Z");
        assert_eq!(binding_from_text("Ctrl+Nieznany"), None);
    }

    #[test]
    fn klawisze_pilota_zmiana_konflikt_zapis_i_domyslne() {
        let mut k = Keymap::default();
        assert!(k.remote_overrides().is_empty());
        // Konflikt: B ma „Odtwórz”, Enter (klawiatura) ma „Pomiń pauzę”.
        assert_eq!(
            k.conflict(Key::B, Mods::NONE, Action::SkipTrack),
            Some(Action::PlayPause)
        );
        assert_eq!(k.conflict(Key::B, Mods::NONE, Action::PlayPause), None);
        assert_eq!(k.conflict(Key::Q, Mods::NONE, Action::SkipTrack), None);
        // Przypisanie B do „Pomiń ścieżkę”: odebrane „Odtwórz”, klawiatura bez zmian.
        k.set_remote(Action::SkipTrack, &[(Key::B, Mods::NONE)]);
        assert_eq!(k.resolve(Key::B, Mods::NONE), Some(Action::SkipTrack));
        assert_eq!(k.resolve(Key::Enter, Mods::CTRL), Some(Action::SkipTrack));
        assert_eq!(k.resolve(Key::F5, Mods::NONE), Some(Action::PlayPause));
        // Pilot „Pomiń pauzę” wyczyszczony.
        k.set_remote(Action::SkipPause, &[]);
        assert_eq!(k.resolve(Key::PageDown, Mods::NONE), None);
        assert_eq!(k.resolve(Key::Enter, Mods::NONE), Some(Action::SkipPause));
        // Zapis i odczyt dają tę samą mapę.
        let saved = k.remote_overrides();
        assert_eq!(saved.get("skip_track"), Some(&vec!["B".to_owned()]));
        assert_eq!(saved.get("skip_pause"), Some(&Vec::new()));
        let restored = Keymap::with_remote_overrides(&saved);
        for d in ACTIONS {
            assert_eq!(
                restored.bindings_for(d.action),
                k.bindings_for(d.action),
                "{:?}",
                d.action
            );
        }
        // „Przywróć domyślne” = pusta mapa.
        assert!(Keymap::with_remote_overrides(&Default::default())
            .remote_overrides()
            .is_empty());
    }

    #[test]
    fn tooltip_ze_skrotami_i_pilotem() {
        let i18n = I18n::new(Language::En);
        let k = Keymap::default();
        let t = k.tooltip(Action::SkipPause, "Skip pause", &i18n);
        assert!(t.starts_with("Skip pause (Enter"), "{t}");
        assert!(t.contains("PageDown"), "{t}");
        let play = k.shortcut_text(Action::PlayPause, &i18n);
        assert!(play.contains("Space") && play.contains("F5"), "{play}");
        assert_eq!(
            k.shortcut_text(Action::SeekBack10, &i18n),
            "Shift+←".to_owned()
        );
    }

    #[test]
    fn klucze_fluent_akcji_istnieja() {
        for lang in Language::ALL {
            let i18n = I18n::new(lang);
            for d in ACTIONS {
                assert!(i18n.has(d.name_key), "{}: brak {}", lang.code(), d.name_key);
            }
            for key in ["act-pause", "tip-remote", "key-space"] {
                assert!(i18n.has(key), "{}: brak {key}", lang.code());
            }
        }
    }
}
