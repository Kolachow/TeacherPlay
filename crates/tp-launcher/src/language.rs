//! Język przy pierwszym uruchomieniu (PLAN.md §4.4) – wspólny dla programu
//! (`tp_app::initial_language`, z sesją) i launchera (bez sesji: okna błędów).
//!
//! Gdy `session.ui.language` nie jest ustawiony (albo ma nieznany kod), kolejność
//! źródeł jest taka:
//! 1. wartość `Language` zapisana przez instalator w `HKCU\Software\TeacherPlay`
//!    („Tylko dla mnie”),
//! 2. ta sama wartość w `HKLM\Software\TeacherPlay` („Dla wszystkich”),
//! 3. język interfejsu Windows, jeśli program go obsługuje,
//! 4. [`Language::default`], czyli angielski – tak jak launcher i instalator przy
//!    nieobsługiwanym języku systemu (decyzja autora 10.12.2026).
//!
//! Kroki 2–4 nie potrzebują bazy, więc program ustala z nich język
//! ([`resolve_without_session`]) jeszcze przed otwarciem bazy – w nim są komunikaty
//! błędów startu (baza zajęta, nowszy schemat…). Po wczytaniu sesji
//! [`InitialLanguage::with_session`] daje pierwszeństwo językowi z sesji.
//!
//! Program rejestr **tylko czyta** (§4.5: wpisy usuwa deinstalator). Język z instalatora
//! trafia do sesji, więc od następnego startu decyduje już `session_state`; język
//! systemu nie jest zapisywany – program podąża za Windows, dopóki użytkownik nie
//! wybierze języka w Ustawieniach.
//!
//! Logika jest oddzielona od rejestru cechą [`LanguageSource`] (testy jej nie dotykają
//! rejestru); [`SystemSource`] to prawdziwe źródło.

use tp_i18n::Language;

/// Gałąź rejestru, w której instalator zapisał wybrany język.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallScope {
    /// `HKCU` – instalacja „Tylko dla mnie”.
    CurrentUser,
    /// `HKLM` – instalacja „Dla wszystkich użytkowników”.
    AllUsers,
}

/// Skąd pochodzi wybrany język.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Zapisany w sesji (wybór użytkownika albo wcześniejszy odczyt z instalatora).
    Session,
    /// Wartość `Language` z rejestru, zapisana przez instalator.
    Installer(InstallScope),
    /// Język interfejsu Windows.
    System,
    /// [`Language::default`] (angielski).
    Default,
}

/// Wynik wyboru języka na starcie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InitialLanguage {
    pub language: Language,
    pub origin: Origin,
}

impl InitialLanguage {
    /// Kod do zapisania w `session.ui.language` – tylko dla języka z instalatora
    /// (ustawienie początkowe); język systemu i domyślny nie są utrwalane.
    pub fn code_to_store(&self) -> Option<&'static str> {
        matches!(self.origin, Origin::Installer(_)).then(|| self.language.code())
    }

    /// Język z sesji, jeśli ma znany kod; w przeciwnym razie `self` (wynik
    /// [`resolve_without_session`]).
    pub fn with_session(self, session_language: Option<&str>) -> Self {
        match session_language.and_then(Language::from_code) {
            Some(language) => Self {
                language,
                origin: Origin::Session,
            },
            None => self,
        }
    }
}

/// Źródła języka poza sesją (wstrzykiwane, żeby testy nie czytały rejestru).
pub trait LanguageSource {
    /// Surowa wartość `Language` z `Software\TeacherPlay` w danej gałęzi.
    fn installer_value(&self, scope: InstallScope) -> Option<String>;
    /// Język interfejsu Windows, jeśli program go obsługuje.
    fn system_language(&self) -> Option<Language>;
}

/// Język z wartości zapisanej przez instalator.
///
/// Instalator zapisuje kody programu (`pl`, `en`, …; nazwy w `[Languages]` w
/// `installer\TeacherPlay.iss`). Na wszelki wypadek przyjmowane są też kody z regionem
/// (`pl-PL`) i angielskie nazwy plików `.isl` Inno (`Polish`, `English`, …).
pub fn installer_language(value: &str) -> Option<Language> {
    let value = value.trim().trim_matches('\0').trim();
    if value.is_empty() {
        return None;
    }
    Language::from_code(value).or_else(|| {
        let lang = match value.to_ascii_lowercase().as_str() {
            "polish" => Language::Pl,
            "english" => Language::En,
            "spanish" => Language::Es,
            "italian" => Language::It,
            "french" => Language::Fr,
            "german" => Language::De,
            _ => return None,
        };
        Some(lang)
    })
}

/// Wybór języka na starcie: sesja → HKCU → HKLM → język systemu → angielski.
/// Przy znanym języku w sesji rejestr nie jest czytany.
pub fn resolve(session_language: Option<&str>, source: &impl LanguageSource) -> InitialLanguage {
    match session_language.and_then(Language::from_code) {
        Some(language) => InitialLanguage {
            language,
            origin: Origin::Session,
        },
        None => resolve_without_session(source),
    }
}

