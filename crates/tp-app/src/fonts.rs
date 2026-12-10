//! Czcionki interfejsu z systemu Windows (decyzja autora D8, 10.12.2026).
//!
//! Program nie zawiera żadnych czcionek (cecha `default_fonts` egui wyłączona). Przy
//! starcie wczytywana jest Segoe UI z katalogu czcionek Windows (ścieżka z
//! `SHGetKnownFolderPath(FOLDERID_Fonts)`), a gdy się nie da – kolejne czcionki
//! systemowe z [`CANDIDATES`]. Plik jest sprawdzany przed przekazaniem do egui (egui
//! panikuje na uszkodzonym pliku czcionki). Brak jakiejkolwiek czcionki nie kończy
//! programu: egui rysuje wtedy prostokąty zamiast liter, a przyczyna trafia do logu.
//!
//! Rodzina `Monospace` używa tej samej czcionki: UI potrzebuje jej tylko do czasu
//! i tempa (stała szerokość cyfr), a cyfry Segoe UI i Arial mają jednakową szerokość.
//! Emoji nie są potrzebne – ikony przycisków to SVG (`controls::icons`).
//!
//! Znaki spoza czcionki głównej (np. „☰” w opisie układu „Lekcja”, symbole i pismo
//! chińskie, japońskie, koreańskie w nazwach plików) dostarcza na żądanie
//! [`SystemFallback`]: Segoe UI Symbol, Microsoft YaHei, Yu Gothic, Malgun Gothic z tego
//! samego katalogu, każda wczytywana dopiero przy pierwszym znaku, którego potrzebuje.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use eframe::egui::epaint::text::{
    FallbackRequest, FontInsert, FontPriority, FontProvider, InsertFontFamily,
};
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// Nazwa czcionki w [`FontDefinitions`] (jedna dla obu rodzin).
pub const FONT_KEY: &str = "SystemUI";

/// Pliki w katalogu czcionek Windows, w kolejności wyboru: Segoe UI (Windows 10/11),
/// potem Arial i Tahoma (obie od lat w każdym Windows, z pełną łaciną).
pub const CANDIDATES: &[&str] = &["segoeui.ttf", "arial.ttf", "tahoma.ttf"];

/// Znaki, które czcionka musi mieć, żeby została wybrana: litery PL, ES, IT, FR, DE
/// i typografia używana w tekstach programu (cudzysłowy, półpauza, wielokropek, ×, ±,
/// strzałki ze skrótów klawiszowych, minus, „▼” przy nazwie playlisty – Segoe UI nie ma „▾”).
pub const REQUIRED: &str = "AZaz09ĄĆĘŁŃÓŚŹŻąćęłńóśźż ÁÉÍÑÓÚÜáéíñóúü¿¡ ÀÈÉÌÒÙàèéìòù \
     ÂÆÇÊËÎÏÔŒÙÛŸâæçêëîïôœûÿ«» ÄÖÜäöüß „“”‘’ –—… ×±−· ←→↑↓ ▼";

/// Czcionka zastępcza dla znaków spoza czcionki głównej (symbole).
pub const SYMBOL_FONT: &str = "seguisym.ttf";

/// Wczytana czcionka systemowa.
#[derive(Clone)]
pub struct LoadedFont {
    pub path: PathBuf,
    pub data: Arc<Vec<u8>>,
    /// Znaki z [`REQUIRED`], których czcionka nie ma (puste dla wybranej normalnie).
    pub missing: String,
}

/// Wynik inicjalizacji czcionek: wybrana czcionka i wpisy do logu (tylko przy
/// odstępstwie od normalnego startu – Segoe UI wczytana bez problemów nie loguje nic).
pub struct FontSetup {
    pub font: Option<LoadedFont>,
    pub log: Vec<String>,
}

