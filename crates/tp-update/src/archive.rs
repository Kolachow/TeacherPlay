//! Bezpieczne rozpakowanie archiwum wydania.
//!
//! Archiwum jest płaskie (bez katalogów): `teacherplay-app.exe` i ewentualnie pliki
//! tekstowe – reguła [`tp_launcher::package::is_allowed_file_name`]. Nazwy wpisów nie są
//! traktowane jak ścieżki: każda musi przejść tę regułę (żadnych `..`, `\`, `/`, `C:`,
//! strumieni `:ads`, nazw urządzeń, DLL). Odrzucane są katalogi, dowiązania, szyfrowanie,
//! nietypowa kompresja i duplikaty (bez względu na wielkość liter). Limity liczone na
//! rzeczywiście zapisanych bajtach (nie na nagłówkach), więc „zip bomb” się nie rozwinie.
//! Pliki są tworzone wyłącznie jako nowe (`create_new`) w pustym katalogu docelowym
//! i utrwalane na dysku (`sync_all`) przed przeniesieniem katalogu do `versions\`.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use tp_launcher::package::is_allowed_file_name;
use tp_launcher::store::APP_EXE;
use zip::CompressionMethod;

use crate::config::Limits;
use crate::error::UpdateError;

/// Rozpakowuje `zip_path` do pustego katalogu `dest`. Zwraca nazwy plików. Przy błędzie
/// w `dest` mogą zostać częściowe pliki – katalog usuwa wywołujący.
pub fn extract_package(
    zip_path: &Path,
    dest: &Path,
    limits: &Limits,
) -> Result<Vec<String>, UpdateError> {
    let unsafe_archive = |m: String| UpdateError::UnsafeArchive(m);
    if fs::read_dir(dest)?.next().is_some() {
        return Err(unsafe_archive("katalog docelowy nie jest pusty".into()));
    }
    let file = File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| unsafe_archive(format!("ZIP: {e}")))?;
    if zip.is_empty() || zip.len() > limits.max_entries {
        return Err(unsafe_archive(format!("liczba wpisów {}", zip.len())));
    }
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| unsafe_archive(format!("ZIP: {e}")))?;
        let raw = entry.name_raw().to_vec();
        let name = String::from_utf8(raw)
            .ok()
            .filter(|n| is_allowed_file_name(n))
            .ok_or_else(|| {
                unsafe_archive(format!(
                    "nazwa {:?}",
                    String::from_utf8_lossy(entry.name_raw())
                ))
            })?;
        if entry.is_dir() || entry.is_symlink() || !entry.is_file() {
            return Err(unsafe_archive(format!("{name}: nie jest zwykłym plikiem")));
        }
        if entry.encrypted() {
            return Err(unsafe_archive(format!("{name}: zaszyfrowany")));
        }
        if !matches!(
            entry.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        ) {
            return Err(unsafe_archive(format!("{name}: kompresja")));
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(unsafe_archive(format!("{name}: powtórzony")));
        }
        let declared = entry.size();
        if declared > limits.max_file_bytes
            || total.saturating_add(declared) > limits.max_unpacked_bytes
        {
            return Err(UpdateError::TooLarge {
                what: "plik w archiwum",
                limit: limits.max_file_bytes.min(limits.max_unpacked_bytes),
            });
        }
        let path = dest.join(&name);
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        // Rzeczywisty limit: nie więcej niż zadeklarowano (+1 do wykrycia nadmiaru).
        let mut limited = (&mut entry).take(declared.saturating_add(1));
        let written = copy(&mut limited, &mut out).map_err(|e| match e.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => {
                unsafe_archive(format!("{name}: uszkodzone dane ({e})"))
            }
            _ => UpdateError::Io(e),
        })?;
        if written != declared {
            return Err(unsafe_archive(format!(
                "{name}: {written} B zamiast {declared} B"
            )));
        }
        out.sync_all()?;
        total += written;
        names.push(name);
    }
    if !seen.contains(APP_EXE) {
        return Err(unsafe_archive(format!("brak {APP_EXE}")));
    }
    Ok(names)
}

