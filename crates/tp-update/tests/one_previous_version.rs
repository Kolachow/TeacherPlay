//! Próg wersji z jedną dozwoloną poprzednią wersją (decyzja autora 10.12.2026,
//! `tp_launcher::user_floor`). Instalacja „dla wszystkich” w katalogu tymczasowym:
//! atrapa serwera wydań (`common::FakeHttp`), prawdziwy tp-update z `SharedPolicy`,
//! prawdziwy launcher (`tp_launcher::launch::run`) z atrapą procesów programu.
//!
//! Wersje: A = 1.0.0, B = 1.1.0, C = 1.2.0.
//! 1. A→B, udany start B, potem dwie awarie B → powrót do A dozwolony.
//! 2. B→C, udany start C → A zablokowana, B dozwolona (crash-fallback).
//! 3. Podmiana `current.json` na A przez zwykłego użytkownika → odmowa.
//! 4. „Wróć…” z C do B, potem próba zejścia do A → odmowa.

mod common;

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use common::*;
use tp_launcher::client::LaunchContext;
use tp_launcher::launch::{
    self, ChildProcess, ExitInfo, LaunchError, LaunchOptions, RunOutcome, RunReport, Spawner,
};
use tp_launcher::state::FallbackReason;
use tp_launcher::store::{APP_EXE, STATE_FILE};
use tp_launcher::user_floor::UserFloorFile;
use tp_launcher::{InstallLayout, Scope};
use tp_update::{AutoOutcome, BlockReason, NoObserver, SharedPolicy};

const A: &str = "1.0.0";
const B: &str = "1.1.0";
const C: &str = "1.2.0";

#[derive(Clone, Copy, Debug)]
enum Beh {
    /// Potwierdza start i działa dalej.
    Confirm,
    /// Kończy się kodem ≠ 0 bez potwierdzenia.
    Crash,
}

/// Atrapa `teacherplay-app.exe` – zachowanie według wersji (katalog w `versions\`).
struct FakeApp {
    plan: HashMap<String, VecDeque<Beh>>,
    launched: Vec<String>,
}

impl FakeApp {
    fn new(plan: &[(&str, Beh)]) -> Self {
        let mut map: HashMap<String, VecDeque<Beh>> = HashMap::new();
        for (ver, b) in plan {
            map.entry(ver.to_string()).or_default().push_back(*b);
        }
        FakeApp {
            plan: map,
            launched: Vec::new(),
        }
    }
}

struct FakeChild {
    beh: Beh,
    ctx: Option<LaunchContext>,
}

impl ChildProcess for FakeChild {
    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>> {
        match self.beh {
            Beh::Confirm => {
                if let Some(ctx) = self.ctx.take() {
                    ctx.confirm_started().unwrap();
                }
                Ok(None)
            }
            Beh::Crash => Ok(Some(ExitInfo {
                success: false,
                code: Some(3),
            })),
        }
    }
}

impl Spawner for FakeApp {
    type Child = FakeChild;
    fn spawn(
        &mut self,
        exe: &Path,
        _args: &[OsString],
        env: &[(OsString, OsString)],
    ) -> io::Result<FakeChild> {
        assert!(
            exe.is_file(),
            "launcher uruchamia nieistniejący plik {exe:?}"
        );
        let ver = exe
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        self.launched.push(ver.clone());
        let q = self
            .plan
            .get_mut(&ver)
            .unwrap_or_else(|| panic!("launcher uruchomił wersję spoza planu: {ver}"));
        // Ostatnie zachowanie się powtarza.
        let beh = if q.len() > 1 {
            q.pop_front().unwrap()
        } else {
            *q.front().unwrap()
        };
        let ctx = LaunchContext::from_env_with(|k| {
            env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        });
        Ok(FakeChild { beh, ctx })
    }
}

/// Instalacja „dla wszystkich”: Program Files bez `launcher.json` (bez progu komputera),
/// `%ProgramData%\TeacherPlay` = `env.state_dir`, próg użytkownika w jego `%LOCALAPPDATA%`.
struct Machine {
    env: Env,
    layout: InstallLayout,
    floor: UserFloorFile,
}

impl Machine {
    /// Wersja A zainstalowana, aktywna.
    fn new() -> Self {
        let env = Env::new(&[A], A, None);
        let launcher_dir = env.root.path().join("Program Files").join("TeacherPlay");
        fs::create_dir_all(&launcher_dir).unwrap();
        let layout = InstallLayout {
            launcher_dir,
            state_dir: env.state_dir.clone(),
            scope: Scope::AllUsers,
        };
        let floor = UserFloorFile::new(
            env.root
                .path()
                .join("Local")
                .join("TeacherPlay")
                .join("version-floor.json"),
        );
        Machine { env, layout, floor }
    }