/// Katalog czcionek Windows z `SHGetKnownFolderPath(FOLDERID_Fonts)`.
#[cfg(windows)]
pub fn system_fonts_dir() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Fonts, SHGetKnownFolderPath};
    let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: wskaźnik wyjściowy jest ważny; bufor zwolniony przez CoTaskMemFree także
    // przy błędzie (dokumentacja: wtedy NULL, a CoTaskMemFree(NULL) nic nie robi).
    let path = unsafe {
        let hr = SHGetKnownFolderPath(&FOLDERID_Fonts, 0, std::ptr::null_mut(), &mut raw);
        let path = (hr >= 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
                raw, len,
            )))
        });
        CoTaskMemFree(raw as *const _);
        path
    };
    path.filter(|p| p.is_absolute())
}

#[cfg(not(windows))]
pub fn system_fonts_dir() -> Option<PathBuf> {
    None
}

/// Sprawdza plik czcionki: musi dać się odczytać przez skrifa (tę samą bibliotekę,
/// której używa egui) i mieć zarys liter. Zwraca znaki z [`REQUIRED`], których brakuje.
pub fn check_font(data: &[u8]) -> Result<String, String> {
    use skrifa::MetadataProvider;
    // Indeks 0: zwykły plik `.ttf` albo pierwsza twarz kolekcji `.ttc`.
    let font =
        skrifa::FontRef::from_index(data, 0).map_err(|e| format!("nieczytelny plik: {e}"))?;
    let charmap = font.charmap();
    let Some(glyph) = charmap.map('a') else {
        return Err("brak tablicy znaków (cmap) dla liter".into());
    };
    if font.outline_glyphs().get(glyph).is_none() {
        return Err("brak zarysu liter".into());
    }
    Ok(REQUIRED
        .chars()
        .filter(|c| !c.is_whitespace() && charmap.map(*c).is_none())
        .collect())
}

/// Wybiera czcionkę z katalogu `dir`: pierwszą z [`CANDIDATES`], która ma wszystkie
/// znaki z [`REQUIRED`]; gdy żadna nie ma wszystkich – pierwszą poprawną. Każde
/// odstępstwo (brak pliku, błąd, braki znaków) dopisuje wpis do `log`.
pub fn choose_font(dir: &Path, candidates: &[&str], log: &mut Vec<String>) -> Option<LoadedFont> {
    let mut partial: Option<LoadedFont> = None;
    for name in candidates {
        let path = dir.join(name);
        let data = match std::fs::read(&path) {
            Ok(data) => data,
            Err(e) => {
                log.push(format!(
                    "czcionka {}: nie można odczytać ({e})",
                    path.display()
                ));
                continue;
            }
        };
        match check_font(&data) {
            Ok(missing) if missing.is_empty() => {
                return Some(LoadedFont {
                    path,
                    data: Arc::new(data),
                    missing,
                });
            }
            Ok(missing) => {
                log.push(format!(
                    "czcionka {}: brak znaków {missing:?}",
                    path.display()
                ));
                if partial.is_none() {
                    partial = Some(LoadedFont {
                        path,
                        data: Arc::new(data),
                        missing,
                    });
                }
            }
            Err(e) => log.push(format!("czcionka {}: {e}", path.display())),
        }
    }
    partial
}

/// Wyszukuje czcionkę w katalogu czcionek Windows ([`choose_font`]).
pub fn find_system_font() -> FontSetup {
    let mut log = Vec::new();
    let font = match system_fonts_dir() {
        Some(dir) => choose_font(&dir, CANDIDATES, &mut log),
        None => {
            log.push("czcionki: nie ustalono katalogu czcionek Windows".into());
            None
        }
    };
    match &font {
        Some(f) if f.path.file_name() != Some(CANDIDATES[0].as_ref()) => log.push(format!(
            "czcionki: Segoe UI niedostępna, używana {}",
            f.path.display()
        )),
        Some(_) => {}
        None => log.push(
            "czcionki: nie wczytano żadnej czcionki systemowej (Segoe UI, Arial, Tahoma) – \
             tekst interfejsu będzie nieczytelny; sprawdź katalog Windows\\Fonts"
                .into(),
        ),
    }
    FontSetup { font, log }
}

