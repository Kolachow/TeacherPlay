//! Otwieranie bazy, ustawienia połączenia i migracje.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::error::{Error, Result};
use crate::paths::DataDir;
use crate::schema::{MIGRATIONS, SCHEMA_VERSION};
use crate::snapshot;

/// Wynik migracji przy otwarciu bazy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MigrationOutcome {
    /// Wersja schematu przed otwarciem (0 = nowa baza).
    pub from: u32,
    /// Wersja schematu po migracji (= [`SCHEMA_VERSION`]).
    pub to: u32,
}

impl MigrationOutcome {
    pub fn migrated(&self) -> bool {
        self.from != self.to
    }
}

/// Ustawienia [`Store::open_for_app`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppOpenOptions {
    /// Wersja uruchomionego programu (preferowana kopia przy przywracaniu).
    pub app_version: String,
    /// Etykieta kopii przed migracją: wersja programu, której dane są w bazie (poprzednia
    /// wersja po aktualizacji). `None` → `schema-<n>`.
    pub pre_migration_label: Option<String>,
}

/// Wynik [`Store::open_for_app`].
#[derive(Debug)]
pub struct Opened {
    pub store: Store,
    /// Przywrócono kopię (baza była w nowszym schemacie).
    pub restored: Option<snapshot::RestoreReport>,
}

/// Otwarta baza programu wraz z katalogiem danych.
///
/// Moduły kolejnych zadań (komendy, sesja, playlisty) dopisują własne `impl Store`
/// albo korzystają z [`Store::conn`] / [`Store::conn_mut`] (transakcje).
#[derive(Debug)]
pub struct Store {
    conn: Connection,
    dirs: DataDir,
    migration: MigrationOutcome,
    /// Maksymalna liczba kroków cofania na playlistę (patrz [`crate::history`]).
    pub(crate) history_limit: usize,
}

impl Store {
    /// Otwiera (lub tworzy) bazę w katalogu danych i migruje schemat do [`SCHEMA_VERSION`].
    pub fn open(dirs: DataDir) -> Result<Self> {
        Self::open_inner(dirs, None)
    }

    /// Jak [`Store::open`], ale gdy istniejąca baza wymaga migracji, najpierw zapisuje jej
    /// kopię w `snapshots\<label>\teacherplay.db` (zastępuje starszą kopię o tej nazwie, ale
    /// nigdy kopii o niższym schemacie – patrz [`crate::snapshot`]). `label` = wersja
    /// programu, której dane są w bazie.
    pub fn open_with_snapshot(dirs: DataDir, label: &str) -> Result<Self> {
        Self::open_inner(dirs, Some(&|_| label.to_owned()))
    }

    /// Otwarcie bazy przy starcie programu (PLAN.md §4.3):
    /// - przed migracją – kopia `snapshots\<pre_migration_label>\` (albo
    ///   `snapshots\schema-<n>\`, gdy poprzednia wersja nie jest znana);
    /// - baza w nowszym schemacie (`SchemaTooNew`, np. po powrocie do poprzedniej wersji)
    ///   → przywrócenie kopii, którą ta wersja umie otworzyć (najpierw
    ///   `snapshots\<app_version>\`); bieżąca baza zostaje odłożona do
    ///   `snapshots\rolled-back-<czas>\`. Bez takiej kopii – błąd `SchemaTooNew`, nic nie
    ///   jest zmieniane.
    pub fn open_for_app(dirs: DataDir, opts: &AppOpenOptions) -> Result<Opened> {
        let label = |schema: u32| match &opts.pre_migration_label {
            Some(l) => l.clone(),
            None => format!("schema-{schema}"),
        };
        match Self::open_inner(dirs.clone(), Some(&label)) {
            Ok(store) => Ok(Opened {
                store,
                restored: None,
            }),
            Err(Error::SchemaTooNew { found, supported }) => {
                let Some(point) = snapshot::find_restore_point(&dirs, &opts.app_version, supported)
                else {
                    return Err(Error::SchemaTooNew { found, supported });
                };
                let report = snapshot::restore_snapshot(&dirs, &point)?;
                // Przywrócona kopia jest już w `snapshots\` – bez ponownej kopii.
                let store = Self::open(dirs)?;
                Ok(Opened {
                    store,
                    restored: Some(report),
                })
            }
            Err(e) => Err(e),
        }
    }

    fn open_inner(dirs: DataDir, snapshot_label: Option<&dyn Fn(u32) -> String>) -> Result<Self> {
        dirs.ensure()?;
        let mut conn = Connection::open(dirs.db_path())?;
        configure(&conn)?;
        let current = schema_version(&conn)?;
        if let Some(label) = snapshot_label {
            if current > 0 && current < SCHEMA_VERSION {
                snapshot::write_snapshot(
                    &conn,
                    &dirs,
                    &label(current),
                    current,
                    snapshot::SnapshotReason::BeforeMigration,
                )?;
            }
        }
        let migration = migrate(&mut conn)?;
        let store = Self {
            conn,
            dirs,
            migration,
            history_limit: crate::history::HISTORY_LIMIT,
        };
        // Pliki po przerwanym usuwaniu nagrania (przegląd Fazy 7, D5).
        crate::library::recover_library_trash(&store);
        Ok(store)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn dirs(&self) -> &DataDir {
        &self.dirs
    }

    /// Co zrobiła migracja przy otwarciu.
    pub fn migration(&self) -> MigrationOutcome {
        self.migration
    }

    /// Spójna kopia bazy do pliku (`VACUUM INTO`); plik docelowy nie może istnieć.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        backup(&self.conn, path)
    }
}

