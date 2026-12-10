//! Zasoby Windows i opcje linkera dla `teacherplay-app.exe` (PLAN.md §4.1, §4.6; decyzja
//! autora 10.12.2026):
//! - `VERSIONINFO`: `ProductVersion` = wersja workspace (`X.Y.Z`) – tp-update porównuje ją
//!   z wersją wydania (`tp_update::pe_version`), a podpis Authenticode obejmuje zasób;
//! - ikona `assets/brand/app.ico` (Eksplorator, pasek zadań przed załadowaniem okna);
//! - `/DEPENDENTLOADFLAG:0x800`: biblioteki z tabeli importów tylko z `System32` (katalog
//!   wersji jest w trybie „dla wszystkich” zapisywalny dla użytkowników);
//! - kontrola statycznego CRT (`+crt-static` w `.cargo/config.toml`): bez niego exe
//!   potrzebowałby `VCRUNTIME140.dll`, którego przy powyższej fladze może nie znaleźć.
//!
//! Ten sam schemat ma `crates/tp-launcher/build.rs` – zmiany wprowadzaj w obu plikach.

const BIN: &str = "teacherplay-app";
const DESCRIPTION: &str = "TeacherPlay";
const ORIGINAL_NAME: &str = "teacherplay-app.exe";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/brand/app.ico");
    if env("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    if env("CARGO_CFG_TARGET_ENV") == "msvc" {
        println!("cargo:rustc-link-arg-bin={BIN}=/DEPENDENTLOADFLAG:0x800");
        check_static_crt();
    }
    let manifest_dir = std::path::PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .ancestors()
        .nth(2)
        .expect("katalog repozytorium");
    let icon = root.join("assets").join("brand").join("app.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_language(0x0409)
        .set_icon(icon.to_str().expect("ścieżka ikony w UTF-8"))
        .set("ProductName", "TeacherPlay")
        .set("FileDescription", DESCRIPTION)
        .set("CompanyName", "TeacherPlay")
        .set("InternalName", BIN)
        .set("OriginalFilename", ORIGINAL_NAME)
        .set(
            "LegalCopyright",
            "Copyright © TeacherPlay contributors. License: GPL-3.0-or-later",
        );
    // FileVersion/ProductVersion (tekst i część stała) winresource bierze z CARGO_PKG_VERSION.
    res.compile_for(BIN)
        .expect("kompilacja zasobów Windows (rc.exe z Windows SDK)");
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

fn check_static_crt() {
    let static_crt = env("CARGO_CFG_TARGET_FEATURE")
        .split(',')
        .any(|f| f == "crt-static");
    if static_crt {
        return;
    }
    let msg = "brak +crt-static (RUSTFLAGS nadpisuje .cargo/config.toml?): exe zależy od \
               VCRUNTIME140.dll, a /DEPENDENTLOADFLAG:0x800 szuka go tylko w System32";
    if env("PROFILE") == "release" {
        panic!("{msg}");
    }
    println!("cargo:warning={msg}");
}
