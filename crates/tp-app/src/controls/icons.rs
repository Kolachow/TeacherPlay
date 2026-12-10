//! Ikony przycisków: jeden katalog `crates/tp-app/assets/icons/`, stałe nazwy plików.
//!
//! Zamiana ikon przez `designer` (Faza 4) = podmiana plików `.svg` o tych samych nazwach,
//! bez zmian w kodzie. Wymagania dla pliku: siatka 24 px (`viewBox="0 0 24 24"`),
//! jednobarwny kształt wypełniony na biało (`#FFFFFF`) na przezroczystym tle – kolor
//! nadaje motyw przez tint (patrz [`Icon::image`]). Pliki są wkompilowane w program.

use eframe::egui::{self, ImageSource};

/// Wszystkie ikony programu. Nazwa pliku = [`Icon::file_name`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Play,
    Pause,
    PrevFile,
    NextFile,
    ToStart,
    Back5,
    Back10,
    Back30,
    Fwd5,
    Fwd10,
    Fwd30,
    SkipPause,
    SkipTrack,
    PrevPart,
    TempoDown,
    TempoUp,
    Undo,
    Redo,
    Open,
    ZoomIn,
    ZoomOut,
    DetectParts,
    Add,
    Close,
    Menu,
    AddToLine,
    Clear,
    Delete,
    Describe,
    Export,
    Import,
    Note,
    Rename,
    SaveAs,
    Save,
    Settings,
}

impl Icon {
    pub const ALL: [Icon; 36] = [
        Icon::Play,
        Icon::Pause,
        Icon::PrevFile,
        Icon::NextFile,
        Icon::ToStart,
        Icon::Back5,
        Icon::Back10,
        Icon::Back30,
        Icon::Fwd5,
        Icon::Fwd10,
        Icon::Fwd30,
        Icon::SkipPause,
        Icon::SkipTrack,
        Icon::PrevPart,
        Icon::TempoDown,
        Icon::TempoUp,
        Icon::Undo,
        Icon::Redo,
        Icon::Open,
        Icon::ZoomIn,
        Icon::ZoomOut,
        Icon::DetectParts,
        Icon::Add,
        Icon::Close,
        Icon::Menu,
        Icon::AddToLine,
        Icon::Clear,
        Icon::Delete,
        Icon::Describe,
        Icon::Export,
        Icon::Import,
        Icon::Note,
        Icon::Rename,
        Icon::SaveAs,
        Icon::Save,
        Icon::Settings,
    ];

    /// Stała nazwa pliku w `assets/icons/`.
    pub fn file_name(self) -> &'static str {
        match self {
            Icon::Play => "play.svg",
            Icon::Pause => "pause.svg",
            Icon::PrevFile => "prev-file.svg",
            Icon::NextFile => "next-file.svg",
            Icon::ToStart => "to-start.svg",
            Icon::Back5 => "back-5.svg",
            Icon::Back10 => "back-10.svg",
            Icon::Back30 => "back-30.svg",
            Icon::Fwd5 => "fwd-5.svg",
            Icon::Fwd10 => "fwd-10.svg",
            Icon::Fwd30 => "fwd-30.svg",
            Icon::SkipPause => "skip-pause.svg",
            Icon::SkipTrack => "skip-track.svg",
            Icon::PrevPart => "prev-part.svg",
            Icon::TempoDown => "tempo-down.svg",
            Icon::TempoUp => "tempo-up.svg",
            Icon::Undo => "undo.svg",
            Icon::Redo => "redo.svg",
            Icon::Open => "open.svg",
            Icon::ZoomIn => "zoom-in.svg",
            Icon::ZoomOut => "zoom-out.svg",
            Icon::DetectParts => "detect-parts.svg",
            Icon::Add => "add.svg",
            Icon::Close => "close.svg",
            Icon::Menu => "menu.svg",
            Icon::AddToLine => "add-to-line.svg",
            Icon::Clear => "clear.svg",
            Icon::Delete => "delete.svg",
            Icon::Describe => "describe.svg",
            Icon::Export => "export.svg",
            Icon::Import => "import.svg",
            Icon::Note => "note.svg",
            Icon::Rename => "rename.svg",
            Icon::SaveAs => "save-as.svg",
            Icon::Save => "save.svg",
            Icon::Settings => "settings.svg",
        }
    }

    /// Zawartość pliku SVG (wkompilowana).
    pub fn svg(self) -> &'static [u8] {
        macro_rules! icon {
            ($name:literal) => {
                include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/", $name))
            };
        }
        match self {
            Icon::Play => icon!("play.svg"),
            Icon::Pause => icon!("pause.svg"),
            Icon::PrevFile => icon!("prev-file.svg"),
            Icon::NextFile => icon!("next-file.svg"),
            Icon::ToStart => icon!("to-start.svg"),
            Icon::Back5 => icon!("back-5.svg"),
            Icon::Back10 => icon!("back-10.svg"),
            Icon::Back30 => icon!("back-30.svg"),
            Icon::Fwd5 => icon!("fwd-5.svg"),
            Icon::Fwd10 => icon!("fwd-10.svg"),
            Icon::Fwd30 => icon!("fwd-30.svg"),
            Icon::SkipPause => icon!("skip-pause.svg"),
            Icon::SkipTrack => icon!("skip-track.svg"),
            Icon::PrevPart => icon!("prev-part.svg"),
            Icon::TempoDown => icon!("tempo-down.svg"),
            Icon::TempoUp => icon!("tempo-up.svg"),
            Icon::Undo => icon!("undo.svg"),
            Icon::Redo => icon!("redo.svg"),
            Icon::Open => icon!("open.svg"),
            Icon::ZoomIn => icon!("zoom-in.svg"),
            Icon::ZoomOut => icon!("zoom-out.svg"),
            Icon::DetectParts => icon!("detect-parts.svg"),
            Icon::Add => icon!("add.svg"),
            Icon::Close => icon!("close.svg"),
            Icon::Menu => icon!("menu.svg"),
            Icon::AddToLine => icon!("add-to-line.svg"),
            Icon::Clear => icon!("clear.svg"),
            Icon::Delete => icon!("delete.svg"),
            Icon::Describe => icon!("describe.svg"),
            Icon::Export => icon!("export.svg"),
            Icon::Import => icon!("import.svg"),
            Icon::Note => icon!("note.svg"),
            Icon::Rename => icon!("rename.svg"),
            Icon::SaveAs => icon!("save-as.svg"),
            Icon::Save => icon!("save.svg"),
            Icon::Settings => icon!("settings.svg"),
        }
    }

    /// Źródło obrazu dla egui (adres `bytes://icons/<plik>` jest kluczem w pamięci podręcznej).
    pub fn source(self) -> ImageSource<'static> {
        ImageSource::Bytes {
            uri: format!("bytes://icons/{}", self.file_name()).into(),
            bytes: self.svg().into(),
        }
    }

    /// Obraz o stałym rozmiarze, wybarwiony kolorem tekstu przycisku (ikony są białe).
    pub fn image(self, size: f32) -> egui::Image<'static> {
        egui::Image::new(self.source()).fit_to_exact_size(egui::vec2(size, size))
    }
}

