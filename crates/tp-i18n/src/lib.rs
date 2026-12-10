//! tp-i18n: teksty interfejsu przez Fluent (PLAN.md §7 „Języki”).
//!
//! Pliki `locales/<kod>/main.ftl` są wkompilowane w program. [`I18n`] trzyma pakiet
//! bieżącego języka i angielski jako zapasowy (brakujący klucz → tekst angielski, a gdy
//! i tam go nie ma – sam klucz, żeby błąd był widoczny w UI). Zmiana języka w locie:
//! [`I18n::set_language`].
//!
//! Zasada projektu: każdy klucz istnieje we wszystkich 6 plikach (test
//! `wszystkie_klucze_we_wszystkich_jezykach`).

use std::borrow::Cow;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// Język interfejsu.
///
/// [`Language::default`] to angielski – język zapasowy, gdy nic nie wskazuje
/// obsługiwanego języka (decyzja autora 10.12.2026: program, launcher i instalator).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    Pl,
    #[default]
    En,
    Es,
    It,
    Fr,
    De,
}

impl Language {
    pub const ALL: [Language; 6] = [
        Language::Pl,
        Language::En,
        Language::Es,
        Language::It,
        Language::Fr,
        Language::De,
    ];

    /// Kod języka (`pl`, `en`, …) – też nazwa katalogu w `locales/` i wartość w `session_state`.
    pub fn code(self) -> &'static str {
        match self {
            Language::Pl => "pl",
            Language::En => "en",
            Language::Es => "es",
            Language::It => "it",
            Language::Fr => "fr",
            Language::De => "de",
        }
    }

    /// Język z kodu (`"pl"`, `"PL"`, `"pl-PL"`); nieznany → `None`.
    pub fn from_code(code: &str) -> Option<Self> {
        let base = code.split(['-', '_']).next().unwrap_or("");
        Self::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(base))
    }

    /// Język z identyfikatora LANGID Windows (`GetUserDefaultUILanguage`); liczy się
    /// tylko język główny (dolne 10 bitów), więc `de-AT` = niemiecki. Nieobsługiwany
    /// (np. `ja-JP`) → `None`; wtedy wołający bierze [`Language::default`].
    pub fn from_windows_langid(langid: u16) -> Option<Self> {
        match langid & 0x3FF {
            0x15 => Some(Language::Pl),
            0x09 => Some(Language::En),
            0x0A => Some(Language::Es),
            0x10 => Some(Language::It),
            0x0C => Some(Language::Fr),
            0x07 => Some(Language::De),
            _ => None,
        }
    }

    /// Nazwa języka w nim samym (endonim) – taka sama w każdym języku UI, dlatego
    /// nie przez Fluent (jak w instalatorze i w większości programów).
    pub fn native_name(self) -> &'static str {
        match self {
            Language::Pl => "Polski",
            Language::En => "English",
            Language::Es => "Español",
            Language::It => "Italiano",
            Language::Fr => "Français",
            Language::De => "Deutsch",
        }
    }

    /// Separator dziesiętny liczb pokazywanych w UI.
    pub fn decimal_separator(self) -> char {
        match self {
            Language::En => '.',
            _ => ',',
        }
    }

    fn source(self) -> &'static str {
        match self {
            Language::Pl => include_str!("../locales/pl/main.ftl"),
            Language::En => include_str!("../locales/en/main.ftl"),
            Language::Es => include_str!("../locales/es/main.ftl"),
            Language::It => include_str!("../locales/it/main.ftl"),
            Language::Fr => include_str!("../locales/fr/main.ftl"),
            Language::De => include_str!("../locales/de/main.ftl"),
        }
    }
}

type Bundle = FluentBundle<FluentResource>;

fn bundle_for(lang: Language) -> Bundle {
    let id: LanguageIdentifier = lang.code().parse().expect("poprawny kod języka");
    let mut bundle = Bundle::new(vec![id]);
    // Bez znaków izolujących Unicode (U+2068/U+2069) – egui pokazałby je jako kwadraty.
    bundle.set_use_isolating(false);
    let resource = match FluentResource::try_new(lang.source().to_owned()) {
        Ok(r) => r,
        // Błędne wpisy są pomijane, poprawne zostają (test pilnuje, żeby błędów nie było).
        Err((r, _)) => r,
    };
    let _ = bundle.add_resource(resource);
    bundle
}

/// Teksty interfejsu w bieżącym języku.
pub struct I18n {
    language: Language,
    bundle: Bundle,
    fallback: Bundle,
}

