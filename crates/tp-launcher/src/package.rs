//! Dozwolona zawartość katalogu wersji `versions\<wersja>\` (paczka wydania).
//!
//! Paczka jest płaska: `teacherplay-app.exe` oraz ewentualnie pliki tekstowe (`*.txt`,
//! `*.md`) i pliki bez rozszerzenia (`LICENSE`). Bez podkatalogów, dowiązań, punktów
//! ponownej analizy (junction) i bibliotek (`*.dll`, `*.local`, `*.manifest`…): Windows
//! szuka bibliotek najpierw w katalogu programu, a w trybie „dla wszystkich” katalog
//! `versions\` jest zapisywalny dla każdego użytkownika. Tę samą regułę stosują tp-update
//! (rozpakowanie archiwum) i launcher (przed uruchomieniem).

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use crate::store::APP_EXE;

/// Najwięcej plików w paczce.
pub const MAX_PACKAGE_FILES: usize = 16;
/// Najdłuższa nazwa pliku w paczce.
pub const MAX_NAME_LEN: usize = 64;

/// Rozszerzenia dozwolone poza `teacherplay-app.exe` (pliki, których Windows nie ładuje
/// jako kodu).
const DATA_EXTENSIONS: &[&str] = &["txt", "md"];

const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9", "conin$",
    "conout$",
];

/// Czy `name` może być plikiem paczki. Nazwa to sam plik (bez `\`, `/`, `:`, `..`), tylko
/// znaki ASCII `[A-Za-z0-9._-]`, zaczyna się literą lub cyfrą, nie kończy kropką, nie jest
/// nazwą urządzenia (`CON`, `NUL.txt`…).
pub fn is_allowed_file_name(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return false;
    }
    let bytes = name.as_bytes();
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return false;
    }
    if !bytes[0].is_ascii_alphanumeric() || name.ends_with('.') || name.contains("..") {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if lower == APP_EXE {
        return true;
    }
    let first = lower.split('.').next().unwrap_or("");
    if RESERVED.contains(&first) {
        return false;
    }
    match lower.rsplit_once('.') {
        None => true,
        Some((_, ext)) => DATA_EXTENSIONS.contains(&ext),
    }
}

/// Niedozwolona zawartość katalogu wersji.
#[derive(Debug)]
pub enum PackageError {
    NotADirectory,
    /// Dowiązanie albo junction (nazwa wpisu; pusta = sam katalog).
    ReparsePoint(String),
    Subdirectory(String),
    ForbiddenFile(String),
    TooManyFiles,
    MissingApp,
    Io(io::Error),
}

impl fmt::Display for PackageError {
    // Bez słów w konkretnym języku – tekst trafia też do okna błędu launchera.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PackageError::NotADirectory => write!(f, "package: not a directory"),
            PackageError::ReparsePoint(n) => write!(f, "package: reparse point {n:?}"),
            PackageError::Subdirectory(n) => write!(f, "package: directory {n:?}"),
            PackageError::ForbiddenFile(n) => write!(f, "package: file {n:?}"),
            PackageError::TooManyFiles => write!(f, "package: too many files"),
            PackageError::MissingApp => write!(f, "package: {APP_EXE}?"),
            PackageError::Io(e) => write!(f, "package: {e}"),
        }
    }
}

impl std::error::Error for PackageError {}

impl From<io::Error> for PackageError {
    fn from(e: io::Error) -> Self {
        PackageError::Io(e)
    }
}

/// Czy wpis jest dowiązaniem / junction (nie podąża za nim).
pub fn is_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || meta.file_type().is_symlink()
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Sprawdza, że `dir` jest zwykłym katalogiem z płaską paczką: tylko zwykłe pliki
/// o dozwolonych nazwach, w tym `teacherplay-app.exe`.
pub fn check_version_dir(dir: &Path) -> Result<(), PackageError> {
    let meta = fs::symlink_metadata(dir)?;
    if is_reparse_point(&meta) {
        return Err(PackageError::ReparsePoint(String::new()));
    }
    if !meta.is_dir() {
        return Err(PackageError::NotADirectory);
    }
    let mut count = 0usize;
    let mut has_app = false;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // `DirEntry::metadata` na Windows nie podąża za dowiązaniami.
        let meta = entry.metadata()?;
        if is_reparse_point(&meta) {
            return Err(PackageError::ReparsePoint(name));
        }
        if meta.is_dir() {
            return Err(PackageError::Subdirectory(name));
        }
        if !meta.is_file() || !is_allowed_file_name(&name) {
            return Err(PackageError::ForbiddenFile(name));
        }
        count += 1;
        if count > MAX_PACKAGE_FILES {
            return Err(PackageError::TooManyFiles);
        }
        has_app |= name.eq_ignore_ascii_case(APP_EXE);
    }
    if has_app {
        Ok(())
    } else {
        Err(PackageError::MissingApp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nazwy_plikow_paczki() {
        for ok in [
            "teacherplay-app.exe",
            "TeacherPlay-App.EXE",
            "LICENSE",
            "README.md",
            "notes.txt",
            "THIRD_PARTY-licenses.txt",
        ] {
            assert!(is_allowed_file_name(ok), "{ok}");
        }
        for bad in [
            "",
            "..",
            "../teacherplay-app.exe",
            "..\\x.txt",
            "a/b.txt",
            "C:x.txt",
            "teacherplay-app.exe:ads",
            "evil.dll",
            "EVIL.DLL",
            "teacherplay-app.exe.local",
            "teacherplay-app.exe.manifest",
            "teacherplay-app.exe.config",
            "other.exe",
            "x.sys",
            "x.mui",
            "con",
            "NUL.txt",
            "com1.md",
            "lpt9",
            ".hidden",
            "a..txt",
            "trailing.",
            "spacja .txt",
            "zażółć.txt",
            "~1.txt",
        ] {
            assert!(!is_allowed_file_name(bad), "{bad:?}");
        }
        assert!(!is_allowed_file_name(&"a".repeat(MAX_NAME_LEN + 1)));
    }

    #[test]
    fn katalog_wersji() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("1.0.0");
        fs::create_dir(&dir).unwrap();
        assert!(matches!(
            check_version_dir(&dir),
            Err(PackageError::MissingApp)
        ));
        fs::write(dir.join(APP_EXE), b"MZ").unwrap();
        fs::write(dir.join("LICENSE"), b"GPL").unwrap();
        check_version_dir(&dir).unwrap();

        fs::write(dir.join("opengl32.dll"), b"MZ").unwrap();
        assert!(matches!(
            check_version_dir(&dir),
            Err(PackageError::ForbiddenFile(n)) if n == "opengl32.dll"
        ));
        fs::remove_file(dir.join("opengl32.dll")).unwrap();

        fs::create_dir(dir.join("en-US")).unwrap();
        assert!(matches!(
            check_version_dir(&dir),
            Err(PackageError::Subdirectory(_))
        ));
        fs::remove_dir(dir.join("en-US")).unwrap();

        for i in 0..MAX_PACKAGE_FILES {
            fs::write(dir.join(format!("n{i}.txt")), b"").unwrap();
        }
        assert!(matches!(
            check_version_dir(&dir),
            Err(PackageError::TooManyFiles)
        ));

        assert!(matches!(
            check_version_dir(&dir.join(APP_EXE)),
            Err(PackageError::NotADirectory)
        ));
        assert!(matches!(
            check_version_dir(&root.path().join("brak")),
            Err(PackageError::Io(_))
        ));
    }
}