/// Definicje czcionek egui: wybrana czcionka w obu rodzinach albo pusta lista (egui
/// rysuje wtedy prostokąty, bez paniki).
pub fn definitions(font: Option<&LoadedFont>) -> FontDefinitions {
    definitions_with(font, None)
}

/// Krój zmienny Windows 11 (makieta A: „Segoe UI Variable z systemu”). Gdy jest, stoi
/// w rodzinach przed [`CANDIDATES`] (brakujące w nim znaki biorą się z Segoe UI), a jego
/// oś `wght` daje półgrube nagłówki ([`crate::style::strong`]). W Windows 10 go nie ma –
/// wtedy bez wpisu w logu zostaje sama Segoe UI.
pub const VARIABLE_FONT: &str = "SegUIVar.ttf";
const VARIABLE_KEY: &str = "SystemUIVariable";

/// Wczytuje [`VARIABLE_FONT`] z katalogu `dir`, jeśli jest poprawny i ma oś `wght`.
pub fn find_variable_font(dir: &Path) -> Option<Arc<Vec<u8>>> {
    use skrifa::MetadataProvider;
    let data = std::fs::read(dir.join(VARIABLE_FONT)).ok()?;
    check_font(&data).ok()?;
    let font = skrifa::FontRef::from_index(&data, 0).ok()?;
    let has_weight = font
        .axes()
        .iter()
        .any(|a| a.tag() == skrifa::Tag::new(b"wght"));
    has_weight.then(|| Arc::new(data))
}

/// Jak [`definitions`], z krojem zmiennym (Segoe UI Variable) przed wybraną czcionką.
pub fn definitions_with(
    font: Option<&LoadedFont>,
    variable: Option<Arc<Vec<u8>>>,
) -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    let Some(font) = font else {
        return defs;
    };
    let mut chain = Vec::new();
    if let Some(data) = variable {
        let blob: egui::epaint::text::Blob = data;
        defs.font_data.insert(
            VARIABLE_KEY.to_owned(),
            Arc::new(FontData::from_blob(blob, 0)),
        );
        chain.push(VARIABLE_KEY.to_owned());
    }
    let blob: egui::epaint::text::Blob = font.data.clone();
    defs.font_data
        .insert(FONT_KEY.to_owned(), Arc::new(FontData::from_blob(blob, 0)));
    chain.push(FONT_KEY.to_owned());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families.insert(family, chain.clone());
    }
    defs
}

/// Czcionki zastępcze z katalogu czcionek Windows: (klucz w egui, plik). Duże pliki CJK
/// (13–20 MB) są czytane dopiero przy pierwszym znaku swojego pisma, którego nie ma
/// czcionka główna; z plików `.ttc` egui używa tylko pierwszej twarzy (indeks 0 –
/// wariant zwykły; tablice glifów są wspólne dla twarzy, więc wycinanie jednej nic
/// nie oszczędza).
pub const FALLBACKS: &[(&str, &str)] = &[
    ("SegoeUISymbol", SYMBOL_FONT),
    // Chiński uproszczony (też kanji i część kany).
    ("MicrosoftYaHei", "msyh.ttc"),
    // Japoński (kana i kanji w formach japońskich).
    ("YuGothic", "YuGothM.ttc"),
    // Koreański (hangul).
    ("MalgunGothic", "malgun.ttf"),
];

const SYMBOL: usize = 0;
const YAHEI: usize = 1;
const YUGOTHIC: usize = 2;
const MALGUN: usize = 3;