    fn opts(&self) -> LaunchOptions {
        LaunchOptions {
            startup_timeout: Duration::from_secs(5),
            poll_interval: Duration::from_millis(5),
            user_floor: Some(self.floor.clone()),
            ..LaunchOptions::default()
        }
    }

    /// Start przez launcher; zwraca uruchomione wersje i wynik.
    fn start(&self, plan: &[(&str, Beh)]) -> (Vec<String>, Result<RunReport, LaunchError>) {
        let mut app = FakeApp::new(plan);
        let res = launch::run(&self.layout, &[], &mut app, &self.opts());
        (app.launched, res)
    }

    /// Start, który musi się skończyć potwierdzeniem `expected`.
    fn start_ok(&self, plan: &[(&str, Beh)], expected: &str) -> (Vec<String>, RunReport) {
        let (launched, res) = self.start(plan);
        let rep = res.unwrap();
        assert_eq!(
            rep.outcome,
            Some(RunOutcome::Confirmed(v(expected))),
            "{launched:?}"
        );
        (launched, rep)
    }

    fn policy(&self) -> SharedPolicy {
        SharedPolicy {
            machine_pinned: false,
            admin: false,
            user_floor: Some(self.floor.clone()),
        }
    }

    /// Automatyczna aktualizacja w programie `running` do wydania `new` (atrapa serwera).
    fn auto_update(&self, running: &str, new: &str) -> AutoOutcome {
        self.env.publish(new, &new_package(new), None);
        let mut config = self.env.config.clone();
        config.current_version = v(running);
        let up = tp_update::Updater::new(
            config,
            self.env.store(),
            std::sync::Arc::new(self.env.http.clone()),
            std::sync::Arc::new(self.env.verifier.clone()),
        )
        .with_shared_policy(self.policy());
        up.run_auto(&NoObserver).unwrap()
    }

    fn update(&self, running: &str, new: &str) {
        let out = self.auto_update(running, new);
        assert!(matches!(out, AutoOutcome::Installed(_)), "{out:?}");
        let s = self.env.state();
        assert_eq!((s.active, s.previous), (v(new), Some(v(running))));
    }

    /// Zwykły użytkownik podkłada starszą wersję w `versions\` (zapisywalne dla Users).
    fn plant(&self, ver: &str) {
        let d = self.env.state_dir.join("versions").join(ver);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(APP_EXE), format!("MZ podlozona {ver}")).unwrap();
    }

    /// Zwykły użytkownik podmienia `current.json`.
    fn forge_state(&self, json: &str) {
        fs::write(self.env.state_dir.join(STATE_FILE), json).unwrap();
    }

    /// „Wróć…” tak jak w programie (`tp_app::update::UpdateUi::roll_back`): najpierw próg
    /// użytkownika, potem `current.json`. `false` – odmowa, nic nie zmienione.
    fn roll_back(&self, running: &str, target: &str) -> bool {
        let mut allowed = false;
        self.floor
            .update(|f| allowed = f.allow_rollback(&v(target)))
            .unwrap();
        if !allowed {
            return false;
        }
        self.env
            .store()
            .update(|s| {
                assert_eq!(
                    (&s.active, s.previous.as_ref()),
                    (&v(running), Some(&v(target)))
                );
                s.roll_back_to_previous().unwrap();
            })
            .unwrap();
        true
    }

    /// Wspólny początek: A działa, aktualizacja A→B, udany start B.
    fn at_b() -> Self {
        let m = Machine::new();
        m.start_ok(&[(A, Beh::Confirm)], A);
        m.update(A, B);
        let (launched, _) = m.start_ok(&[(B, Beh::Confirm)], B);
        assert_eq!(launched, [B]);
        m
    }

    /// Dalej: aktualizacja B→C, udany start C.
    fn at_c() -> Self {
        let m = Machine::at_b();
        m.update(B, C);
        // tp-update trzyma tylko aktywną i poprzednią.
        assert_eq!(m.env.versions(), [B, C]);
        let (launched, _) = m.start_ok(&[(C, Beh::Confirm)], C);
        assert_eq!(launched, [C]);
        let f = m.floor.load();
        assert_eq!((f.floor, f.last), (Some(v(B)), Some(v(C))));
        m
    }
}

#[test]
fn scenariusz_1_po_udanym_starcie_b_awarie_b_powrot_do_a_dozwolony() {
    let m = Machine::at_b();
    // Kolejne udane starty B („długo po aktualizacji”) – próg zostaje na A.
    for _ in 0..3 {
        m.start_ok(&[(B, Beh::Confirm)], B);
    }
    let f = m.floor.load();
    assert_eq!((f.floor, f.last), (Some(v(A)), Some(v(B))));
    // B przestaje startować: dwie awarie → powrót do A.
    let (launched, rep) = m.start_ok(&[(B, Beh::Crash), (A, Beh::Confirm)], A);
    assert_eq!(launched, [B, B, A]);
    assert_eq!(rep.fallbacks.len(), 1);
    let fb = &rep.fallbacks[0];
    assert_eq!(
        (&fb.from, &fb.to, fb.reason),
        (&v(B), &v(A), FallbackReason::Crashed)
    );
    assert_eq!(m.env.state().active, v(A));
    // Próg nie spadł i nie wzrósł.
    assert_eq!(m.floor.load().floor, Some(v(A)));
}

