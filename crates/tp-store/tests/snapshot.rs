//! Kopie bazy przed aktualizacją/migracją i przywracanie po powrocie do poprzedniej wersji
//! (PLAN.md §4.2–4.3). Wszystko w katalogach tymczasowych.

use std::fs;

use rusqlite::Connection;
use tp_store::snapshot::{
    find_restore_point, list_snapshots, snapshot_database, ROLLED_BACK_PREFIX, SNAPSHOT_META_FILE,
};
use tp_store::{AppOpenOptions, DataDir, Error, SnapshotReason, Store, SCHEMA_VERSION};

fn opts(app: &str, pre: Option<&str>) -> AppOpenOptions {
    AppOpenOptions {
        app_version: app.into(),
        pre_migration_label: pre.map(Into::into),
    }
}

fn put(store: &Store, key: &str, value: &str) {
    store.set_setting(key, value).unwrap();
}

fn user_version(path: &std::path::Path) -> u32 {
    let c = Connection::open(path).unwrap();
    c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .unwrap() as u32
}

/// Udaje nowszą wersję programu: schemat o jeden wyższy i nowa tabela.
fn migrate_like_newer_version(data: &DataDir) {
    let c = Connection::open(data.db_path()).unwrap();
    c.execute_batch("CREATE TABLE newer_feature (x INTEGER) STRICT;")
        .unwrap();
    c.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
}

fn rolled_back_dirs(data: &DataDir) -> Vec<std::path::PathBuf> {
    fs::read_dir(data.snapshots_dir())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(ROLLED_BACK_PREFIX)
        })
        .collect()
}

#[test]
fn kopia_przed_aktualizacja_zastepuje_starsza() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    // Brak bazy – brak kopii (hook nie blokuje aktualizacji).
    assert!(
        snapshot_database(&data, "1.0.0", SnapshotReason::BeforeUpdate)
            .unwrap()
            .is_none()
    );

    let store = Store::open(data.clone()).unwrap();
    put(&store, "k", "pierwsza");
    // Kopia z innego połączenia, gdy program ma bazę otwartą.
    let info = snapshot_database(&data, "1.0.0", SnapshotReason::BeforeUpdate)
        .unwrap()
        .expect("kopia");
    assert_eq!(info.label, "1.0.0");
    assert_eq!(info.schema, SCHEMA_VERSION);
    assert_eq!(info.reason, Some(SnapshotReason::BeforeUpdate));
    assert!(info.dir.join(SNAPSHOT_META_FILE).is_file());

    put(&store, "k", "druga");
    snapshot_database(&data, "1.0.0", SnapshotReason::BeforeUpdate)
        .unwrap()
        .unwrap();
    let c = Connection::open(info.db_path()).unwrap();
    let v: String = c
        .query_row("SELECT value FROM settings WHERE key = 'k'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(v, "druga", "nowa kopia zastępuje starszą");
    // Bez plików tymczasowych.
    let names: Vec<_> = fs::read_dir(&info.dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    assert!(
        names.iter().all(|n| !n.ends_with(".tmp")),
        "pozostałości: {names:?}"
    );
}

#[test]
fn baza_nowsza_niz_program_nie_dostaje_kopii() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    drop(Store::open(data.clone()).unwrap());
    migrate_like_newer_version(&data);
    assert!(
        snapshot_database(&data, "1.0.0", SnapshotReason::BeforeUpdate)
            .unwrap()
            .is_none()
    );
}

#[test]
fn kopia_przed_migracja_z_etykieta_poprzedniej_wersji() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    data.ensure().unwrap();
    {
        // Baza w wersji 1 (dane starej wersji programu).
        let c = Connection::open(data.db_path()).unwrap();
        c.execute_batch(tp_store::schema::MIGRATIONS[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute(
            "INSERT INTO settings (key, value) VALUES ('k', 'stara')",
            [],
        )
        .unwrap();
    }
    let opened = Store::open_for_app(data.clone(), &opts("1.3.0", Some("1.2.0"))).unwrap();
    assert!(opened.restored.is_none());
    assert_eq!(opened.store.migration().from, 1);
    let snap = list_snapshots(&data);
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].label, "1.2.0");
    assert_eq!(snap[0].schema, 1);
    assert_eq!(snap[0].reason, Some(SnapshotReason::BeforeMigration));

    // Bez znanej poprzedniej wersji: `schema-<n>`.
    let dir2 = tempfile::tempdir().unwrap();
    let data2 = DataDir::new(dir2.path());
    data2.ensure().unwrap();
    {
        let c = Connection::open(data2.db_path()).unwrap();
        c.execute_batch(tp_store::schema::MIGRATIONS[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
    }
    drop(Store::open_for_app(data2.clone(), &opts("1.3.0", None)).unwrap());
    assert_eq!(list_snapshots(&data2)[0].label, "schema-1");
}

#[test]
fn ten_sam_schemat_po_powrocie_zostawia_zmiany() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    let store = Store::open(data.clone()).unwrap();
    put(&store, "k", "przed");
    snapshot_database(&data, "1.2.0", SnapshotReason::BeforeUpdate).unwrap();
    // Zmiana w „nowej” wersji o tym samym schemacie.
    put(&store, "k", "po");
    drop(store);

    let opened = Store::open_for_app(data.clone(), &opts("1.2.0", None)).unwrap();
    assert!(opened.restored.is_none(), "bez przywracania");
    assert_eq!(opened.store.setting("k").unwrap().as_deref(), Some("po"));
    assert!(rolled_back_dirs(&data).is_empty());
}

