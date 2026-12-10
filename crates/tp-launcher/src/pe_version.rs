//! Wersja zapisana w programie (zasób `VERSIONINFO`, pole `ProductVersion`).
//!
//! Zasób jest objęty podpisem Authenticode, więc wiąże numer wersji z podpisaną treścią:
//! stary, podpisany program wgrany pod nowym numerem wydania (powtórzenie) nie przejdzie.
//! Używają go tp-update (przed instalacją) i launcher (przed startem w trybie „dla
//! wszystkich”: katalog `versions\<wersja>\` musi zawierać program tej wersji – W1,
//! docs/review-faza7.md).

use std::io;
use std::path::Path;

use crate::version::AppVersion;

/// `ProductVersion` z tabeli tekstów (pierwsze tłumaczenie), a gdy jej brak – z części
/// stałej (`a.b.c.d`). `None` – plik bez zasobu wersji.
pub fn product_version(path: &Path) -> io::Result<Option<String>> {
    imp::product_version(path)
}

/// Czy zapis wersji z zasobu odpowiada wersji wydania: dokładnie (`1.3.0`,
/// `1.4.0-beta.1`, ewentualnie z `v`) albo czteroczęściowo z zerem na końcu (`1.3.0.0`,
/// `1, 3, 0, 0` – tylko dla wydań bez sufiksu).
pub fn version_matches(found: &str, expected: &AppVersion) -> bool {
    let s = found.trim().trim_end_matches('\0').trim();
    if AppVersion::parse_tag(s).is_ok_and(|v| &v == expected) {
        return true;
    }
    if expected.is_prerelease() {
        return false;
    }
    let normalized: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let parts: Vec<&str> = normalized.split([',', '.']).collect();
    if parts.len() != 4 || parts[3] != "0" {
        return false;
    }
    let sv = expected.semver();
    let want = [sv.major, sv.minor, sv.patch];
    parts[..3].iter().zip(want).all(|(p, w)| {
        !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u64>() == Ok(w)
    })
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };

    const MAX_RESOURCE: u32 = 1024 * 1024;

    pub(super) fn product_version(path: &Path) -> io::Result<Option<String>> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut ignored = 0u32;
        // SAFETY: ścieżka zakończona zerem.
        let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), &mut ignored) };
        if size == 0 {
            if !path.is_file() {
                return Err(io::Error::last_os_error());
            }
            return Ok(None);
        }
        if size > MAX_RESOURCE {
            return Ok(None);
        }
        // Bufor wyrównany do 4 bajtów (struktury zasobu).
        let mut block = vec![0u32; (size as usize).div_ceil(4)];
        // SAFETY: bufor ma co najmniej `size` bajtów.
        if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let base = block.as_ptr() as *const c_void;
        let block_bytes = block.len() * 4;
        // Tłumaczenia (język, strona kodowa), potem typowe wartości.
        let mut keys: Vec<String> = Vec::new();
        if let Some((ptr, len)) = query(base, "\\VarFileInfo\\Translation") {
            let n = (len as usize / 4).min(16);
            for i in 0..n {
                // SAFETY: tablica par u16 o długości `len` bajtów wewnątrz `block`.
                let (lang, cp) = unsafe {
                    let p = (ptr as *const u16).add(i * 2);
                    (p.read_unaligned(), p.add(1).read_unaligned())
                };
                keys.push(format!("{lang:04x}{cp:04x}"));
            }
        }
        keys.extend(["040904b0", "040904e4", "000004b0"].map(String::from));
        for key in keys {
            let sub = format!("\\StringFileInfo\\{key}\\ProductVersion");
            if let Some((ptr, len)) = query(base, &sub) {
                let chars = (len as usize).min(block_bytes / 2);
                if chars == 0 {
                    continue;
                }
                // SAFETY: tekst UTF-16 o długości `len` znaków wewnątrz `block`.
                let text = unsafe { std::slice::from_raw_parts(ptr as *const u16, chars) };
                let s = String::from_utf16_lossy(text);
                let s = s.trim_end_matches('\0').trim().to_string();
                if !s.is_empty() {
                    return Ok(Some(s));
                }
            }
        }
        if let Some((ptr, len)) = query(base, "\\") {
            if len as usize >= std::mem::size_of::<VS_FIXEDFILEINFO>() {
                // SAFETY: struktura VS_FIXEDFILEINFO wewnątrz `block`.
                let fixed = unsafe { (ptr as *const VS_FIXEDFILEINFO).read_unaligned() };
                if fixed.dwSignature == 0xFEEF_04BD {
                    let (ms, ls) = (fixed.dwProductVersionMS, fixed.dwProductVersionLS);
                    return Ok(Some(format!(
                        "{}.{}.{}.{}",
                        ms >> 16,
                        ms & 0xFFFF,
                        ls >> 16,
                        ls & 0xFFFF
                    )));
                }
            }
        }
        Ok(None)
    }

    fn query(block: *const c_void, sub: &str) -> Option<(*mut c_void, u32)> {
        let sub: Vec<u16> = sub.encode_utf16().chain([0]).collect();
        let mut ptr: *mut c_void = null_mut();
        let mut len = 0u32;
        // SAFETY: `block` z GetFileVersionInfoW, wynik wskazuje do jego wnętrza.
        let ok = unsafe { VerQueryValueW(block, sub.as_ptr(), &mut ptr, &mut len) };
        (ok != 0 && !ptr.is_null()).then_some((ptr, len))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub(super) fn product_version(_: &Path) -> io::Result<Option<String>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    #[test]
    fn porownanie_wersji() {
        assert!(version_matches("1.3.0", &v("1.3.0")));
        assert!(version_matches(" v1.3.0\0", &v("1.3.0")));
        assert!(version_matches("1.3.0.0", &v("1.3.0")));
        assert!(version_matches("1, 3, 0, 0", &v("1.3.0")));
        assert!(version_matches("1.4.0-beta.1", &v("1.4.0-beta.1")));
        assert!(!version_matches("1.4.0.0", &v("1.4.0-beta.1")));
        assert!(!version_matches("1.2.0", &v("1.3.0")));
        assert!(!version_matches("1.3.0.1", &v("1.3.0")));
        assert!(!version_matches("1.3", &v("1.3.0")));
        assert!(!version_matches("1.3.0.0.0", &v("1.3.0")));
        assert!(!version_matches("+1.3.0.0", &v("1.3.0")));
        assert!(!version_matches("", &v("1.3.0")));
        assert!(!version_matches("10.0.26100.1", &v("10.0.26100")));
    }

    #[test]
    fn zasob_wersji_plikow() {
        // Program z buildu nie ma zasobu wersji.
        assert_eq!(
            product_version(&std::env::current_exe().unwrap()).unwrap(),
            None
        );
        // Plik systemowy ma.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let k32 = std::path::PathBuf::from(root)
            .join("System32")
            .join("kernel32.dll");
        let pv = product_version(&k32).unwrap().unwrap();
        assert!(pv.starts_with("10.") || pv.starts_with("6."), "{pv}");
        assert!(product_version(Path::new("D:\\nie\\ma\\takiego.exe")).is_err());
    }
}