/// Wybór języka bez sesji (np. przed otwarciem bazy): HKCU → HKLM → język systemu →
/// angielski.
pub fn resolve_without_session(source: &impl LanguageSource) -> InitialLanguage {
    for scope in [InstallScope::CurrentUser, InstallScope::AllUsers] {
        if let Some(language) = source
            .installer_value(scope)
            .as_deref()
            .and_then(installer_language)
        {
            return InitialLanguage {
                language,
                origin: Origin::Installer(scope),
            };
        }
    }
    match source.system_language() {
        Some(language) => InitialLanguage {
            language,
            origin: Origin::System,
        },
        None => InitialLanguage {
            language: Language::default(),
            origin: Origin::Default,
        },
    }
}

/// Prawdziwe źródło: rejestr (tylko odczyt) i język interfejsu Windows.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemSource;

#[cfg(windows)]
impl LanguageSource for SystemSource {
    fn installer_value(&self, scope: InstallScope) -> Option<String> {
        // Kody mają kilka znaków; dłuższa wartość i tak nie byłaby znanym językiem.
        registry_value(scope, "Language", 64)
    }

    fn system_language(&self) -> Option<Language> {
        // SAFETY: funkcja bez argumentów, zwraca LANGID.
        let langid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        Language::from_windows_langid(langid)
    }
}

/// Wartość tekstowa `name` z `HKCU|HKLM\Software\TeacherPlay` (zapis instalatora),
/// najwyżej `max_chars` znaków (dłuższa = brak). Tylko odczyt, 64-bitowy widok rejestru
/// jak w instalatorze. Używane też przez [`crate::client`] (`InstallDir`).
#[cfg(windows)]
pub fn registry_value(scope: InstallScope, name: &str, max_chars: usize) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
    };

    let root = match scope {
        InstallScope::CurrentUser => HKEY_CURRENT_USER,
        InstallScope::AllUsers => HKEY_LOCAL_MACHINE,
    };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (subkey, name) = (wide(r"Software\TeacherPlay"), wide(name));
    let mut buf = vec![0u16; max_chars.clamp(2, 32 * 1024) + 1];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: nazwy zakończone zerem żyją do końca wywołania; `buf` ma `size` bajtów;
    // RRF_RT_REG_SZ gwarantuje tekst zakończony zerem (za długi = ERROR_MORE_DATA).
    // Funkcja tylko czyta (otwiera klucz z KEY_QUERY_VALUE).
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let text = &buf[..len];
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16(&text[..end]).ok()
}

#[cfg(not(windows))]
pub fn registry_value(_scope: InstallScope, _name: &str, _max_chars: usize) -> Option<String> {
    None
}

#[cfg(not(windows))]
impl LanguageSource for SystemSource {
    fn installer_value(&self, _scope: InstallScope) -> Option<String> {
        None
    }

    fn system_language(&self) -> Option<Language> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Atrapa źródła; zapamiętuje kolejność zapytań.
    #[derive(Default)]
    struct Fake {
        hkcu: Option<&'static str>,
        hklm: Option<&'static str>,
        system: Option<Language>,
        asked: RefCell<Vec<InstallScope>>,
    }

    impl LanguageSource for Fake {
        fn installer_value(&self, scope: InstallScope) -> Option<String> {
            self.asked.borrow_mut().push(scope);
            match scope {
                InstallScope::CurrentUser => self.hkcu,
                InstallScope::AllUsers => self.hklm,
            }
            .map(str::to_owned)
        }

        fn system_language(&self) -> Option<Language> {
            self.system
        }
    }

    #[test]
    fn sesja_ma_pierwszenstwo_i_nie_czyta_rejestru() {
        let src = Fake {
            hkcu: Some("de"),
            hklm: Some("fr"),
            system: Some(Language::It),
            ..Fake::default()
        };
        let got = resolve(Some("es"), &src);
        assert_eq!(got.language, Language::Es);
        assert_eq!(got.origin, Origin::Session);
        assert_eq!(got.code_to_store(), None);
        assert!(src.asked.borrow().is_empty());
    }

    #[test]
    fn najpierw_hkcu_potem_hklm() {
        let src = Fake {
            hkcu: Some("de"),
            hklm: Some("fr"),
            ..Fake::default()
        };
        let got = resolve(None, &src);
        assert_eq!(got.language, Language::De);
        assert_eq!(got.origin, Origin::Installer(InstallScope::CurrentUser));
        assert_eq!(got.code_to_store(), Some("de"));
        assert_eq!(*src.asked.borrow(), [InstallScope::CurrentUser]);

        let src = Fake {
            hklm: Some("fr"),
            system: Some(Language::It),
            ..Fake::default()
        };
        let got = resolve(None, &src);
        assert_eq!(got.language, Language::Fr);
        assert_eq!(got.origin, Origin::Installer(InstallScope::AllUsers));
        assert_eq!(got.code_to_store(), Some("fr"));
        assert_eq!(
            *src.asked.borrow(),
            [InstallScope::CurrentUser, InstallScope::AllUsers]
        );
    }

