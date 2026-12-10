//! Launcher z prawdziwymi procesami. Rolę `teacherplay-app.exe` gra kopia tego pliku
//! testowego: uruchomiona z argumentami `fake_app_entry --exact` wykonuje tylko test
//! [`fake_app_entry`], który czyta `fake-mode.txt` ze swojego katalogu wersji. W zwykłym
//! przebiegu testów (bez pliku obok) `fake_app_entry` nic nie robi.

use std::ffi::OsString;
use std::fs;
use std::time::Duration;

use tp_launcher::client::LaunchContext;
use tp_launcher::launch::{self, LaunchOptions, RunOutcome, StdSpawner};
use tp_launcher::state::FallbackReason;
use tp_launcher::store::STATE_FILE;
use tp_launcher::{AppVersion, InstallLayout};

#[test]
fn fake_app_entry() {
    let exe = std::env::current_exe().unwrap();
    let Ok(mode) = fs::read_to_string(exe.parent().unwrap().join("fake-mode.txt")) else {
        return;
    };
    match mode.trim() {
        "confirm" => {
            let ctx = LaunchContext::detect().expect("zmienne launchera");
            ctx.confirm_started().unwrap();
            // Krótko „działa” (launcher kończy po potwierdzeniu), potem wychodzi, żeby
            // katalog tymczasowy dało się usunąć.
            std::thread::sleep(Duration::from_millis(300));
            std::process::exit(0);
        }
        "crash" => std::process::exit(7),
        // Tak kończy się panika w buildzie release (`panic = "abort"`): `__fastfail`,
        // kod wyjścia 0xC0000409.
        "abort" => std::process::abort(),
        other => panic!("nieznany tryb {other}"),
    }
}

fn v(s: &str) -> AppVersion {
    s.parse().unwrap()
}

fn install(root: &std::path::Path, versions: &[(&str, &str)], current: &str) -> InstallLayout {
    let dir = root.join("TeacherPlay");
    let me = std::env::current_exe().unwrap();
    for (ver, mode) in versions {
        let d = dir.join("versions").join(ver);
        fs::create_dir_all(&d).unwrap();
        fs::copy(&me, d.join("teacherplay-app.exe")).unwrap();
        fs::write(d.join("fake-mode.txt"), mode).unwrap();
    }
    fs::write(dir.join(STATE_FILE), current).unwrap();
    InstallLayout::single_dir(dir)
}

fn args() -> Vec<OsString> {
    ["fake_app_entry", "--exact", "--test-threads=1", "--quiet"]
        .map(OsString::from)
        .to_vec()
}

fn opts() -> LaunchOptions {
    LaunchOptions {
        startup_timeout: Duration::from_secs(20),
        poll_interval: Duration::from_millis(20),
        ..LaunchOptions::default()
    }
}

#[test]
fn prawdziwy_proces_potwierdza_start() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = install(tmp.path(), &[("1.0.0", "confirm")], r#"{"active":"1.0.0"}"#);
    let started = std::time::Instant::now();
    let rep = launch::run(&layout, &args(), &mut StdSpawner, &opts()).unwrap();
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.0.0"))));
    // Launcher kończy pracę po potwierdzeniu, nie czeka na zamknięcie programu.
    assert!(started.elapsed() < Duration::from_secs(15));
    let s = layout.store().read().unwrap().state;
    assert_eq!(s.boot.last_good, Some(v("1.0.0")));
    std::thread::sleep(Duration::from_millis(800));
}

#[test]
fn prawdziwy_proces_awaria_i_powrot() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = install(
        tmp.path(),
        &[("1.0.0", "confirm"), ("1.1.0", "crash")],
        r#"{"active":"1.1.0","previous":"1.0.0"}"#,
    );
    let rep = launch::run(&layout, &args(), &mut StdSpawner, &opts()).unwrap();
    assert_eq!(rep.launched, [v("1.1.0"), v("1.1.0"), v("1.0.0")]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.0.0"))));
    let s = layout.store().read().unwrap().state;
    assert_eq!(s.active, v("1.0.0"));
    assert_eq!(s.fallback.unwrap().reason, FallbackReason::Crashed);
    std::thread::sleep(Duration::from_millis(800));
}

/// Panika w release (`panic = "abort"`) = przerwanie procesu z kodem ≠ 0, czyli awaria
/// dla crash-fallbacku, tak jak zwykły kod błędu.
#[test]
fn prawdziwy_proces_abort_to_awaria() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = install(
        tmp.path(),
        &[("1.0.0", "confirm"), ("1.1.0", "abort")],
        r#"{"active":"1.1.0","previous":"1.0.0"}"#,
    );
    let rep = launch::run(&layout, &args(), &mut StdSpawner, &opts()).unwrap();
    assert_eq!(rep.launched, [v("1.1.0"), v("1.1.0"), v("1.0.0")]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.0.0"))));
    let s = layout.store().read().unwrap().state;
    assert_eq!(s.active, v("1.0.0"));
    assert_eq!(s.fallback.unwrap().reason, FallbackReason::Crashed);
    std::thread::sleep(Duration::from_millis(800));
}
