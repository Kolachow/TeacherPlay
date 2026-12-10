//! Launcher z atrapą procesów: wszystkie ścieżki crash-fallbacku w katalogu tymczasowym.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tp_launcher::client::{self, LaunchContext};
use tp_launcher::launch::{
    self, ChildProcess, ExitInfo, LaunchError, LaunchOptions, RunOutcome, Spawner,
};
use tp_launcher::state::{AttemptStatus, FallbackReason};
use tp_launcher::store::{RecoveryCause, CORRUPT_FILE, STATE_FILE};
use tp_launcher::user_floor::UserFloorFile;
use tp_launcher::{AppVersion, InstallLayout, StateStore};

#[derive(Clone, Debug)]
enum Behavior {
    /// Potwierdza start i działa dalej.
    Confirm,
    /// Potwierdza i od razu kończy się kodem 0.
    ConfirmThenExit,
    /// Kończy się kodem ≠ 0 bez potwierdzenia.
    Crash(i32),
    /// Kończy się kodem 0 bez potwierdzenia.
    ExitClean,
    /// Działa, ale nigdy nie potwierdza.
    Hang,
    /// Nie da się uruchomić.
    SpawnError,
    /// Strażnik trybu „dla wszystkich” odmówił uruchomienia (W1).
    Denied,
}

type Env = Vec<(OsString, OsString)>;
/// (wersja, argumenty, zmienne) jednego uruchomienia.
type Spawned = (String, Vec<OsString>, Env);

#[derive(Clone, Default)]
struct Fake {
    /// Zachowania dla wersji (ostatnie się powtarza).
    plan: Arc<Mutex<HashMap<String, VecDeque<Behavior>>>>,
    /// (wersja, argumenty, zmienne) każdego uruchomienia.
    log: Arc<Mutex<Vec<Spawned>>>,
}

impl Fake {
    fn with(list: &[(&str, &[Behavior])]) -> Self {
        let f = Fake::default();
        for (ver, b) in list {
            f.plan
                .lock()
                .unwrap()
                .insert(ver.to_string(), b.iter().cloned().collect());
        }
        f
    }

    fn launched(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .map(|l| l.0.clone())
            .collect()
    }

    fn env_of(&self, i: usize) -> Env {
        self.log.lock().unwrap()[i].2.clone()
    }
}

struct FakeChild {
    behavior: Behavior,
    ctx: Option<LaunchContext>,
    confirmed: bool,
}

impl ChildProcess for FakeChild {
    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>> {
        let ok = ExitInfo {
            success: true,
            code: Some(0),
        };
        match self.behavior {
            Behavior::Confirm | Behavior::ConfirmThenExit => {
                if !self.confirmed {
                    self.ctx.as_ref().unwrap().confirm_started().unwrap();
                    self.confirmed = true;
                }
                Ok(matches!(self.behavior, Behavior::ConfirmThenExit).then_some(ok))
            }
            Behavior::Crash(code) => Ok(Some(ExitInfo {
                success: false,
                code: Some(code),
            })),
            Behavior::ExitClean => Ok(Some(ok)),
            Behavior::Hang => Ok(None),
            Behavior::SpawnError | Behavior::Denied => unreachable!(),
        }
    }
}

impl Spawner for Fake {
    type Child = FakeChild;
    fn spawn(
        &mut self,
        exe: &Path,
        args: &[OsString],
        env: &[(OsString, OsString)],
    ) -> io::Result<FakeChild> {
        assert!(exe.is_file(), "uruchamiany plik musi istnieć: {exe:?}");
        let ver = exe
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        self.log
            .lock()
            .unwrap()
            .push((ver.clone(), args.to_vec(), env.to_vec()));
        let behavior = {
            let mut plan = self.plan.lock().unwrap();
            let q = plan.get_mut(&ver).expect("zachowanie dla wersji");
            if q.len() > 1 {
                q.pop_front().unwrap()
            } else {
                q.front().unwrap().clone()
            }
        };
        if let Behavior::SpawnError = behavior {
            return Err(io::Error::from_raw_os_error(193)); // ERROR_BAD_EXE_FORMAT
        }
        if let Behavior::Denied = behavior {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                tp_launcher::guard::GuardDenied("ProductVersion".into()),
            ));
        }
        let ctx = LaunchContext::from_env_with(|k| {
            env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        });
        Ok(FakeChild {
            behavior,
            ctx,
            confirmed: false,
        })
    }
}