#[test]
fn powrot_po_migracji_przywraca_kopie_i_odklada_nowsza_baze() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    let store = Store::open(data.clone()).unwrap();
    put(&store, "k", "dane wersji 1.2.0");
    snapshot_database(&data, "1.2.0", SnapshotReason::BeforeUpdate).unwrap();
    // Nowsza wersja: zmiany użytkownika i migracja schematu.
    put(&store, "k", "zmiana w 1.3.0");
    drop(store);
    migrate_like_newer_version(&data);

    // Starsza wersja sama nie otworzy bazy…
    assert!(matches!(
        Store::open(data.clone()),
        Err(Error::SchemaTooNew { .. })
    ));
    // …ale przy starcie programu przywraca swoją kopię.
    let opened = Store::open_for_app(data.clone(), &opts("1.2.0", None)).unwrap();
    let report = opened.restored.expect("przywrócono kopię");
    assert_eq!(report.restored.label, "1.2.0");
    assert_eq!(report.replaced_schema, SCHEMA_VERSION + 1);
    assert_eq!(
        opened.store.setting("k").unwrap().as_deref(),
        Some("dane wersji 1.2.0")
    );
    assert_eq!(user_version(&data.db_path()), SCHEMA_VERSION);

    // Zmiany z nowszej wersji nie znikają: `rolled-back-<czas>\`.
    let preserved = report.preserved.expect("odłożona baza");
    assert_eq!(rolled_back_dirs(&data), vec![preserved.clone()]);
    let c = Connection::open(preserved.join("teacherplay.db")).unwrap();
    let v: String = c
        .query_row("SELECT value FROM settings WHERE key = 'k'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(v, "zmiana w 1.3.0");
    drop(c);
    let info = list_snapshots(&data)
        .into_iter()
        .find(|s| s.dir == preserved)
        .unwrap();
    assert!(info.is_rolled_back());
    assert_eq!(info.schema, SCHEMA_VERSION + 1);
    assert_eq!(info.reason, Some(SnapshotReason::RolledBack));
    // Kopia, z której przywrócono, zostaje (kolejny powrót, ponowna aktualizacja).
    assert!(data
        .snapshots_dir()
        .join("1.2.0")
        .join("teacherplay.db")
        .is_file());
    // Odłożona baza nigdy nie jest punktem przywracania.
    assert_eq!(
        find_restore_point(&data, "x", u32::MAX).unwrap().label,
        "1.2.0"
    );

    // Następny start: baza jest już w dobrym schemacie – bez kolejnego przywracania.
    drop(opened.store);
    let again = Store::open_for_app(data.clone(), &opts("1.2.0", None)).unwrap();
    assert!(again.restored.is_none());
    assert_eq!(rolled_back_dirs(&data).len(), 1);
}

#[test]
fn brak_pasujacej_kopii_nie_zmienia_bazy() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    let store = Store::open(data.clone()).unwrap();
    put(&store, "k", "v");
    drop(store);
    migrate_like_newer_version(&data);
    // Kopia w zbyt nowym schemacie też się nie nadaje.
    snapshot_like(&data, "1.3.0", SCHEMA_VERSION + 1);

    let err = Store::open_for_app(data.clone(), &opts("1.2.0", None)).unwrap_err();
    assert!(matches!(err, Error::SchemaTooNew { found, supported }
        if found == SCHEMA_VERSION + 1 && supported == SCHEMA_VERSION));
    assert_eq!(user_version(&data.db_path()), SCHEMA_VERSION + 1);
    assert!(rolled_back_dirs(&data).is_empty());
}

/// Kopia z dowolnym schematem (bez opisu – czas z daty pliku).
fn snapshot_like(data: &DataDir, label: &str, schema: u32) {
    let dir = data.snapshots_dir().join(label);
    fs::create_dir_all(&dir).unwrap();
    let c = Connection::open(dir.join("teacherplay.db")).unwrap();
    c.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
        .unwrap();
    c.pragma_update(None, "user_version", schema).unwrap();
}