impl I18n {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            bundle: bundle_for(language),
            fallback: bundle_for(Language::En),
        }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// Zmienia język (natychmiast, bez restartu).
    pub fn set_language(&mut self, language: Language) {
        if language != self.language {
            self.language = language;
            self.bundle = bundle_for(language);
        }
    }

    /// Tekst dla klucza bez argumentów.
    pub fn tr(&self, key: &str) -> String {
        self.format(key, None)
    }

    /// Tekst dla klucza z argumentami, np. `tr_args("wf-seconds", &[("value", "4,2".into())])`.
    pub fn tr_args(&self, key: &str, args: &[(&str, FluentValue<'_>)]) -> String {
        let mut fa = FluentArgs::new();
        for (name, value) in args {
            fa.set(*name, value.clone());
        }
        self.format(key, Some(&fa))
    }

    /// Czy klucz istnieje w bieżącym języku.
    pub fn has(&self, key: &str) -> bool {
        self.bundle.has_message(key)
    }

    fn format(&self, key: &str, args: Option<&FluentArgs>) -> String {
        for bundle in [&self.bundle, &self.fallback] {
            if let Some(pattern) = bundle.get_message(key).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                let text: Cow<'_, str> = bundle.format_pattern(pattern, args, &mut errors);
                return text.into_owned();
            }
        }
        key.to_owned()
    }
}

/// Klucze wiadomości w pliku `.ftl` danego języka (do testów spójności).
pub fn message_keys(language: Language) -> Vec<String> {
    let resource = match FluentResource::try_new(language.source().to_owned()) {
        Ok(r) => r,
        Err((r, _)) => r,
    };
    resource
        .entries()
        .filter_map(|e| match e {
            fluent_syntax::ast::Entry::Message(m) => Some(m.id.name.to_owned()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn formy_liczby_mnogiej() {
        let pl = I18n::new(Language::Pl);
        let f = |i: &I18n, n: i64| {
            i.tr_args("pnl-imported", &[("name", "X".into()), ("count", n.into())])
        };
        assert!(f(&pl, 1).contains("1 plik)"));
        assert!(f(&pl, 2).contains("2 pliki)"));
        assert!(f(&pl, 5).contains("5 plików)"));
        assert!(f(&pl, 22).contains("22 pliki)"));
        let de = I18n::new(Language::De);
        assert!(f(&de, 1).contains("1 Datei)"));
        assert!(f(&de, 2).contains("2 Dateien)"));
    }

    #[test]
    fn wszystkie_pliki_parsuja_sie_bez_bledow() {
        for lang in Language::ALL {
            let res = FluentResource::try_new(lang.source().to_owned());
            assert!(res.is_ok(), "błąd składni w {}/main.ftl", lang.code());
        }
    }

    #[test]
    fn wszystkie_klucze_we_wszystkich_jezykach() {
        let reference: BTreeSet<String> = message_keys(Language::En).into_iter().collect();
        assert!(!reference.is_empty());
        for lang in Language::ALL {
            let keys: Vec<String> = message_keys(lang);
            let set: BTreeSet<String> = keys.iter().cloned().collect();
            assert_eq!(set.len(), keys.len(), "powtórzony klucz w {}", lang.code());
            let missing: Vec<_> = reference.difference(&set).collect();
            let extra: Vec<_> = set.difference(&reference).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "{}: brak {missing:?}, nadmiar {extra:?}",
                lang.code()
            );
        }
    }

    #[test]
    fn argumenty_bez_znakow_izolujacych() {
        let i18n = I18n::new(Language::Pl);
        let s = i18n.tr_args("wf-seconds", &[("value", "4,2".into())]);
        assert_eq!(s, "4,2 s");
        assert!(!s.contains('\u{2068}'));
    }

    #[test]
    fn brakujacy_klucz_zwraca_klucz() {
        let i18n = I18n::new(Language::De);
        assert_eq!(i18n.tr("nie-ma-takiego-klucza"), "nie-ma-takiego-klucza");
    }

    #[test]
    fn kody_jezykow() {
        assert_eq!(Language::from_code("pl-PL"), Some(Language::Pl));
        assert_eq!(Language::from_code("EN"), Some(Language::En));
        assert_eq!(Language::from_code("xx"), None);
        assert_eq!(Language::En.decimal_separator(), '.');
        assert_eq!(Language::De.decimal_separator(), ',');
    }

    #[test]
    fn domyslny_jezyk_to_angielski() {
        assert_eq!(Language::default(), Language::En);
    }

    #[test]
    fn langid_windows() {
        assert_eq!(Language::from_windows_langid(0x0415), Some(Language::Pl));
        assert_eq!(Language::from_windows_langid(0x0409), Some(Language::En));
        assert_eq!(Language::from_windows_langid(0x0809), Some(Language::En));
        assert_eq!(Language::from_windows_langid(0x0C0A), Some(Language::Es));
        assert_eq!(Language::from_windows_langid(0x0410), Some(Language::It));
        assert_eq!(Language::from_windows_langid(0x040C), Some(Language::Fr));
        assert_eq!(Language::from_windows_langid(0x0C07), Some(Language::De));
        // ja-JP, zh-CN, ru-RU – nieobsługiwane.
        assert_eq!(Language::from_windows_langid(0x0411), None);
        assert_eq!(Language::from_windows_langid(0x0804), None);
        assert_eq!(Language::from_windows_langid(0x0419), None);
    }
}