/// Kolejność czcionek zastępczych dla znaku według pisma: najpierw czcionka tego pisma,
/// potem pozostałe CJK. Znaki spoza CJK – tylko Segoe UI Symbol (żeby nie czytać
/// dużych plików CJK dla znaku, którego i tak nie mają).
pub fn fallback_order(c: char) -> &'static [usize] {
    match u32::from(c) {
        // Hangul: jamo, zgodne jamo, rozszerzenia, sylaby.
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => {
            &[MALGUN, YAHEI, YUGOTHIC]
        }
        // Hiragana, katakana (z rozszerzeniem i połówkowymi).
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF65..=0xFF9F => &[YUGOTHIC, YAHEI, MALGUN],
        // Znaki i interpunkcja CJK, bopomofo, ideogramy (z rozszerzeniami), formy
        // pełnej szerokości.
        0x2E80..=0x2FDF
        | 0x3000..=0x303F
        | 0x3100..=0x312F
        | 0x3190..=0x31EF
        | 0x3200..=0x9FFF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF
        | 0x20000..=0x3FFFF => &[YAHEI, YUGOTHIC, MALGUN],
        _ => &[SYMBOL],
    }
}

/// Dostawca czcionek zastępczych egui: dla znaku, którego nie ma czcionka główna, podaje
/// pierwszą z [`FALLBACKS`] (w kolejności [`fallback_order`]), która ma ten znak. Każdy
/// plik jest czytany najwyżej raz i dopiero przy pierwszej potrzebie; plik nieobecny
/// albo nieczytelny jest pomijany bez błędu (egui narysuje wtedy prostokąt).
pub struct SystemFallback {
    dir: Option<PathBuf>,
    data: [OnceLock<Option<Arc<Vec<u8>>>>; FALLBACKS.len()],
}

impl SystemFallback {
    pub fn new(fonts_dir: Option<&Path>) -> Self {
        Self {
            dir: fonts_dir.map(Path::to_path_buf),
            data: Default::default(),
        }
    }

    fn data(&self, index: usize) -> Option<&Arc<Vec<u8>>> {
        self.data[index]
            .get_or_init(|| {
                let data = std::fs::read(self.dir.as_ref()?.join(FALLBACKS[index].1)).ok()?;
                check_font(&data).ok()?;
                Some(Arc::new(data))
            })
            .as_ref()
    }

    /// Czy plik czcionki `index` z [`FALLBACKS`] został już wczytany (do testów pamięci).
    pub fn is_loaded(&self, index: usize) -> bool {
        matches!(self.data[index].get(), Some(Some(_)))
    }
}

impl FontProvider for SystemFallback {
    fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        use skrifa::MetadataProvider;
        let c = request.cluster.chars().next()?;
        fallback_order(c).iter().find_map(|&index| {
            let data = self.data(index)?;
            skrifa::FontRef::from_index(data, 0)
                .ok()?
                .charmap()
                .map(c)?;
            let blob: egui::epaint::text::Blob = data.clone();
            let families = [FontFamily::Proportional, FontFamily::Monospace]
                .into_iter()
                .map(|family| InsertFontFamily {
                    family,
                    priority: FontPriority::Lowest,
                })
                .collect();
            Some(FontInsert::new(
                FALLBACKS[index].0,
                FontData::from_blob(blob, 0),
                families,
            ))
        })
    }
}

/// Ustawia czcionki egui z systemu. Zwraca wpisy do logu (puste przy normalnym starcie).
pub fn install(ctx: &egui::Context) -> Vec<String> {
    let setup = find_system_font();
    let dir = system_fonts_dir();
    let variable = dir.as_deref().and_then(find_variable_font);
    ctx.set_fonts(definitions_with(setup.font.as_ref(), variable));
    ctx.set_font_providers(vec![Arc::new(SystemFallback::new(dir.as_deref()))]);
    setup.log
}

/// Rozmiar `logs\app.log`, po którym zaczyna się nowy plik (stary zostaje jako
/// `app.old.log`): renderer jest zapisywany przy każdym starcie (W1), więc log nie może
/// rosnąć bez końca.
pub const LOG_MAX_BYTES: u64 = 1024 * 1024;