#[test]
fn wybor_kopii_do_przywrocenia() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    data.ensure().unwrap();
    snapshot_like(&data, "1.0.0", 1);
    snapshot_like(&data, "1.1.0", SCHEMA_VERSION);
    snapshot_like(&data, "9.0.0", SCHEMA_VERSION + 5);
    fs::create_dir_all(data.snapshots_dir().join("pusty")).unwrap();
    fs::write(
        data.snapshots_dir().join("pusty").join("teacherplay.db"),
        b"nie baza",
    )
    .unwrap();

    // Dokładna etykieta wygrywa, jeśli schemat pasuje.
    assert_eq!(
        find_restore_point(&data, "1.0.0", SCHEMA_VERSION)
            .unwrap()
            .label,
        "1.0.0"
    );
    // Inaczej najwyższy pasujący schemat.
    assert_eq!(
        find_restore_point(&data, "2.0.0", SCHEMA_VERSION)
            .unwrap()
            .label,
        "1.1.0"
    );
    // Etykieta z za nowym schematem nie jest brana.
    assert_eq!(
        find_restore_point(&data, "9.0.0", SCHEMA_VERSION)
            .unwrap()
            .label,
        "1.1.0"
    );
    assert!(find_restore_point(&data, "1.0.0", 0).is_none());
    // Plik, który nie jest bazą, jest pomijany.
    assert!(list_snapshots(&data).iter().all(|s| s.label != "pusty"));
}

#[test]
fn baza_uzywana_przez_inny_proces_nie_jest_podmieniana() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    let store = Store::open(data.clone()).unwrap();
    put(&store, "k", "v");
    snapshot_database(&data, "1.2.0", SnapshotReason::BeforeUpdate).unwrap();
    drop(store);
    migrate_like_newer_version(&data);

    // Inny „proces” trzyma bazę z otwartą transakcją odczytu i niescalonym WAL.
    let other = Connection::open(data.db_path()).unwrap();
    other.pragma_update(None, "journal_mode", "WAL").unwrap();
    other
        .execute_batch("INSERT INTO settings (key, value) VALUES ('w', 'wal');")
        .unwrap();
    other
        .execute_batch("BEGIN; SELECT COUNT(*) FROM settings;")
        .unwrap();

    let err = Store::open_for_app(data.clone(), &opts("1.2.0", None)).unwrap_err();
    assert!(
        matches!(err, Error::DatabaseInUse | Error::Io { .. }),
        "{err:?}"
    );
    drop(other);
    // Baza nietknięta (nowsza), dane z WAL na miejscu.
    let c = Connection::open(data.db_path()).unwrap();
    let v: String = c
        .query_row("SELECT value FROM settings WHERE key = 'w'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(v, "wal");
    assert_eq!(user_version(&data.db_path()), SCHEMA_VERSION + 1);
}

/// Przegląd Fazy 7, W3: kopia sprzed migracji (schemat starej wersji) nie może zostać
/// zastąpiona kopią o tej samej etykiecie, ale wyższym schemacie – inaczej starsza wersja
/// nie ma do czego wrócić (`SchemaTooNew` bez punktu przywracania).
#[test]
fn kopia_o_nizszym_schemacie_nie_jest_zastepowana() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    data.ensure().unwrap();
    {
        // Baza „wersji 0.1.0” w schemacie 1.
        let c = Connection::open(data.db_path()).unwrap();
        c.execute_batch(tp_store::schema::MIGRATIONS[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute_batch("INSERT INTO settings (key, value) VALUES ('k', 'z 0.1.0');")
            .unwrap();
    }
    let store = Store::open_with_snapshot(data.clone(), "0.1.0").unwrap();
    let old = data.snapshots_dir().join("0.1.0").join("teacherplay.db");
    assert_eq!(user_version(&old), 1);

    // Druga kopia z tą samą etykietą z bazy już zmigrowanej (np. ponowny start po
    // częściowej migracji albo błędna etykieta).
    put(&store, "k", "po migracji");
    let info = snapshot_database(&data, "0.1.0", SnapshotReason::BeforeUpdate)
        .unwrap()
        .unwrap();
    assert_eq!(info.label, format!("0.1.0-s{SCHEMA_VERSION}"));
    assert_eq!(info.schema, SCHEMA_VERSION);
    assert_eq!(user_version(&old), 1, "kopia sprzed migracji nadpisana");
    // Ta sama etykieta i schemat – zwykłe zastąpienie, bez kolejnych katalogów.
    let again = snapshot_database(&data, "0.1.0", SnapshotReason::BeforeUpdate)
        .unwrap()
        .unwrap();
    assert_eq!(again.label, info.label);

    // Powrót do 0.1.0 (obsługuje schemat 1): jest kopia z jej danymi.
    let point = find_restore_point(&data, "0.1.0", 1).expect("punkt powrotu dla 0.1.0");
    assert_eq!((point.label.as_str(), point.schema), ("0.1.0", 1));
    let c = Connection::open(point.db_path()).unwrap();
    let v: String = c
        .query_row("SELECT value FROM settings WHERE key = 'k'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(v, "z 0.1.0");
    // Program w bieżącym schemacie dostaje kopię `-s<n>` (najwyższy pasujący schemat).
    let newest = find_restore_point(&data, "9.9.9", SCHEMA_VERSION).unwrap();
    assert_eq!(newest.label, info.label);
}
