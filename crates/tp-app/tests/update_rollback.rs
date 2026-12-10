//! Aktualizacja i powrót do poprzedniej wersji – przebieg danych (PLAN.md §4.2–4.3):
//! kopia bazy w hooku przed przełączeniem, kopia przed migracją przy pierwszym starcie
//! nowej wersji, „Wróć…” (`current.json`), przywrócenie kopii przez starszą wersję
//! i odłożenie zmian z nowszej. Wszystko w katalogach tymczasowych, bez sieci.

use rusqlite::Connection;
use tp_app::update::{snapshot_hook, Banner, UpdateUi};
use tp_launcher::client::LaunchContext;
use tp_launcher::{AppVersion, CurrentState, StateStore};
use tp_store::snapshot::{find_restore_point, restore_snapshot};
use tp_store::{DataDir, Store, SCHEMA_VERSION};
use tp_update::Activation;

fn v(s: &str) -> AppVersion {
    s.parse().unwrap()
}

fn ctx(state_dir: &std::path::Path, version: &str) -> LaunchContext {
    LaunchContext {
        state_dir: state_dir.to_path_buf(),
        version: v(version),
        launch_id: None,
        launcher_exe: None,
    }
}

fn install_version(store: &StateStore, version: &str) {
    let exe = store.app_exe(&v(version));
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(exe, b"MZ").unwrap();
}

fn value(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .ok()
}

#[test]
fn aktualizacja_i_powrot_zachowuja_wszystkie_zmiany() {
    let install = tempfile::tempdir().unwrap();
    let data_dir = tempfile::tempdir().unwrap();
    let dirs = DataDir::new(data_dir.path());
    let state = StateStore::new(install.path());
    install_version(&state, "1.2.0");
    state
        .update(|s| *s = CurrentState::new(v("1.2.0"), None))
        .unwrap();

    // Stara wersja 1.2.0 (schemat 1) – dane użytkownika.
    std::fs::create_dir_all(data_dir.path()).unwrap();
    {
        let c = Connection::open(dirs.db_path()).unwrap();
        c.execute_batch(tp_store::schema::MIGRATIONS[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute(
            "INSERT INTO settings (key, value) VALUES ('a', 'przed aktualizacją')",
            [],
        )
        .unwrap();
    }

    // Aktualizacja w tle: hook robi kopię, potem przełączenie `current.json`.
    install_version(&state, "1.3.0");
    let hook = snapshot_hook(Some(dirs.clone()));
    hook(&Activation {
        from: v("1.2.0"),
        to: v("1.3.0"),
    })
    .unwrap();
    state.update(|s| s.activate(v("1.3.0"))).unwrap();
    {
        // Stara wersja działa dalej do restartu – zmiana po pobraniu aktualizacji.
        let c = Connection::open(dirs.db_path()).unwrap();
        c.execute(
            "INSERT INTO settings (key, value) VALUES ('b', 'po pobraniu')",
            [],
        )
        .unwrap();
    }

    // Pierwszy start nowej wersji (ten program, schemat > 1): kopia przed migracją
    // z etykietą poprzedniej wersji, baner „Zaktualizowano” z powrotem.
    let mut new_ui = UpdateUi::new(Some(ctx(install.path(), "1.3.0")));
    let opened = Store::open_for_app(dirs.clone(), &new_ui.open_options()).unwrap();
    assert!(opened.restored.is_none());
    assert_eq!(opened.store.migration().from, 1);
    new_ui.load_seen(Some(&opened.store));
    assert!(matches!(
        new_ui.banners()[..],
        [Banner::Updated {
            can_roll_back: true,
            ..
        }]
    ));
    opened.store.set_setting("c", "w nowej wersji").unwrap();
    drop(opened);

    // „Wróć do poprzedniej wersji” z potwierdzeniem.
    assert!(new_ui.request_roll_back());
    assert_eq!(new_ui.roll_back().unwrap(), v("1.2.0"));
    let s = state.read().unwrap().state;
    assert_eq!((s.active.clone(), s.pinned), (v("1.2.0"), true));

    // Start starszej wersji (obsługuje schemat 1): taka wersja przy `SchemaTooNew` szuka
    // kopii ze schematem ≤ 1 – tu wywołanie wprost (ten program zna nowszy schemat).
    let point = find_restore_point(&dirs, "1.2.0", 1).expect("kopia starej wersji");
    assert_eq!(point.label, "1.2.0");
    let report = restore_snapshot(&dirs, &point).unwrap();
    let restored = Connection::open(dirs.db_path()).unwrap();
    assert_eq!(value(&restored, "a").as_deref(), Some("przed aktualizacją"));
    assert_eq!(
        value(&restored, "b").as_deref(),
        Some("po pobraniu"),
        "kopia przed migracją ma też zmiany zrobione po pobraniu aktualizacji"
    );
    assert_eq!(value(&restored, "c"), None);
    let v1: i64 = restored
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v1, 1);

    // Zmiany z nowej wersji – w `rolled-back-<czas>\`.
    let preserved = report.preserved.unwrap();
    let kept = Connection::open(preserved.join("teacherplay.db")).unwrap();
    assert_eq!(value(&kept, "c").as_deref(), Some("w nowej wersji"));
    assert_eq!(report.replaced_schema, SCHEMA_VERSION);

    // Starsza wersja po powrocie: bez banera aktualizacji i bez powrotu „w przód”.
    let old_ui = UpdateUi::new(Some(ctx(install.path(), "1.2.0")));
    assert!(old_ui.info().pinned);
    assert!(old_ui.banners().is_empty());
    assert!(!old_ui.settings().auto);
}

#[test]
fn ten_sam_schemat_powrot_bez_przywracania() {
    let install = tempfile::tempdir().unwrap();
    let data_dir = tempfile::tempdir().unwrap();
    let dirs = DataDir::new(data_dir.path());
    let state = StateStore::new(install.path());
    install_version(&state, "1.2.0");
    install_version(&state, "1.3.0");
    state
        .update(|s| *s = CurrentState::new(v("1.3.0"), Some(v("1.2.0"))))
        .unwrap();
    let store = Store::open(dirs.clone()).unwrap();
    store.set_setting("k", "zmiana w 1.3.0").unwrap();
    drop(store);

    let mut ui = UpdateUi::new(Some(ctx(install.path(), "1.3.0")));
    assert!(ui.request_roll_back());
    ui.roll_back().unwrap();

    // Starsza wersja (ten sam schemat) otwiera bazę bez przywracania – zmiany zostają.
    let old = UpdateUi::new(Some(ctx(install.path(), "1.2.0")));
    let opened = Store::open_for_app(dirs.clone(), &old.open_options()).unwrap();
    assert!(opened.restored.is_none());
    assert_eq!(
        opened.store.setting("k").unwrap().as_deref(),
        Some("zmiana w 1.3.0")
    );
}