/// Ustawienia połączenia: WAL, klucze obce, czekanie na blokadę.
fn configure(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

/// Wersja schematu zapisana w bazie (`PRAGMA user_version`).
pub fn schema_version(conn: &Connection) -> Result<u32> {
    let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    u32::try_from(v).map_err(|_| Error::InvalidData(format!("user_version = {v}")))
}

/// Stosuje brakujące migracje w jednej transakcji: baza ma po migracji albo stary, albo
/// docelowy schemat, nigdy pośredni (przegląd Fazy 7, W3 – pośredni schemat zastępował
/// kopię sprzed migracji i starsza wersja traciła punkt powrotu).
pub fn migrate(conn: &mut Connection) -> Result<MigrationOutcome> {
    let from = schema_version(conn)?;
    if from > SCHEMA_VERSION {
        return Err(Error::SchemaTooNew {
            found: from,
            supported: SCHEMA_VERSION,
        });
    }
    if from == SCHEMA_VERSION {
        return Ok(MigrationOutcome { from, to: from });
    }
    // Przebudowa tabel (migracja 2) wymaga wyłączonych kluczy obcych – inaczej DROP TABLE
    // rodzica usunąłby kaskadowo wiersze dzieci. PRAGMA nie działa wewnątrz transakcji,
    // więc przełączamy ją na czas całej migracji, a spójność sprawdza `foreign_key_check`.
    let fk_on: bool = conn.pragma_query_value(None, "foreign_keys", |r| r.get(0))?;
    if fk_on {
        conn.pragma_update(None, "foreign_keys", false)?;
    }
    let result = apply_migrations(conn, from, MIGRATIONS);
    if fk_on {
        conn.pragma_update(None, "foreign_keys", true)?;
    }
    result?;
    Ok(MigrationOutcome {
        from,
        to: SCHEMA_VERSION,
    })
}

/// Migracje `from + 1 ..= migrations.len()` w jednej transakcji (DDL w SQLite jest
/// transakcyjne). Błąd którejkolwiek wycofuje wszystkie, łącznie z `user_version`.
fn apply_migrations(conn: &mut Connection, from: u32, migrations: &[&str]) -> Result<()> {
    let tx = conn.transaction()?;
    for (i, sql) in migrations.iter().enumerate().skip(from as usize) {
        tx.execute_batch(sql)?;
        let broken = tx.prepare("PRAGMA foreign_key_check")?.exists([])?;
        if broken {
            return Err(Error::InvalidData(format!(
                "migracja {} narusza klucze obce",
                i + 1
            )));
        }
        tx.pragma_update(None, "user_version", i as u32 + 1)?;
    }
    tx.commit()?;
    Ok(())
}

fn backup(conn: &Connection, path: &Path) -> Result<()> {
    let target = path
        .to_str()
        .ok_or_else(|| Error::InvalidData(format!("ścieżka nie jest UTF-8: {path:?}")))?;
    conn.execute("VACUUM INTO ?1", [target])?;
    Ok(())
}

/// Bieżący czas w milisekundach uniksowych (kolumny `*_at`).
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(conn: &Connection) -> Vec<String> {
        let mut st = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn nowa_baza_ma_pelny_schemat() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(DataDir::new(dir.path())).unwrap();
        assert_eq!(
            store.migration(),
            MigrationOutcome {
                from: 0,
                to: SCHEMA_VERSION
            }
        );
        assert_eq!(schema_version(store.conn()).unwrap(), SCHEMA_VERSION);
        let t = tables(store.conn());
        for name in [
            "detail_item",
            "detail_list",
            "marker",
            "media",
            "part_note",
            "playlist",
            "playlist_item",
            "segment_override",
            "session_state",
            "settings",
            "undo_log",
        ] {
            assert!(t.iter().any(|x| x == name), "brak tabeli {name}: {t:?}");
        }
        let mode: String = store
            .conn()
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        let fk: i64 = store
            .conn()
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }

    #[test]
    fn ponowne_otwarcie_nie_migruje() {
        let dir = tempfile::tempdir().unwrap();
        drop(Store::open(DataDir::new(dir.path())).unwrap());
        let store = Store::open(DataDir::new(dir.path())).unwrap();
        assert!(!store.migration().migrated());
    }

    #[test]
    fn nowszy_schemat_jest_odrzucany() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = Store::open(DataDir::new(dir.path())).unwrap();
            store
                .conn()
                .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }
        let err = Store::open(DataDir::new(dir.path())).unwrap_err();
        assert!(matches!(
            err,
            Error::SchemaTooNew { found, supported } if found == SCHEMA_VERSION + 1 && supported == SCHEMA_VERSION
        ));
    }

    #[test]
    fn migracja_nieudana_jest_wycofana() {
        // Baza z tabelą „media” przed migracją 1 – CREATE TABLE się nie uda, wersja zostaje 0.
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE media (x INTEGER);")
            .unwrap();
        assert!(migrate(&mut conn).is_err());
        assert_eq!(schema_version(&conn).unwrap(), 0);
        assert!(!tables(&conn).iter().any(|t| t == "playlist"));
    }

    #[test]
    fn kilka_migracji_w_jednej_transakcji() {
        // Druga z brakujących migracji się nie udaje – pierwsza też musi zostać wycofana
        // (przegląd Fazy 7, W3: wcześniej baza zostawała w schemacie pośrednim).
        let migrations = [
            "CREATE TABLE a (x INTEGER);",
            "CREATE TABLE b (x INTEGER); INSERT INTO brak_tabeli VALUES (1);",
        ];
        let mut conn = Connection::open_in_memory().unwrap();
        assert!(apply_migrations(&mut conn, 0, &migrations).is_err());
        assert_eq!(schema_version(&conn).unwrap(), 0);
        let t = tables(&conn);
        assert!(!t.iter().any(|t| t == "a" || t == "b"), "{t:?}");

        // Obie poprawne – jedna transakcja kończy się docelową wersją.
        let ok = ["CREATE TABLE a (x INTEGER);", "CREATE TABLE b (x INTEGER);"];
        apply_migrations(&mut conn, 0, &ok).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 2);
    }

    #[test]
    fn migracja_2_zachowuje_dane_i_nie_uzywa_ponownie_id() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        data.ensure().unwrap();
        {
            // Baza w wersji 1 z danymi.
            let conn = Connection::open(data.db_path()).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            conn.execute_batch(
                "INSERT INTO media (id, sha256, ext, original_name, size_bytes, added_at)
                     VALUES (1, printf('%064d', 1), 'mp3', 'a.mp3', 1, 0);
                 INSERT INTO playlist (id, name, created_at, updated_at) VALUES (1, 'P', 0, 0);
                 INSERT INTO playlist_item (id, playlist_id, media_id, position, created_at)
                     VALUES (3, 1, 1, 0, 0), (5, 1, 1, 1, 0);
                 INSERT INTO segment_override (item_id, at_frame, action) VALUES (5, 10, 'skip');
                 INSERT INTO marker (id, item_id, at_frame, label) VALUES (8, 5, 20, 'Zadanie');",
            )
            .unwrap();
        }
        let store = Store::open_with_snapshot(data.clone(), "0.1.0").unwrap();
        assert_eq!(
            store.migration(),
            MigrationOutcome {
                from: 1,
                to: SCHEMA_VERSION
            }
        );
        assert!(data
            .snapshots_dir()
            .join("0.1.0")
            .join("teacherplay.db")
            .exists());
        let conn = store.conn();
        let fk: i64 = conn
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1, "klucze obce włączone z powrotem");
        let n = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(n("SELECT COUNT(*) FROM playlist_item"), 2);
        assert_eq!(
            n("SELECT COUNT(*) FROM segment_override WHERE item_id = 5"),
            1
        );
        assert_eq!(
            n("SELECT COUNT(*) FROM marker WHERE id = 8 AND item_id = 5"),
            1
        );

        // AUTOINCREMENT: po usunięciu wiersza o największym id nowy wiersz dostaje większe.
        conn.execute("DELETE FROM marker WHERE id = 8", []).unwrap();
        conn.execute(
            "INSERT INTO marker (item_id, at_frame, label) VALUES (5, 1, 'x')",
            [],
        )
        .unwrap();
        assert!(conn.last_insert_rowid() > 8);
        conn.execute("DELETE FROM playlist_item WHERE id = 5", [])
            .unwrap();
        assert_eq!(
            n("SELECT COUNT(*) FROM marker"),
            0,
            "kaskada działa po przebudowie"
        );
        conn.execute(
            "INSERT INTO playlist_item (playlist_id, media_id, created_at) VALUES (1, 1, 0)",
            [],
        )
        .unwrap();
        assert!(conn.last_insert_rowid() > 5);
    }

    #[test]
    fn nowa_baza_bez_kopii() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let _store = Store::open_with_snapshot(data.clone(), "1.0.0").unwrap();
        // Nowa baza (wersja 0) nie dostaje kopii; brak migracji = brak kopii.
        assert!(!data.snapshots_dir().join("1.0.0").exists());
        drop(_store);
        let _again = Store::open_with_snapshot(data.clone(), "1.0.0").unwrap();
        assert!(!data.snapshots_dir().join("1.0.0").exists());
    }
}
