//! Rozpoznawanie obsługiwanych formatów po rozszerzeniu pliku.

use std::path::Path;

use crate::decode::DecodeError;

/// Obsługiwane formaty dźwiękowe (PLAN.md §2, decyzja 1). Wideo nie jest obsługiwane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioFormat {
    Mp3,
    Wav,
    Ogg,
    Flac,
    /// Kontener MPEG-4 audio (`.m4a`), zwykle AAC-LC.
    M4a,
    /// Surowy strumień AAC (ADTS, `.aac`).
    Aac,
    Wma,
}

/// Rozszerzenia plików wideo, dla których zwracamy czytelny błąd „tylko dźwięk”.
const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "avi", "mkv", "webm", "wmv", "mpg", "mpeg", "flv", "3gp", "3g2", "ts",
    "mts", "m2ts", "asf", "ogv", "vob",
];

impl AudioFormat {
    /// Wszystkie obsługiwane formaty.
    pub const ALL: [AudioFormat; 7] = [
        AudioFormat::Mp3,
        AudioFormat::Wav,
        AudioFormat::Ogg,
        AudioFormat::Flac,
        AudioFormat::M4a,
        AudioFormat::Aac,
        AudioFormat::Wma,
    ];

    /// Rozpoznaje format po rozszerzeniu (bez rozróżniania wielkości liter).
    ///
    /// Pliki wideo dają [`DecodeError::VideoNotSupported`], inne nieznane rozszerzenia
    /// [`DecodeError::UnsupportedFormat`].
    pub fn from_path(path: &Path) -> Result<Self, DecodeError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        Self::from_extension(&ext)
    }

    /// Jak [`AudioFormat::from_path`], ale dla samego rozszerzenia (bez kropki).
    pub fn from_extension(ext: &str) -> Result<Self, DecodeError> {
        let ext = ext.trim_start_matches('.').to_ascii_lowercase();
        Ok(match ext.as_str() {
            "mp3" => Self::Mp3,
            "wav" | "wave" => Self::Wav,
            "ogg" | "oga" => Self::Ogg,
            "flac" => Self::Flac,
            "m4a" => Self::M4a,
            "aac" => Self::Aac,
            "wma" => Self::Wma,
            e if VIDEO_EXTENSIONS.contains(&e) => return Err(DecodeError::VideoNotSupported),
            _ => return Err(DecodeError::UnsupportedFormat(ext)),
        })
    }

    /// Podstawowe rozszerzenie (bez kropki), np. do nazwy pliku w bibliotece.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
            Self::M4a => "m4a",
            Self::Aac => "aac",
            Self::Wma => "wma",
        }
    }

    /// Czy format dekodujemy przez Media Foundation zamiast Symphonii.
    pub(crate) fn prefers_media_foundation(self) -> bool {
        matches!(self, Self::Wma)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rozpoznaje_formaty_audio() {
        for f in AudioFormat::ALL {
            let p = format!("nagranie.{}", f.extension().to_uppercase());
            assert_eq!(AudioFormat::from_path(Path::new(&p)).unwrap(), f);
        }
        assert_eq!(
            AudioFormat::from_extension(".oga").unwrap(),
            AudioFormat::Ogg
        );
    }

    #[test]
    fn odrzuca_wideo_i_nieznane() {
        assert!(matches!(
            AudioFormat::from_path(Path::new("film.MP4")),
            Err(DecodeError::VideoNotSupported)
        ));
        assert!(matches!(
            AudioFormat::from_path(Path::new("x.wmv")),
            Err(DecodeError::VideoNotSupported)
        ));
        assert!(matches!(
            AudioFormat::from_path(Path::new("notatki.txt")),
            Err(DecodeError::UnsupportedFormat(e)) if e == "txt"
        ));
        assert!(matches!(
            AudioFormat::from_path(Path::new("bez_rozszerzenia")),
            Err(DecodeError::UnsupportedFormat(_))
        ));
    }
}
