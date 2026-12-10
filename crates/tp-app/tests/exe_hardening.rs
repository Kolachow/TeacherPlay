//! `teacherplay-app.exe` (Faza 6, 9): statyczny CRT, `/DEPENDENTLOADFLAG:0x800`, podsystem GUI i
//! `ProductVersion` = wersja workspace, odczytane tak jak przy aktualizacji
//! (`tp_update::pe_version`). Sprawdza plik zbudowany przez cargo dla tego testu.

#[cfg(windows)]
#[path = "../../tp-launcher/tests/common/pe.rs"]
mod pe;

#[cfg(windows)]
#[test]
fn program_bez_crt_tylko_system32_i_z_wersja() {
    use std::path::Path;
    use tp_launcher::AppVersion;
    use tp_update::pe_version::{product_version, version_matches};

    let exe = Path::new(env!("CARGO_BIN_EXE_teacherplay-app"));
    pe::assert_hardened(exe);

    let found = product_version(exe)
        .expect("odczyt zasobu wersji")
        .expect("brak VERSIONINFO w teacherplay-app.exe");
    assert_eq!(found, env!("CARGO_PKG_VERSION"));
    let expected: AppVersion = env!("CARGO_PKG_VERSION").parse().unwrap();
    assert!(version_matches(&found, &expected));
}