    #[test]
    fn nieznana_wartosc_hkcu_przechodzi_do_hklm() {
        let src = Fake {
            hkcu: Some("ja"),
            hklm: Some("it"),
            ..Fake::default()
        };
        assert_eq!(resolve(None, &src).language, Language::It);
    }

    #[test]
    fn nieznany_kod_w_sesji_jak_brak() {
        let src = Fake {
            hkcu: Some("en"),
            ..Fake::default()
        };
        let got = resolve(Some("xx"), &src);
        assert_eq!(got.language, Language::En);
        assert_eq!(got.origin, Origin::Installer(InstallScope::CurrentUser));
    }

    #[test]
    fn bez_instalatora_jezyk_systemu_bez_zapisu() {
        let src = Fake {
            hkcu: Some(""),
            hklm: Some("klingon"),
            system: Some(Language::Fr),
            ..Fake::default()
        };
        let got = resolve(None, &src);
        assert_eq!(got.language, Language::Fr);
        assert_eq!(got.origin, Origin::System);
        assert_eq!(got.code_to_store(), None);
    }

    #[test]
    fn bez_zadnego_zrodla_angielski() {
        let got = resolve(None, &Fake::default());
        assert_eq!(got.language, Language::En);
        assert_eq!(got.origin, Origin::Default);
        assert_eq!(got.code_to_store(), None);
        assert_eq!(resolve_without_session(&Fake::default()), got);
    }

    #[test]
    fn nieobslugiwany_jezyk_windows_daje_angielski() {
        // ja-JP: SystemSource zwraca wtedy None (Language::from_windows_langid).
        let src = Fake {
            system: Language::from_windows_langid(0x0411),
            ..Fake::default()
        };
        let got = resolve(None, &src);
        assert_eq!(got.language, Language::En);
        assert_eq!(got.origin, Origin::Default);

        // Nieznane wartości instalatora też nie zmieniają wyniku.
        let src = Fake {
            hkcu: Some("ja"),
            hklm: Some("ja-JP"),
            system: Language::from_windows_langid(0x0411),
            ..Fake::default()
        };
        assert_eq!(resolve(None, &src).language, Language::En);
    }

    #[test]
    fn jezyk_przed_baza_potem_sesja() {
        let src = Fake {
            hklm: Some("de"),
            system: Some(Language::Fr),
            ..Fake::default()
        };
        let before = resolve_without_session(&src);
        assert_eq!(before.language, Language::De);
        assert_eq!(before.origin, Origin::Installer(InstallScope::AllUsers));

        // Znany język w sesji wygrywa, bez ponownego czytania rejestru.
        let asked = src.asked.borrow().len();
        let after = before.with_session(Some("it"));
        assert_eq!(after.language, Language::It);
        assert_eq!(after.origin, Origin::Session);
        assert_eq!(after.code_to_store(), None);
        assert_eq!(src.asked.borrow().len(), asked);

        // Brak albo nieznany kod w sesji – zostaje język sprzed otwarcia bazy.
        assert_eq!(before.with_session(None), before);
        assert_eq!(before.with_session(Some("xx")), before);
        assert_eq!(before.with_session(Some("xx")).code_to_store(), Some("de"));
    }

    /// Ścieżka launchera (bez sesji): HKCU → HKLM → Windows → EN.
    #[test]
    fn launcher_bez_sesji_pelna_kolejnosc() {
        let full = Fake {
            hkcu: Some("es"),
            hklm: Some("de"),
            system: Some(Language::Fr),
            ..Fake::default()
        };
        assert_eq!(resolve_without_session(&full).language, Language::Es);
        let no_hkcu = Fake {
            hklm: Some("de"),
            system: Some(Language::Fr),
            ..Fake::default()
        };
        assert_eq!(resolve_without_session(&no_hkcu).language, Language::De);
        let only_windows = Fake {
            system: Some(Language::Fr),
            ..Fake::default()
        };
        assert_eq!(
            resolve_without_session(&only_windows).language,
            Language::Fr
        );
        let japanese = Fake {
            system: Language::from_windows_langid(0x0411),
            ..Fake::default()
        };
        assert_eq!(resolve_without_session(&japanese).language, Language::En);
    }

    #[test]
    fn mapowanie_wartosci_instalatora() {
        for lang in Language::ALL {
            assert_eq!(installer_language(lang.code()), Some(lang));
            assert_eq!(installer_language(&lang.code().to_uppercase()), Some(lang));
        }
        assert_eq!(installer_language(" pl\0"), Some(Language::Pl));
        assert_eq!(installer_language("de-AT"), Some(Language::De));
        assert_eq!(installer_language("Polish"), Some(Language::Pl));
        assert_eq!(installer_language("english"), Some(Language::En));
        assert_eq!(installer_language("German"), Some(Language::De));
        assert_eq!(installer_language(""), None);
        assert_eq!(installer_language("ja"), None);
        assert_eq!(installer_language("default"), None);
    }
}