fn v(s: &str) -> AppVersion {
    s.parse().unwrap()
}

fn opts() -> LaunchOptions {
    LaunchOptions {
        startup_timeout: Duration::from_millis(250),
        poll_interval: Duration::from_millis(5),
        lock_timeout: Duration::from_secs(5),
        ..LaunchOptions::default()
    }
}

struct Install {
    _tmp: tempfile::TempDir,
    layout: InstallLayout,
}

impl Install {
    fn new(versions: &[&str], current: Option<&str>) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Programs").join("TeacherPlay");
        fs::create_dir_all(dir.join("versions")).unwrap();
        fs::write(dir.join("TeacherPlay.exe"), b"MZ launcher").unwrap();
        for ver in versions {
            let d = dir.join("versions").join(ver);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("teacherplay-app.exe"), format!("MZ app {ver}")).unwrap();
        }
        if let Some(c) = current {
            fs::write(dir.join(STATE_FILE), c).unwrap();
        }
        Install {
            _tmp: tmp,
            layout: InstallLayout::single_dir(dir),
        }
    }

    fn store(&self) -> StateStore {
        self.layout.store()
    }

    fn run(&self, fake: &mut Fake) -> Result<launch::RunReport, LaunchError> {
        launch::run(&self.layout, &[], fake, &opts())
    }

    fn state(&self) -> tp_launcher::CurrentState {
        self.store().read().unwrap().state
    }
}

const CRASH: i32 = 0xC000_0005_u32 as i32;

#[test]
fn normalny_start_przekazuje_argumenty_i_zmienne() {
    let inst = Install::new(&["1.0.0"], Some(r#"{"active":"1.0.0"}"#));
    let mut fake = Fake::with(&[("1.0.0", &[Behavior::Confirm])]);
    let args = [OsString::from(r"D:\nagrania\lekcja 1.mp3")];
    let rep = launch::run(&inst.layout, &args, &mut fake, &opts()).unwrap();
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.0.0"))));
    assert!(!rep.read_only && rep.fallbacks.is_empty() && rep.recovered.is_none());
    let log = fake.log.lock().unwrap().clone();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].1, args);
    let env: BTreeMap<_, _> = log[0].2.iter().cloned().collect();
    assert_eq!(env[&OsString::from(client::ENV_VERSION)], "1.0.0");
    assert_eq!(
        PathBuf::from(&env[&OsString::from(client::ENV_STATE_DIR)]),
        inst.layout.state_dir
    );
    assert_eq!(
        PathBuf::from(&env[&OsString::from(client::ENV_LAUNCHER)]),
        inst.layout.launcher_exe()
    );
    let s = inst.state();
    assert_eq!(s.failures_of_active(), 0);
    assert_eq!(s.boot.last_good, Some(v("1.0.0")));
    assert_eq!(s.boot.attempts.len(), 1);
    assert_eq!(s.boot.attempts[0].status, AttemptStatus::Confirmed);
}

