//! Minimalny odczyt nagłówków PE32+ do testów zabezpieczenia DLL (Faza 6): lista bibliotek
//! z tabeli importów i `DependentLoadFlags` z katalogu Load Config. Używany przez
//! `tp-launcher/tests/exe_hardening.rs` i `tp-app/tests/exe_hardening.rs`.

use std::path::Path;

pub struct PeInfo {
    pub imports: Vec<String>,
    pub dependent_load_flags: Option<u16>,
    /// `IMAGE_OPTIONAL_HEADER64.Subsystem`: 2 = okienkowy (GUI), 3 = konsolowy.
    pub subsystem: u16,
}

/// `IMAGE_SUBSYSTEM_WINDOWS_GUI`.
pub const SUBSYSTEM_GUI: u16 = 2;

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

pub fn read(path: &Path) -> PeInfo {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&b[..2], b"MZ");
    let pe = u32_at(&b, 0x3C) as usize;
    assert_eq!(&b[pe..pe + 4], b"PE\0\0");
    let coff = pe + 4;
    let sections = u16_at(&b, coff + 2) as usize;
    let opt_size = u16_at(&b, coff + 16) as usize;
    let opt = coff + 20;
    assert_eq!(u16_at(&b, opt), 0x20B, "oczekiwany PE32+ (x64)");
    let dir = |i: usize| {
        (
            u32_at(&b, opt + 112 + i * 8),
            u32_at(&b, opt + 112 + i * 8 + 4),
        )
    };
    let sect = opt + opt_size;
    // RVA -> przesunięcie w pliku (tabela sekcji).
    let off = |rva: u32| -> usize {
        for s in 0..sections {
            let h = sect + s * 40;
            let (vsize, va) = (u32_at(&b, h + 8), u32_at(&b, h + 12));
            let (raw_size, raw) = (u32_at(&b, h + 16), u32_at(&b, h + 20));
            if rva >= va && rva < va + vsize.max(raw_size) {
                return (rva - va + raw) as usize;
            }
        }
        panic!("RVA {rva:#x} poza sekcjami");
    };
    let cstr = |o: usize| {
        let end = b[o..].iter().position(|&c| c == 0).unwrap();
        String::from_utf8_lossy(&b[o..o + end]).into_owned()
    };

    let mut imports = Vec::new();
    let (imp_rva, _) = dir(1);
    if imp_rva != 0 {
        let mut d = off(imp_rva);
        // IMAGE_IMPORT_DESCRIPTOR (20 bajtów), Name pod +12; koniec = same zera.
        while u32_at(&b, d + 12) != 0 {
            imports.push(cstr(off(u32_at(&b, d + 12))));
            d += 20;
        }
    }
    let (delay_rva, _) = dir(13);
    if delay_rva != 0 {
        let mut d = off(delay_rva);
        // IMAGE_DELAYLOAD_DESCRIPTOR (32 bajty), DllNameRVA pod +4.
        while u32_at(&b, d + 4) != 0 {
            imports.push(cstr(off(u32_at(&b, d + 4))));
            d += 32;
        }
    }
    let (lc_rva, _) = dir(10);
    let dependent_load_flags = (lc_rva != 0).then(|| {
        let o = off(lc_rva);
        // IMAGE_LOAD_CONFIG_DIRECTORY64: Size pod +0, DependentLoadFlags (WORD) pod +78.
        let size = u32_at(&b, o);
        assert!(size >= 80, "za krótki Load Config ({size})");
        u16_at(&b, o + 78)
    });
    PeInfo {
        imports,
        dependent_load_flags,
        subsystem: u16_at(&b, opt + 68),
    }
}

/// Wspólne kryteria dla obu exe: tylko biblioteki systemowe (bez CRT Visual C++),
/// `/DEPENDENTLOADFLAG:0x800` (LOAD_LIBRARY_SEARCH_SYSTEM32) i podsystem GUI – program
/// konsolowy uruchomiony ze skrótu otwiera osobne okno konsoli (Faza 9).
pub fn assert_hardened(path: &Path) {
    let info = read(path);
    assert!(!info.imports.is_empty());
    for dll in &info.imports {
        let l = dll.to_ascii_lowercase();
        assert!(
            !(l.starts_with("vcruntime")
                || l.starts_with("msvcp")
                || l.starts_with("ucrtbase")
                || l.starts_with("api-ms-win-crt-")),
            "{}: zależność od CRT {dll} (brak +crt-static?)",
            path.display()
        );
    }
    assert_eq!(
        info.dependent_load_flags,
        Some(0x800),
        "{}: brak /DEPENDENTLOADFLAG:0x800",
        path.display()
    );
    assert_eq!(
        info.subsystem,
        SUBSYSTEM_GUI,
        "{}: podsystem PE {} zamiast 2 (GUI) – brak windows_subsystem = \"windows\"?",
        path.display(),
        info.subsystem
    );
}