#[test]
fn scenariusz_2_po_aktualizacji_do_c_a_zablokowana_b_dozwolona() {
    let m = Machine::at_c();
    for _ in 0..2 {
        m.start_ok(&[(C, Beh::Confirm)], C);
    }
    // A zablokowana także w crash-fallbacku: ktoś podłożył A i wpisał ją jako poprzednią.
    m.plant(A);
    m.forge_state(&format!(
        r#"{{"format":1,"active":"{C}","previous":"{A}"}}"#
    ));
    let (launched, res) = m.start(&[(C, Beh::Crash), (A, Beh::Confirm)]);
    assert!(!launched.iter().any(|l| l == A), "{launched:?}");
    assert_eq!(launched, [C, C]);
    assert!(
        matches!(res, Err(LaunchError::StartFailed { .. })),
        "{res:?}"
    );
    // B (bezpośrednio poprzednia) dozwolona: C nie startuje → powrót do B.
    m.forge_state(&format!(
        r#"{{"format":1,"active":"{C}","previous":"{B}"}}"#
    ));
    let (launched, rep) = m.start_ok(&[(C, Beh::Crash), (B, Beh::Confirm)], B);
    assert_eq!(launched, [C, C, B]);
    assert_eq!(rep.fallbacks[0].to, v(B));
    let f = m.floor.load();
    assert_eq!((f.floor, f.last), (Some(v(B)), Some(v(B))));
}

#[test]
fn scenariusz_3_podmiana_current_json_na_a_odmowa() {
    let m = Machine::at_c();
    m.plant(A);
    m.forge_state(&format!(r#"{{"format":1,"active":"{A}"}}"#));
    let (launched, rep) = m.start_ok(&[(A, Beh::Confirm), (C, Beh::Confirm)], C);
    assert_eq!(launched, [C]);
    // A potraktowana jak nieobecna (nie jako awaria) – launcher wrócił do C.
    assert_eq!(rep.fallbacks[0].reason, FallbackReason::Missing);
    assert_eq!(m.env.state().active, v(C));
    // Z A wpisaną także jako poprzednia – to samo.
    m.forge_state(&format!(
        r#"{{"format":1,"active":"{A}","previous":"{A}"}}"#
    ));
    let (launched, _) = m.start_ok(&[(A, Beh::Confirm), (C, Beh::Confirm)], C);
    assert_eq!(launched, [C]);
    assert_eq!(m.floor.load().floor, Some(v(B)));
}

#[test]
fn scenariusz_4_wroc_z_c_do_b_potem_zejscie_do_a_odmowa() {
    let m = Machine::at_c();
    // „Wróć…” do B (bezpośrednio poprzedniej) – dozwolone, także po kilku startach C.
    m.start_ok(&[(C, Beh::Confirm)], C);
    assert!(m.roll_back(C, B));
    let (launched, _) = m.start_ok(&[(B, Beh::Confirm)], B);
    assert_eq!(launched, [B]);
    let f = m.floor.load();
    assert_eq!((f.floor, f.rollback), (Some(v(B)), Some(v(B))));
    // Powrót działa jak `pinned` tego użytkownika: bez automatycznej instalacji C.
    m.env.http.clear_log();
    let out = m.auto_update(B, C);
    assert!(
        matches!(
            out,
            AutoOutcome::Blocked {
                reason: BlockReason::Pinned,
                ..
            }
        ),
        "{out:?}"
    );
    assert_eq!(m.env.http.log(), [m.env.latest_url()]);
    // Niżej zejść się nie da: kolejne „Wróć…” do A (np. `previous` podmienione na A)…
    let before = fs::read(m.floor.path()).unwrap();
    m.plant(A);
    m.forge_state(&format!(
        r#"{{"format":1,"active":"{B}","previous":"{A}"}}"#
    ));
    assert!(!m.roll_back(B, A));
    assert_eq!(fs::read(m.floor.path()).unwrap(), before);
    assert_eq!(m.env.state().active, v(B));
    // …ani podmiana `current.json` na A: launcher zostaje przy B (poprzednia z pliku).
    m.forge_state(&format!(
        r#"{{"format":1,"active":"{A}","previous":"{B}"}}"#
    ));
    let (launched, _) = m.start_ok(&[(A, Beh::Confirm), (B, Beh::Confirm)], B);
    assert_eq!(launched, [B]);
    let f = m.floor.load();
    assert_eq!((f.floor, f.rollback), (Some(v(B)), Some(v(B))));
}