#[test]
fn dwie_awarie_z_rzedu_powrot_do_poprzedniej() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1","pinned":false}"#),
    );
    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::Crash(CRASH)]),
        ("1.2.1", &[Behavior::Confirm]),
    ]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(fake.launched(), ["1.3.0", "1.3.0", "1.2.1"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.2.1"))));
    assert_eq!(rep.fallbacks.len(), 1);
    let s = inst.state();
    assert_eq!(s.active, v("1.2.1"));
    assert_eq!(s.previous, None);
    assert_eq!(s.failed_versions, vec![v("1.3.0")]);
    let fb = s.fallback.unwrap();
    assert_eq!(
        (fb.from, fb.to, fb.reason, fb.acknowledged),
        (v("1.3.0"), v("1.2.1"), FallbackReason::Crashed, false)
    );
    // Następne uruchomienie: od razu poprzednia, bez prób zepsutej.
    let mut fake2 = Fake::with(&[("1.2.1", &[Behavior::Confirm])]);
    inst.run(&mut fake2).unwrap();
    assert_eq!(fake2.launched(), ["1.2.1"]);
}

#[test]
fn jedna_awaria_nie_powoduje_powrotu() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    let mut fake = Fake::with(&[("1.3.0", &[Behavior::Crash(3), Behavior::Confirm])]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(fake.launched(), ["1.3.0", "1.3.0"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.3.0"))));
    let s = inst.state();
    assert_eq!(s.failures_of_active(), 0);
    assert_eq!((s.active, s.previous), (v("1.3.0"), Some(v("1.2.1"))));
    assert!(s.fallback.is_none() && s.failed_versions.is_empty());
}

#[test]
fn awaria_w_poprzednim_uruchomieniu_liczy_sie_dalej() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    // Uruchomienie 1: awaria, ponowna próba bez sygnału „started” (licznik = 2).
    let mut fake = Fake::with(&[("1.3.0", &[Behavior::Crash(1), Behavior::Hang])]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(rep.outcome, Some(RunOutcome::NotConfirmed(v("1.3.0"))));
    assert_eq!(inst.state().failures_of_active(), 2);
    // Uruchomienie 2: 2 awarie z rzędu (crash + brak sygnału) → od razu poprzednia.
    let mut fake2 = Fake::with(&[("1.2.1", &[Behavior::Confirm])]);
    inst.run(&mut fake2).unwrap();
    assert_eq!(fake2.launched(), ["1.2.1"]);
    assert_eq!(inst.state().active, v("1.2.1"));
}

#[test]
fn wyjscie_z_kodem_0_bez_potwierdzenia_to_nie_awaria() {
    let inst = Install::new(&["1.0.0"], Some(r#"{"active":"1.0.0"}"#));
    let mut fake = Fake::with(&[("1.0.0", &[Behavior::ExitClean])]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(rep.outcome, Some(RunOutcome::ExitedCleanly(v("1.0.0"))));
    assert_eq!(fake.launched().len(), 1);
    let s = inst.state();
    assert_eq!(s.failures_of_active(), 0);
    assert_eq!(s.boot.attempts[0].status, AttemptStatus::Exited);
}

#[test]
fn potwierdzenie_i_szybkie_zamkniecie_to_start() {
    let inst = Install::new(&["1.0.0"], Some(r#"{"active":"1.0.0"}"#));
    let mut fake = Fake::with(&[("1.0.0", &[Behavior::ConfirmThenExit])]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.0.0"))));
}

#[test]
fn zawieszenie_powrot_dopiero_przy_kolejnym_starcie() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    for expected in [1, 2] {
        let mut fake = Fake::with(&[("1.3.0", &[Behavior::Hang])]);
        let rep = inst.run(&mut fake).unwrap();
        // Nie uruchamia drugiej kopii obok wiszącej.
        assert_eq!(fake.launched(), ["1.3.0"]);
        assert_eq!(rep.outcome, Some(RunOutcome::NotConfirmed(v("1.3.0"))));
        assert_eq!(inst.state().failures_of_active(), expected);
    }
    let mut fake = Fake::with(&[("1.2.1", &[Behavior::Confirm])]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(fake.launched(), ["1.2.1"]);
    assert_eq!(rep.fallbacks[0].reason, FallbackReason::Crashed);
}

#[test]
fn spoznione_potwierdzenie_zeruje_licznik() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    let mut fake = Fake::with(&[("1.3.0", &[Behavior::Hang])]);
    inst.run(&mut fake).unwrap();
    assert_eq!(inst.state().failures_of_active(), 1);
    // Wolny komputer: program potwierdza po limicie.
    let env = fake.env_of(0);
    let ctx =
        LaunchContext::from_env_with(|k| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()))
            .unwrap();
    let out = ctx.confirm_started().unwrap();
    assert!(out.attempt_found && out.is_active);
    let s = inst.state();
    assert_eq!(s.failures_of_active(), 0);
    assert_eq!(s.boot.attempts[0].status, AttemptStatus::Confirmed);
}

#[test]
fn brak_katalogu_aktywnej_wersji() {
    let inst = Install::new(&["1.2.1"], Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#));
    let mut fake = Fake::with(&[("1.2.1", &[Behavior::Confirm])]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(fake.launched(), ["1.2.1"]);
    assert_eq!(rep.fallbacks[0].reason, FallbackReason::Missing);
    let s = inst.state();
    assert_eq!(s.active, v("1.2.1"));
    assert!(s.failed_versions.is_empty());
    // Katalog bez pliku programu też liczy się jako brak.
    let inst = Install::new(&["1.0.0"], Some(r#"{"active":"1.1.0"}"#));
    fs::create_dir_all(inst.layout.state_dir.join("versions").join("1.1.0")).unwrap();
    let mut fake = Fake::with(&[("1.0.0", &[Behavior::Confirm])]);
    inst.run(&mut fake).unwrap();
    assert_eq!(fake.launched(), ["1.0.0"]);
}

#[test]
fn brak_current_json_odbudowa() {
    let inst = Install::new(&["1.0.0", "1.1.0"], None);
    let mut fake = Fake::with(&[("1.1.0", &[Behavior::Confirm])]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(rep.recovered, Some(RecoveryCause::Missing));
    assert_eq!(fake.launched(), ["1.1.0"]);
    let s = inst.state();
    assert_eq!((s.active, s.previous), (v("1.1.0"), Some(v("1.0.0"))));
}

#[test]
fn uszkodzony_current_json_odbudowa() {
    for garbage in [
        "",
        "{\"active\":",
        "\0\0\0\0",
        r#"{"active":"..\\..\\evil"}"#,
    ] {
        let inst = Install::new(&["1.0.0"], Some(garbage));
        let mut fake = Fake::with(&[("1.0.0", &[Behavior::Confirm])]);
        let rep = inst.run(&mut fake).unwrap();
        assert_eq!(rep.recovered, Some(RecoveryCause::Corrupt), "{garbage:?}");
        assert_eq!(fake.launched(), ["1.0.0"]);
        assert_eq!(
            fs::read(inst.layout.state_dir.join(CORRUPT_FILE)).unwrap(),
            garbage.as_bytes()
        );
    }
}

#[test]
fn brak_jakiejkolwiek_wersji() {
    let inst = Install::new(&[], Some("zepsute"));
    let mut fake = Fake::default();
    assert!(matches!(
        inst.run(&mut fake),
        Err(LaunchError::NoVersionInstalled)
    ));
    assert!(fake.launched().is_empty());
    // Uszkodzony plik zostaje nietknięty.
    assert_eq!(
        fs::read(inst.layout.state_dir.join(STATE_FILE)).unwrap(),
        b"zepsute"
    );
    // Katalog stanu w ogóle nie istnieje (np. brak %ProgramData%\TeacherPlay).
    let tmp = tempfile::tempdir().unwrap();
    let layout = InstallLayout::single_dir(tmp.path().join("nie-ma"));
    assert!(matches!(
        launch::run(&layout, &[], &mut Fake::default(), &opts()),
        Err(LaunchError::NoVersionInstalled)
    ));
    assert!(!tmp.path().join("nie-ma").exists());
}

#[test]
fn blad_uruchomienia_liczy_sie_jak_awaria() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::SpawnError]),
        ("1.2.1", &[Behavior::Confirm]),
    ]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(fake.launched(), ["1.3.0", "1.3.0", "1.2.1"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.2.1"))));
}

#[test]
fn bez_petli_gdy_obie_wersje_padaja() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    let both = || {
        Fake::with(&[
            ("1.3.0", &[Behavior::Crash(CRASH)]),
            ("1.2.1", &[Behavior::Crash(CRASH)]),
        ])
    };
    let mut fake = both();
    match inst.run(&mut fake) {
        Err(LaunchError::StartFailed {
            version, detail, ..
        }) => {
            assert_eq!(version, v("1.2.1"));
            assert_eq!(detail, "0xC0000005");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(fake.launched(), ["1.3.0", "1.3.0", "1.2.1", "1.2.1"]);
    for _ in 0..3 {
        let mut fake = both();
        assert!(inst.run(&mut fake).is_err());
        assert_eq!(fake.launched(), ["1.2.1", "1.2.1"]);
    }
    let s = inst.state();
    assert_eq!((s.active, s.previous), (v("1.2.1"), None));
    assert_eq!(s.failed_versions, vec![v("1.3.0")]);
}

#[test]
fn nowszy_format_tylko_odczyt() {
    let text = r#"{"format":5,"active":"1.0.0","previous":null,"x":{"y":1}}"#;
    let inst = Install::new(&["1.0.0"], Some(text));
    let mut fake = Fake::with(&[("1.0.0", &[Behavior::Confirm])]);
    let rep = inst.run(&mut fake).unwrap();
    assert!(rep.read_only);
    assert_eq!(rep.outcome, Some(RunOutcome::Unmonitored(v("1.0.0"))));
    assert_eq!(
        fs::read_to_string(inst.layout.state_dir.join(STATE_FILE)).unwrap(),
        text
    );
    // Bez identyfikatora próby.
    assert!(!fake
        .env_of(0)
        .iter()
        .any(|(k, _)| k == client::ENV_LAUNCH_ID));
}

#[test]
fn zajeta_blokada_tylko_odczyt() {
    let text = r#"{"active":"1.0.0"}"#;
    let inst = Install::new(&["1.0.0"], Some(text));
    let held = inst.store().lock().unwrap();
    let mut fake = Fake::with(&[("1.0.0", &[Behavior::Hang])]);
    let o = LaunchOptions {
        lock_timeout: Duration::from_millis(50),
        ..opts()
    };
    let rep = launch::run(&inst.layout, &[], &mut fake, &o).unwrap();
    drop(held);
    assert_eq!(rep.outcome, Some(RunOutcome::Unmonitored(v("1.0.0"))));
    assert_eq!(
        fs::read_to_string(inst.layout.state_dir.join(STATE_FILE)).unwrap(),
        text
    );
}

#[test]
fn rownolegle_launchery() {
    let inst = Arc::new(Install::new(&["1.0.0"], Some(r#"{"active":"1.0.0"}"#)));
    let threads: Vec<_> = (0..6)
        .map(|_| {
            let inst = Arc::clone(&inst);
            std::thread::spawn(move || {
                let mut fake = Fake::with(&[("1.0.0", &[Behavior::Confirm])]);
                inst.run(&mut fake).unwrap().outcome
            })
        })
        .collect();
    for t in threads {
        assert_eq!(t.join().unwrap(), Some(RunOutcome::Confirmed(v("1.0.0"))));
    }
    let s = inst.state();
    assert_eq!(s.boot.attempts.len(), 6);
    assert!(s
        .boot
        .attempts
        .iter()
        .all(|a| a.status == AttemptStatus::Confirmed));
    assert_eq!(s.failures_of_active(), 0);
}

/// Wszystkie pliki pod `root` poza `current.json`/`current.lock` (ścieżka → treść).
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                out.insert(p.clone(), Vec::new());
                stack.push(p);
            } else {
                let name = e.file_name();
                if name != "current.json" && name != "current.lock" {
                    out.insert(p.clone(), fs::read(&p).unwrap());
                }
            }
        }
    }
    out
}

#[test]
fn launcher_nie_rusza_skrotow_ani_innych_plikow() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    let root = inst
        .layout
        .state_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    // Atrapy skrótów: na „pulpicie” i obok launchera, plus dane programu.
    let desktop = root.join("Desktop");
    fs::create_dir_all(&desktop).unwrap();
    fs::write(desktop.join("TeacherPlay.lnk"), b"shortcut").unwrap();
    fs::write(
        inst.layout.launcher_dir.join("TeacherPlay.lnk"),
        b"shortcut2",
    )
    .unwrap();
    let appdata = root.join("Roaming").join("TeacherPlay");
    fs::create_dir_all(appdata.join("library")).unwrap();
    fs::write(appdata.join("teacherplay.db"), b"db").unwrap();
    let before = snapshot(&root);

    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::Crash(CRASH)]),
        ("1.2.1", &[Behavior::Crash(CRASH), Behavior::Hang]),
    ]);
    let _ = inst.run(&mut fake);
    let _ = inst.run(&mut fake);
    fs::write(inst.layout.state_dir.join(STATE_FILE), b"zepsute").unwrap();
    let _ = inst.run(&mut fake);

    let mut after = snapshot(&root);
    // Jedyna dozwolona zmiana poza current.json: kopia uszkodzonego pliku.
    after.remove(&inst.layout.state_dir.join(CORRUPT_FILE));
    assert_eq!(before, after);
}

// --- W1 (docs/review-faza7.md): odmowa strażnika to nie awaria, próg wersji ---

#[test]
fn odmowa_straznika_to_nie_awaria() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::Denied]),
        ("1.2.1", &[Behavior::Confirm]),
    ]);
    let rep = inst.run(&mut fake).unwrap();
    // Jedna próba odrzuconej wersji, potem od razu poprzednia.
    assert_eq!(fake.launched(), ["1.3.0", "1.2.1"]);
    assert_eq!(rep.rejected, vec![v("1.3.0")]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.2.1"))));
    let s = inst.state();
    assert_eq!(s.active, v("1.2.1"));
    // Wersja nie jest „porzucona” – tp-update może ją zainstalować ponownie.
    assert!(s.failed_versions.is_empty(), "{:?}", s.failed_versions);
    assert_eq!(s.fallback.unwrap().reason, FallbackReason::Missing);
    assert_eq!(s.boot.attempts[0].status, AttemptStatus::Rejected);
}

#[test]
fn podlozona_wyzsza_wersja_nie_blokuje_startu() {
    // Brak current.json: odbudowa wybiera najwyższy katalog (podłożony 9.9.9).
    let inst = Install::new(&["1.2.0", "9.9.9"], None);
    let mut fake = Fake::with(&[
        ("9.9.9", &[Behavior::Denied]),
        ("1.2.0", &[Behavior::Confirm]),
    ]);
    let rep = inst.run(&mut fake).unwrap();
    assert_eq!(fake.launched(), ["9.9.9", "1.2.0"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.2.0"))));
    let s = inst.state();
    assert_eq!(s.active, v("1.2.0"));
    assert!(s.failed_versions.is_empty());
}

#[test]
fn wszystkie_odrzucone_blad_z_opisem() {
    let inst = Install::new(
        &["1.2.1", "1.3.0"],
        Some(r#"{"active":"1.3.0","previous":"1.2.1"}"#),
    );
    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::Denied]),
        ("1.2.1", &[Behavior::Denied]),
    ]);
    match inst.run(&mut fake) {
        Err(LaunchError::StartFailed { detail, report, .. }) => {
            assert!(detail.contains("ProductVersion"), "{detail}");
            assert_eq!(report.rejected.len(), 2);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(fake.launched(), ["1.3.0", "1.2.1"]);
    assert!(inst.state().failed_versions.is_empty());
}

#[test]
fn wersja_ponizej_progu_z_launcher_json_jest_pomijana() {
    // Dla wszystkich: launcher.json (Program Files, tylko administrator) ma min_version.
    let tmp = tempfile::tempdir().unwrap();
    let pf = tmp.path().join("Program Files").join("TeacherPlay");
    let state = tmp.path().join("ProgramData").join("TeacherPlay");
    fs::create_dir_all(&pf).unwrap();
    for ver in ["1.0.0", "1.2.0"] {
        let d = state.join("versions").join(ver);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("teacherplay-app.exe"), b"MZ").unwrap();
    }
    fs::write(
        pf.join("launcher.json"),
        r#"{"scope":"all-users","min_version":"1.2.0"}"#,
    )
    .unwrap();
    // Ktoś ustawił starą wersję jako aktywną.
    fs::write(state.join(STATE_FILE), r#"{"active":"1.0.0"}"#).unwrap();
    let layout = InstallLayout {
        launcher_dir: pf,
        state_dir: state,
        scope: tp_launcher::Scope::AllUsers,
    };
    let mut fake = Fake::with(&[
        ("1.2.0", &[Behavior::Confirm]),
        ("1.0.0", &[Behavior::Confirm]),
    ]);
    let rep = launch::run(&layout, &[], &mut fake, &opts()).unwrap();
    assert_eq!(fake.launched(), ["1.2.0"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.2.0"))));
    assert_eq!(layout.store().read().unwrap().state.active, v("1.2.0"));
}

// ---------------------------------------------------------------------------
// Próg wersji użytkownika (instalacja „dla wszystkich”, tp_launcher::user_floor)
// ---------------------------------------------------------------------------

/// „Dla wszystkich” w katalogu tymczasowym: Program Files bez `launcher.json` (bez progu
/// komputera), `%ProgramData%\TeacherPlay` z wersjami, plik progu użytkownika obok.
fn all_users_install(
    versions: &[&str],
    active: &str,
) -> (tempfile::TempDir, InstallLayout, UserFloorFile) {
    let tmp = tempfile::tempdir().unwrap();
    let pf = tmp.path().join("Program Files").join("TeacherPlay");
    let state = tmp.path().join("ProgramData").join("TeacherPlay");
    fs::create_dir_all(&pf).unwrap();
    for ver in versions {
        let d = state.join("versions").join(ver);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("teacherplay-app.exe"), b"MZ").unwrap();
    }
    fs::write(
        state.join(STATE_FILE),
        format!(r#"{{"active":"{active}"}}"#),
    )
    .unwrap();
    let layout = InstallLayout {
        launcher_dir: pf,
        state_dir: state,
        scope: tp_launcher::Scope::AllUsers,
    };
    let floor = UserFloorFile::new(
        tmp.path()
            .join("Local")
            .join("TeacherPlay")
            .join("version-floor.json"),
    );
    (tmp, layout, floor)
}

fn opts_with(floor: &UserFloorFile) -> LaunchOptions {
    LaunchOptions {
        user_floor: Some(floor.clone()),
        ..opts()
    }
}

#[test]
fn prog_uzytkownika_blokuje_wersje_nizsza_niz_juz_uruchomiona() {
    let (_tmp, layout, floor) = all_users_install(&["1.2.0", "1.3.0"], "1.3.0");
    let mut fake = Fake::with(&[("1.3.0", &[Behavior::Confirm, Behavior::Confirm])]);
    launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    assert_eq!(floor.load().floor, Some(v("1.3.0")));
    // Inny użytkownik (zapis w ProgramData) ustawia starszą wersję jako aktywną.
    fs::write(layout.state_dir.join(STATE_FILE), r#"{"active":"1.2.0"}"#).unwrap();
    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::Confirm]),
        ("1.2.0", &[Behavior::Confirm]),
    ]);
    let rep = launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    assert_eq!(fake.launched(), ["1.3.0"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.3.0"))));
    // Bez progu użytkownika ta sama sytuacja uruchomiłaby starszą wersję.
    fs::write(layout.state_dir.join(STATE_FILE), r#"{"active":"1.2.0"}"#).unwrap();
    let mut fake = Fake::with(&[("1.2.0", &[Behavior::Confirm])]);
    launch::run(&layout, &[], &mut fake, &opts()).unwrap();
    assert_eq!(fake.launched(), ["1.2.0"]);
}

#[test]
fn prog_uzytkownika_bez_zadnej_dozwolonej_wersji_to_blad() {
    let (_tmp, layout, floor) = all_users_install(&["1.2.0"], "1.2.0");
    floor.record_run(&v("1.3.0")).unwrap();
    let mut fake = Fake::with(&[("1.2.0", &[Behavior::Confirm])]);
    let err = launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap_err();
    assert!(matches!(err, LaunchError::NoVersionInstalled), "{err:?}");
    assert!(fake.launched().is_empty());
}

#[test]
fn swiadomy_powrot_do_poprzedniej_a_starsze_zablokowane() {
    let (_tmp, layout, floor) = all_users_install(&["1.1.0", "1.2.0", "1.3.0"], "1.2.0");
    // Ten użytkownik uruchomił 1.2.0, potem 1.3.0: poprzednia zatwierdzona = 1.2.0.
    floor.record_run(&v("1.2.0")).unwrap();
    floor.record_run(&v("1.3.0")).unwrap();
    floor
        .update(|f| assert!(f.allow_rollback(&v("1.2.0"))))
        .unwrap();
    let mut fake = Fake::with(&[("1.2.0", &[Behavior::Confirm])]);
    launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    assert_eq!(fake.launched(), ["1.2.0"]);
    // Start wersji z powrotu nie zmienia progu ani powrotu.
    let f = floor.load();
    assert_eq!((f.floor, f.rollback), (Some(v("1.2.0")), Some(v("1.2.0"))));
    // Niżej zejść się nie da: podmieniony `current.json` z 1.1.0.
    fs::write(
        layout.state_dir.join(STATE_FILE),
        r#"{"active":"1.1.0","previous":"1.1.0"}"#,
    )
    .unwrap();
    let mut fake = Fake::with(&[
        ("1.1.0", &[Behavior::Confirm]),
        ("1.3.0", &[Behavior::Confirm]),
    ]);
    launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    assert_eq!(fake.launched(), ["1.3.0"]);
    // Potwierdzony start wersji wyższej kończy powrót; próg zostaje na 1.2.0.
    let f = floor.load();
    assert_eq!((f.floor, f.rollback), (Some(v("1.2.0")), None));
}

#[test]
fn powrot_po_awarii_do_poprzedniej_takze_dlugo_po_udanym_starcie() {
    let (_tmp, layout, floor) = all_users_install(&["1.2.0", "1.3.0"], "1.2.0");
    let mut fake = Fake::with(&[("1.2.0", &[Behavior::Confirm])]);
    launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    // Aktualizacja 1.2.0 → 1.3.0 i kilka udanych startów nowej wersji.
    layout.store().update(|s| s.activate(v("1.3.0"))).unwrap();
    for _ in 0..3 {
        let mut fake = Fake::with(&[("1.3.0", &[Behavior::Confirm])]);
        launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
        assert_eq!(fake.launched(), ["1.3.0"]);
    }
    let f = floor.load();
    assert_eq!((f.floor, f.last), (Some(v("1.2.0")), Some(v("1.3.0"))));
    // Teraz 1.3.0 przestaje startować: powrót do 1.2.0 jest dozwolony.
    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::Crash(3)]),
        ("1.2.0", &[Behavior::Confirm]),
    ]);
    let rep = launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    assert_eq!(fake.launched(), ["1.3.0", "1.3.0", "1.2.0"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.2.0"))));
    assert_eq!(rep.fallbacks.len(), 1);
    assert_eq!(floor.load().floor, Some(v("1.2.0")));
}

#[test]
fn powrot_launchera_po_nieudanej_aktualizacji_dziala_z_progiem_uzytkownika() {
    // 1.2.0 już działała u tego użytkownika, 1.3.0 (świeżo zainstalowana) nie startuje.
    let (_tmp, layout, floor) = all_users_install(&["1.2.0", "1.3.0"], "1.2.0");
    floor.record_run(&v("1.2.0")).unwrap();
    fs::write(
        layout.state_dir.join(STATE_FILE),
        r#"{"active":"1.3.0","previous":"1.2.0"}"#,
    )
    .unwrap();
    let mut fake = Fake::with(&[
        ("1.3.0", &[Behavior::Crash(3), Behavior::Crash(3)]),
        ("1.2.0", &[Behavior::Confirm]),
    ]);
    let rep = launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    assert_eq!(fake.launched(), ["1.3.0", "1.3.0", "1.2.0"]);
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v("1.2.0"))));
    assert_eq!(floor.load().floor, Some(v("1.2.0")));
}

#[test]
fn prog_uzytkownika_nie_dotyczy_instalacji_per_user() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Programs").join("TeacherPlay");
    let d = dir.join("versions").join("1.0.0");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("teacherplay-app.exe"), b"MZ").unwrap();
    fs::write(dir.join(STATE_FILE), r#"{"active":"1.0.0"}"#).unwrap();
    let layout = InstallLayout::single_dir(&dir);
    let floor = UserFloorFile::new(tmp.path().join("version-floor.json"));
    floor.record_run(&v("9.0.0")).unwrap();
    let before = fs::read(floor.path()).unwrap();
    let mut fake = Fake::with(&[("1.0.0", &[Behavior::Confirm])]);
    launch::run(&layout, &[], &mut fake, &opts_with(&floor)).unwrap();
    assert_eq!(fake.launched(), ["1.0.0"]);
    assert_eq!(fs::read(floor.path()).unwrap(), before);
}
