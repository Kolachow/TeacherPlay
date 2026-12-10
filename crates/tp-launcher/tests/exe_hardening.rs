//! `TeacherPlay.exe` (Faza 6, 9): statyczny CRT, `/DEPENDENTLOADFLAG:0x800`, podsystem GUI.
//! Sprawdza plik zbudowany przez cargo dla tego testu (ten sam build.rs i
//! `.cargo/config.toml` co release).

#[cfg(windows)]
#[path = "common/pe.rs"]
mod pe;

#[cfg(windows)]
#[test]
fn launcher_bez_crt_i_tylko_system32() {
    pe::assert_hardened(std::path::Path::new(env!("CARGO_BIN_EXE_TeacherPlay")));
}