/// Dopisuje wpisy do `logs\app.log` (z datą UTC w sekundach od epoki) i na stderr.
/// Błędy zapisu są pomijane – log nie może zatrzymać startu. Ponad [`LOG_MAX_BYTES`]
/// poprzedni log przechodzi do `app.old.log` (jeden poprzedni plik).
pub fn write_log(logs_dir: Option<&Path>, lines: &[String]) {
    use std::io::Write;
    if lines.is_empty() {
        return;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    for line in lines {
        eprintln!("TeacherPlay: {line}");
    }
    let Some(dir) = logs_dir else { return };
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("app.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() >= LOG_MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join("app.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        for line in lines {
            let _ = writeln!(f, "[{stamp}] {line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn katalog_czcionek_z_api() {
        let dir = system_fonts_dir().expect("katalog czcionek Windows");
        assert!(dir.is_absolute() && dir.is_dir(), "{}", dir.display());
    }

    #[test]
    fn segoe_ui_wybrana_bez_wpisow_w_logu() {
        let setup = find_system_font();
        let font = setup.font.expect("czcionka systemowa");
        assert_eq!(font.path.file_name().unwrap(), "segoeui.ttf");
        assert!(font.missing.is_empty(), "brak: {}", font.missing);
        assert!(setup.log.is_empty(), "{:?}", setup.log);
    }

    #[test]
    fn zastepcza_czcionka_gdy_segoe_ui_brak_albo_uszkodzona() {
        let fonts = system_fonts_dir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        // Uszkodzona „Segoe UI”, prawdziwy Arial.
        std::fs::write(dir.path().join("segoeui.ttf"), b"to nie jest czcionka").unwrap();
        std::fs::copy(fonts.join("arial.ttf"), dir.path().join("arial.ttf")).unwrap();
        let mut log = Vec::new();
        let font = choose_font(dir.path(), CANDIDATES, &mut log).expect("Arial");
        assert_eq!(font.path.file_name().unwrap(), "arial.ttf");
        // Jeden wpis: uszkodzona Segoe UI (Tahoma nie jest już sprawdzana).
        assert_eq!(log.len(), 1, "{log:?}");
    }

    #[test]
    fn bez_czcionek_bez_paniki() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = Vec::new();
        assert!(choose_font(dir.path(), CANDIDATES, &mut log).is_none());
        assert_eq!(log.len(), CANDIDATES.len());
        // Puste definicje: egui rysuje prostokąty zamiast liter, nie panikuje.
        let mut fonts = egui::epaint::text::Fonts::new(Default::default(), definitions(None));
        let id = egui::FontId::proportional(14.0);
        assert!(!fonts.has_glyphs(&id, "TeacherPlay"));
        let _ = fonts.with_pixels_per_point(1.0).layout_no_wrap(
            "TeacherPlay".into(),
            id,
            egui::Color32::WHITE,
        );
    }

    #[test]
    fn log_dopisywany_do_pliku() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        write_log(Some(&logs), &["pierwszy".into()]);
        write_log(Some(&logs), &["drugi".into()]);
        write_log(Some(&logs), &[]);
        let text = std::fs::read_to_string(logs.join("app.log")).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("pierwszy") && text.contains("drugi"));
    }

    /// Log nie rośnie bez końca: po [`LOG_MAX_BYTES`] nowy plik, poprzedni jako
    /// `app.old.log` (jeden).
    #[test]
    fn duzy_log_przechodzi_do_app_old_log() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("app.log"), vec![b'x'; LOG_MAX_BYTES as usize]).unwrap();
        std::fs::write(logs.join("app.old.log"), "najstarszy").unwrap();
        write_log(Some(&logs), &["nowy".into()]);
        let text = std::fs::read_to_string(logs.join("app.log")).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert!(text.contains("nowy"));
        let old = std::fs::metadata(logs.join("app.old.log")).unwrap();
        assert_eq!(old.len(), LOG_MAX_BYTES);
        write_log(Some(&logs), &["drugi".into()]);
        assert_eq!(
            std::fs::read_to_string(logs.join("app.log"))
                .unwrap()
                .lines()
                .count(),
            2
        );
    }
}
