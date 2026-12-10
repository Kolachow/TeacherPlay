//! Instalacja „dla wszystkich” (decyzja autora 10.12.2026): `pinned` tylko od
//! administratora (zasada komputera), świadomy powrót użytkownika jako jego `pinned`,
//! próg wersji użytkownika po aktualizacji. Bez sieci, katalogi tymczasowe.

mod common;

use common::*;
use tp_launcher::user_floor::UserFloorFile;
use tp_update::{AutoOutcome, BlockReason, InstallMode, NoObserver, SharedPolicy, UpdateError};

fn floor_file(env: &Env) -> UserFloorFile {
    UserFloorFile::new(env.root.path().join("Local").join("version-floor.json"))
}

fn policy(env: &Env, machine_pinned: bool, admin: bool) -> SharedPolicy {
    SharedPolicy {
        machine_pinned,
        admin,
        user_floor: Some(floor_file(env)),
    }
}

#[test]
fn pinned_z_current_json_pomijane_i_prog_uzytkownika_po_aktualizacji() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    // Inny użytkownik ustawił `pinned` w pliku zapisywalnym dla wszystkich.
    env.store().update(|s| s.pinned = true).unwrap();
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let up = env.updater().with_shared_policy(policy(&env, false, false));
    let out = up.run_auto(&NoObserver).unwrap();
    assert!(matches!(out, AutoOutcome::Installed(_)), "{out:?}");
    assert_eq!(env.state().active, v("1.3.0"));
    // Próg użytkownika = wersja, która działała (nie nowa – powrót launchera musi działać).
    assert_eq!(floor_file(&env).load().floor, Some(v("1.2.0")));
}

#[test]
fn zasada_administratora_blokuje_takze_reczna_instalacje() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let up = env.updater().with_shared_policy(policy(&env, true, false));
    let out = up.run_auto(&NoObserver).unwrap();
    let AutoOutcome::Blocked { release, reason } = out else {
        panic!("{out:?}")
    };
    assert_eq!(reason, BlockReason::PinnedByAdmin);
    assert!(matches!(
        up.install(&release, InstallMode::Manual, &NoObserver),
        Err(UpdateError::Blocked(BlockReason::PinnedByAdmin))
    ));
    assert_eq!(env.state().active, v("1.2.0"));
    assert_eq!(env.versions(), ["1.2.0"]);
    // Administrator: automatycznie nie, ręcznie tak; zasada komputera zostaje.
    let admin = env.updater().with_shared_policy(policy(&env, true, true));
    let out = admin.run_auto(&NoObserver).unwrap();
    assert!(matches!(
        out,
        AutoOutcome::Blocked {
            reason: BlockReason::Pinned,
            ..
        }
    ));
    admin
        .install(&release, InstallMode::Manual, &NoObserver)
        .unwrap();
    assert_eq!(env.state().active, v("1.3.0"));
}

#[test]
fn swiadomy_powrot_uzytkownika_dziala_jak_jego_pinned() {
    let env = Env::new(&["1.2.0", "1.3.0"], "1.2.0", Some("1.3.0"));
    let floor = floor_file(&env);
    floor.record_run(&v("1.2.0")).unwrap();
    floor.record_run(&v("1.3.0")).unwrap();
    floor
        .update(|f| assert!(f.allow_rollback(&v("1.2.0"))))
        .unwrap();
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let up = env.updater().with_shared_policy(policy(&env, false, false));
    let out = up.run_auto(&NoObserver).unwrap();
    let AutoOutcome::Blocked { release, reason } = out else {
        panic!("{out:?}")
    };
    assert_eq!(reason, BlockReason::Pinned);
    // „Zainstaluj” kończy powrót tego użytkownika.
    up.install(&release, InstallMode::Manual, &NoObserver)
        .unwrap();
    assert_eq!(env.state().active, v("1.3.0"));
    // Próg zostaje na poprzedniej zatwierdzonej wersji (1.2.0, jedna poprzednia).
    let f = floor.load();
    assert_eq!((f.floor, f.rollback), (Some(v("1.2.0")), None));
}