/// Rejestruje ładowanie SVG (raz, przy starcie okna).
pub fn install(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn kazda_ikona_ma_poprawny_plik() {
        for icon in Icon::ALL {
            let text = std::str::from_utf8(icon.svg()).expect("SVG jest tekstem UTF-8");
            assert!(text.contains("<svg"), "{}", icon.file_name());
            assert!(
                text.contains(r#"viewBox="0 0 24 24""#),
                "{}: siatka 24 px",
                icon.file_name()
            );
            assert!(
                text.to_ascii_lowercase().contains("#ffffff"),
                "{}: ikona ma być biała (kolor daje motyw)",
                icon.file_name()
            );
        }
    }

    /// Ostrość przy 100/150/200%: SVG rasteryzowane w pikselach ekranu (rozmiar × skala),
    /// a nie bitmapa 1× powiększana; zmiana skali daje nową teksturę w nowym rozmiarze.
    #[test]
    fn ikony_rasteryzowane_w_rozdzielczosci_ekranu() {
        let ctx = egui::Context::default();
        install(&ctx);
        for ppp in [1.0f32, 1.5, 2.0] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(ppp);
            let mut sizes = Vec::new();
            let mut out = ctx.run_ui(input, |ui| {
                assert!((ui.ctx().pixels_per_point() - ppp).abs() < 1e-6);
                // Każda ikona (także 11 ikon 1.1) w rozmiarze przycisku graficznego oraz
                // kilka innych rozmiarów.
                let all = Icon::ALL.iter().map(|&i| (i, 18.0f32));
                for (icon, size) in all.chain([
                    (Icon::Play, 16.0f32),
                    (Icon::SkipPause, 13.0),
                    (Icon::Add, 30.0),
                    (Icon::Settings, 16.0),
                ]) {
                    let poll = icon
                        .image(size)
                        .load_for_size(ui.ctx(), egui::vec2(size, size))
                        .expect("SVG się wczytuje");
                    let egui::load::TexturePoll::Ready { texture } = poll else {
                        panic!("{}: tekstura niegotowa", icon.file_name());
                    };
                    let px = ui
                        .ctx()
                        .tex_manager()
                        .read()
                        .meta(texture.id)
                        .expect("tekstura zarejestrowana")
                        .resolution;
                    sizes.push((icon, size, px));
                }
            });
            // Bez renderera: tekstury tylko liczone, nie wysyłane.
            out.textures_delta.clear();
            for (icon, size, px) in sizes {
                let want = (size * ppp).round() as usize;
                assert!(
                    px[0].abs_diff(want) <= 1 && px[1].abs_diff(want) <= 1,
                    "{} przy {ppp}: tekstura {px:?}, oczekiwano {want}×{want}",
                    icon.file_name()
                );
            }
        }
    }

    #[test]
    fn nazwy_plikow_sa_unikalne_i_pokrywaja_katalog() {
        let names: HashSet<_> = Icon::ALL.iter().map(|i| i.file_name()).collect();
        assert_eq!(names.len(), Icon::ALL.len());
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        let on_disk: HashSet<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".svg"))
            .collect();
        let expected: HashSet<String> = names.iter().map(|n| n.to_string()).collect();
        assert_eq!(
            on_disk, expected,
            "plik w katalogu bez wpisu w Icon (lub odwrotnie)"
        );
    }
}
