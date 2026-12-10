//! Spójność tekstów UI (PLAN.md §7 „Języki”): każdy klucz Fluent użyty w kodzie `tp-app`
//! istnieje we wszystkich 6 plikach .ftl, a pliki mają identyczny zestaw kluczy.
//!
//! Klucz w kodzie = literał w stylu `"abc-def"` (małe litery, cyfry, myślniki). Literały
//! zaczynające się od `tp-` to identyfikatory egui (nie teksty) i są pomijane. Klucze
//! składane w locie (`history-<rodzaj>`) sprawdzamy przez [`history_key`].

use std::collections::BTreeSet;
use std::path::Path;

use tp_app::controls::state::history_key;
use tp_i18n::{message_keys, Language};
use tp_store::command::CommandKind;

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("katalog src") {
        let path = entry.expect("wpis").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn is_key(s: &str) -> bool {
    let mut parts = s.split('-');
    let first = parts.next().unwrap_or("");
    s.contains('-')
        && first.starts_with(|c: char| c.is_ascii_lowercase())
        && s.split('-').all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// Literały w cudzysłowach z kodu (bez części testowych `#[cfg(test)] mod tests`).
fn key_literals(src: &str) -> Vec<String> {
    let code = src.split("#[cfg(test)]").next().unwrap_or(src);
    let mut out = Vec::new();
    let mut rest = code;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        let lit = &after[..end];
        if is_key(lit) && !lit.starts_with("tp-") {
            out.push(lit.to_owned());
        }
        rest = &after[end + 1..];
    }
    out
}

#[test]
fn kazdy_klucz_z_kodu_istnieje_we_wszystkich_plikach() {
    let mut files = Vec::new();
    rust_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut used = BTreeSet::new();
    for f in &files {
        let src = std::fs::read_to_string(f).expect("plik źródłowy");
        used.extend(key_literals(&src));
    }
    used.extend(CommandKind::ALL.into_iter().map(history_key));
    assert!(
        used.len() > 50,
        "za mało kluczy – skaner nie działa? {used:?}"
    );
    for lang in Language::ALL {
        let keys: BTreeSet<String> = message_keys(lang).into_iter().collect();
        let missing: Vec<_> = used.difference(&keys).collect();
        assert!(
            missing.is_empty(),
            "{}: brak kluczy {missing:?}",
            lang.code()
        );
    }
}

#[test]
fn pliki_ftl_maja_identyczne_klucze() {
    let reference: BTreeSet<String> = message_keys(Language::Pl).into_iter().collect();
    for lang in Language::ALL {
        let keys: BTreeSet<String> = message_keys(lang).into_iter().collect();
        assert_eq!(keys, reference, "{} różni się od pl", lang.code());
    }
}
