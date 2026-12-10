//! Pokrycie glifów czcionki systemowej (D8): każdy znak z 6 plików .ftl, z nazw języków
//! i z literałów tekstowych kodu `tp-app` ma glif w czcionce, którą program wczytuje
//! z Windows (Segoe UI), w obu rodzinach egui (proporcjonalnej i „monospace”).
//! Znak bez glifu egui narysowałby jako prostokąt.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eframe::egui::{epaint::text::Fonts, FontFamily, FontId};
use tp_app::fonts;
use tp_i18n::Language;

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("katalog src") {
        let path = entry.expect("wpis").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Znaki z treści plików .ftl (bez komentarzy `#`).
fn ftl_chars(out: &mut BTreeSet<char>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tp-i18n/locales");
    for lang in Language::ALL {
        let path = root.join(lang.code()).join("main.ftl");
        let text = std::fs::read_to_string(&path).expect("plik .ftl");
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            out.extend(line.chars());
        }
        out.extend(lang.native_name().chars());
    }
}

/// Znaki spoza ASCII z literałów `"…"` w kodzie tp-app (poza testami i komentarzami),
/// np. „▼” przy nazwie playlisty, strzałki skrótów, „×” tempa.
fn code_chars(out: &mut BTreeSet<char>) {
    let mut files = Vec::new();
    rust_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    for file in files {
        let src = std::fs::read_to_string(&file).unwrap();
        let code = src.split("#[cfg(test)]").next().unwrap_or(&src);
        for line in code.lines() {
            let line = line.split("//").next().unwrap_or("");
            for (i, part) in line.split('"').enumerate() {
                if i % 2 == 1 {
                    out.extend(part.chars().filter(|c| !c.is_ascii()));
                }
            }
        }
    }
}

#[test]
fn wszystkie_znaki_ui_maja_glif_w_czcionce_systemowej() {
    let setup = fonts::find_system_font();
    let font = setup.font.expect("czcionka systemowa");
    assert_eq!(
        font.path.file_name().unwrap(),
        "segoeui.ttf",
        "{:?}",
        setup.log
    );
    // Jak w programie: czcionka główna + Segoe UI Symbol na żądanie (np. „☰”).
    let symbols = fonts::SystemFallback::new(fonts::system_fonts_dir().as_deref());
    let mut fonts = Fonts::new(Default::default(), fonts::definitions(Some(&font)))
        .with_font_providers(vec![std::sync::Arc::new(symbols)]);

    let mut chars = BTreeSet::new();
    ftl_chars(&mut chars);
    code_chars(&mut chars);
    chars.extend(fonts::REQUIRED.chars());
    chars.retain(|c| !c.is_control() && !c.is_whitespace());
    assert!(chars.len() > 100, "za mało znaków: {}", chars.len());

    // Segoe UI Symbol (2,5 MB) jest wczytywana tylko dla „☰” (opis układu „Lekcja”).
    let mut primary = Fonts::new(Default::default(), fonts::definitions(Some(&font)));
    let id = FontId::proportional(14.0);
    let need_symbol: String = chars
        .iter()
        .filter(|&&c| !primary.has_glyph(&id, c))
        .collect();
    assert_eq!(need_symbol, "☰");

    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let id = FontId::new(14.0, family.clone());
        let missing: Vec<String> = chars
            .iter()
            .filter(|&&c| !fonts.has_glyph(&id, c))
            .map(|c| format!("{c} U+{:04X}", *c as u32))
            .collect();
        assert!(missing.is_empty(), "{family:?}: brak glifów {missing:?}");
    }
}

/// Teksty UI nie zawierają emoji (ikony są SVG; Segoe UI nie ma emoji).
#[test]
fn brak_emoji_w_tekstach() {
    let mut chars = BTreeSet::new();
    ftl_chars(&mut chars);
    code_chars(&mut chars);
    let emoji: Vec<char> = chars
        .into_iter()
        // Bez U+2630 „☰” (symbol menu z Segoe UI Symbol, nie emoji).
        .filter(
            |&c| matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x262F | 0x2631..=0x27BF | 0xFE0F),
        )
        .collect();
    assert!(emoji.is_empty(), "emoji w tekstach: {emoji:?}");
}

/// Nazwy plików z pismem chińskim, japońskim i koreańskim mają glify z czcionek
/// zapasowych Windows; wczytywany jest tylko plik potrzebny dla danego pisma (duże
/// `.ttc` nie trafiają do pamięci bez potrzeby).
#[test]
fn nazwy_plikow_cjk_z_czcionek_zapasowych() {
    let font = fonts::find_system_font().font.expect("czcionka systemowa");
    let dir = fonts::system_fonts_dir().expect("katalog czcionek");
    let cases = [
        ("中文歌曲 第一课.mp3", "msyh.ttc"),
        ("ひらがな カタカナ.mp3", "YuGothM.ttc"),
        ("한국어 노래.mp3", "malgun.ttf"),
    ];
    for (text, file) in cases {
        let index = fonts::FALLBACKS
            .iter()
            .position(|(_, f)| *f == file)
            .unwrap();
        if !dir.join(file).is_file() {
            eprintln!("pominięte: brak {file} w {}", dir.display());
            continue;
        }
        let provider = std::sync::Arc::new(fonts::SystemFallback::new(Some(&dir)));
        let mut f = Fonts::new(Default::default(), fonts::definitions(Some(&font)))
            .with_font_providers(vec![provider.clone()]);
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let id = FontId::new(14.0, family);
            for c in text.chars().filter(|c| !c.is_whitespace()) {
                assert!(f.has_glyph(&id, c), "{text}: brak glifu {c}");
            }
        }
        for (i, (_, name)) in fonts::FALLBACKS.iter().enumerate() {
            assert_eq!(provider.is_loaded(i), i == index, "{text}: {name}");
        }
    }
}

/// Brak plików czcionek zapasowych: znak CJK bez glifu (prostokąt), bez błędu i paniki.
#[test]
fn brak_czcionek_cjk_bez_bledu() {
    let font = fonts::find_system_font().font.expect("czcionka systemowa");
    let empty = tempfile::tempdir().unwrap();
    let provider = std::sync::Arc::new(fonts::SystemFallback::new(Some(empty.path())));
    let mut f = Fonts::new(Default::default(), fonts::definitions(Some(&font)))
        .with_font_providers(vec![provider.clone()]);
    let id = FontId::proportional(14.0);
    for c in ['中', 'ひ', '한', '☰'] {
        assert!(!f.has_glyph(&id, c));
    }
    let _ = f.with_pixels_per_point(1.0).layout_no_wrap(
        "中文 ひ 한".into(),
        id,
        eframe::egui::Color32::WHITE,
    );
    assert!((0..fonts::FALLBACKS.len()).all(|i| !provider.is_loaded(i)));
}