fn copy(r: &mut impl Read, w: &mut impl Write) -> io::Result<u64> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = r.read(&mut buf)?;
        if k == 0 {
            return Ok(n);
        }
        w.write_all(&buf[..k])?;
        n += k as u64;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    /// Archiwum z podanych wpisów (nazwa, treść) – nazwy bez sprawdzania.
    pub(crate) fn zip_bytes(entries: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().compression_method(method);
        for (name, data) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn run(bytes: &[u8], limits: &Limits) -> (tempfile::TempDir, Result<Vec<String>, UpdateError>) {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("a.zip");
        fs::write(&zip, bytes).unwrap();
        let dest = dir.path().join("out");
        fs::create_dir(&dest).unwrap();
        let r = extract_package(&zip, &dest, limits);
        (dir, r)
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = walk(dir)
            .into_iter()
            .map(|p| p.strip_prefix(dir).unwrap().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                out.extend(walk(&p));
            }
            out.push(p);
        }
        out
    }

    #[test]
    fn poprawne_archiwum() {
        let bytes = zip_bytes(
            &[
                (APP_EXE, b"MZ program"),
                ("LICENSE", b"GPL"),
                ("README.md", b"# x"),
            ],
            CompressionMethod::Deflated,
        );
        let (dir, r) = run(&bytes, &Limits::default());
        assert_eq!(r.unwrap().len(), 3);
        assert_eq!(
            fs::read(dir.path().join("out").join(APP_EXE)).unwrap(),
            b"MZ program"
        );
        let stored = zip_bytes(&[(APP_EXE, b"MZ")], CompressionMethod::Stored);
        assert!(run(&stored, &Limits::default()).1.is_ok());
    }

    /// Archiwum w układzie z `build-release.ps1` (`$script:AppZipNames` w
    /// `scripts\release-common.ps1`): program i trzy pliki licencji.
    const RELEASE_ZIP_NAMES: [&str; 4] = [
        APP_EXE,
        "LICENSE",
        "THIRD-PARTY-NOTICES.txt",
        "LICENSE-graphics.txt",
    ];

    #[test]
    fn archiwum_wydania_z_licencjami() {
        let entries: Vec<(&str, &[u8])> = RELEASE_ZIP_NAMES
            .iter()
            .map(|n| (*n, n.as_bytes()))
            .collect();
        let bytes = zip_bytes(&entries, CompressionMethod::Deflated);
        let (dir, r) = run(&bytes, &Limits::default());
        let mut got = r.unwrap();
        got.sort();
        let mut want: Vec<String> = RELEASE_ZIP_NAMES.iter().map(|n| n.to_string()).collect();
        want.sort();
        assert_eq!(got, want);
        assert_eq!(files_in(&dir.path().join("out")), want);
        for n in RELEASE_ZIP_NAMES {
            assert!(is_allowed_file_name(n), "{n}");
        }
    }

    #[test]
    fn zlosliwe_nazwy_nie_wychodza_poza_katalog() {
        for evil in [
            "../evil.exe",
            "..\\evil.txt",
            "sub/../../evil.txt",
            "/abs.txt",
            "C:\\Windows\\evil.txt",
            "C:evil.txt",
            "\\\\server\\share\\x.txt",
            "teacherplay-app.exe:zone",
            "dir/teacherplay-app.exe",
            "version.dll",
            "teacherplay-app.exe.local",
            "CON",
            "nul.txt",
            "",
        ] {
            let bytes = zip_bytes(
                &[(APP_EXE, b"MZ"), (evil, b"pwned")],
                CompressionMethod::Deflated,
            );
            let (dir, r) = run(&bytes, &Limits::default());
            assert!(
                matches!(r, Err(UpdateError::UnsafeArchive(_))),
                "{evil:?}: {r:?}"
            );
            // Nic poza katalogiem docelowym; w nim co najwyżej program.
            assert_eq!(
                files_in(dir.path()),
                ["a.zip", "out", &format!("out\\{APP_EXE}")]
            );
        }
    }

    #[test]
    fn katalogi_dowiazania_duplikaty() {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = SimpleFileOptions::default();
        w.start_file(APP_EXE, o).unwrap();
        w.write_all(b"MZ").unwrap();
        w.add_symlink("LICENSE", "C:\\Windows\\win.ini", o).unwrap();
        let link = w.finish().unwrap().into_inner();
        assert!(matches!(
            run(&link, &Limits::default()).1,
            Err(UpdateError::UnsafeArchive(_))
        ));

        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        w.add_directory("docs", o).unwrap();
        w.start_file(APP_EXE, o).unwrap();
        w.write_all(b"MZ").unwrap();
        let dir = w.finish().unwrap().into_inner();
        assert!(matches!(
            run(&dir, &Limits::default()).1,
            Err(UpdateError::UnsafeArchive(_))
        ));

        let dup = zip_bytes(
            &[(APP_EXE, b"MZ"), ("TeacherPlay-App.exe", b"MZ2")],
            CompressionMethod::Stored,
        );
        assert!(matches!(
            run(&dup, &Limits::default()).1,
            Err(UpdateError::UnsafeArchive(_))
        ));

        let none = zip_bytes(&[("LICENSE", b"x")], CompressionMethod::Stored);
        assert!(matches!(
            run(&none, &Limits::default()).1,
            Err(UpdateError::UnsafeArchive(_))
        ));

        assert!(matches!(
            run(b"PK\x03\x04 to nie zip", &Limits::default()).1,
            Err(UpdateError::UnsafeArchive(_))
        ));
    }

    #[test]
    fn limity_rozmiaru_i_zip_bomb() {
        let limits = Limits {
            max_file_bytes: 1024,
            max_unpacked_bytes: 1500,
            max_entries: 3,
            ..Limits::default()
        };
        let big = vec![0u8; 1025];
        let r = run(
            &zip_bytes(&[(APP_EXE, &big)], CompressionMethod::Deflated),
            &limits,
        )
        .1;
        assert!(matches!(r, Err(UpdateError::TooLarge { .. })), "{r:?}");
        let r = run(
            &zip_bytes(
                &[(APP_EXE, &[0; 1000]), ("a.txt", &[0; 1000])],
                CompressionMethod::Deflated,
            ),
            &limits,
        )
        .1;
        assert!(matches!(r, Err(UpdateError::TooLarge { .. })), "{r:?}");
        let many: Vec<(String, &[u8])> = (0..4).map(|i| (format!("n{i}.txt"), &b"x"[..])).collect();
        let many: Vec<(&str, &[u8])> = many.iter().map(|(n, d)| (n.as_str(), *d)).collect();
        assert!(run(&zip_bytes(&many, CompressionMethod::Stored), &limits)
            .1
            .is_err());

        // Nagłówek kłamie o rozmiarze (mała wartość, duże dane po rozpakowaniu):
        // podmiana pola rozmiaru w nagłówku lokalnym i centralnym.
        let mut bomb = zip_bytes(
            &[(APP_EXE, &vec![0u8; 200_000])],
            CompressionMethod::Deflated,
        );
        patch_uncompressed_size(&mut bomb, 200_000, 100);
        let (dir, r) = run(&bomb, &Limits::default());
        assert!(matches!(r, Err(UpdateError::UnsafeArchive(_))), "{r:?}");
        let written = fs::metadata(dir.path().join("out").join(APP_EXE))
            .map(|m| m.len())
            .unwrap_or(0);
        assert!(written <= 101, "zapisano {written} B");
    }

    #[test]
    fn uszkodzona_suma_crc() {
        let mut bytes = zip_bytes(&[(APP_EXE, b"MZ program 12345")], CompressionMethod::Stored);
        let pos = bytes.windows(5).position(|w| w == b"MZ pr").unwrap();
        bytes[pos + 3] ^= 1;
        let r = run(&bytes, &Limits::default()).1;
        assert!(matches!(r, Err(UpdateError::UnsafeArchive(_))), "{r:?}");
    }

    /// Zamienia 32-bitowe pole „rozmiar po rozpakowaniu” we wszystkich nagłówkach.
    fn patch_uncompressed_size(bytes: &mut [u8], from: u32, to: u32) {
        let mut n = 0;
        // Nagłówek lokalny: przesunięcie 22, centralny: 24.
        for (sig, off) in [(b"PK\x03\x04", 22usize), (b"PK\x01\x02", 24usize)] {
            let mut i = 0;
            while let Some(p) = bytes[i..].windows(4).position(|w| w == sig) {
                let at = i + p + off;
                if bytes[at..at + 4] == from.to_le_bytes() {
                    bytes[at..at + 4].copy_from_slice(&to.to_le_bytes());
                    n += 1;
                }
                i += p + 4;
            }
        }
        assert!(n >= 1);
    }
}
