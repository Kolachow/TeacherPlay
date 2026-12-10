//! Ograniczenia schematu: kaskady, CHECK-i i zapis `PauseOverride` przez ramkę źródła.

use rusqlite::{params, Connection};
use tp_core::{PauseAction, PauseOverride};
use tp_store::schema::{pause_override_from_columns, pause_override_to_columns};
use tp_store::{DataDir, Store};

fn setup() -> (tempfile::TempDir, Store, i64, i64) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(DataDir::new(dir.path())).unwrap();
    let src = dir.path().join("a.mp3");
    std::fs::write(&src, b"ID3 dane").unwrap();
    let media = store.import_file(&src).unwrap().media;
    let conn = store.conn();
    conn.execute(
        "INSERT INTO playlist (name, created_at, updated_at) VALUES ('Lekcja', 0, 0)",
        [],
    )
    .unwrap();
    let pl = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO playlist_item (playlist_id, media_id, created_at) VALUES (?1, ?2, 0)",
        params![pl, media.id.0],
    )
    .unwrap();
    let item = conn.last_insert_rowid();
    (dir, store, pl, item)
}

fn insert_override(conn: &Connection, item: i64, o: &PauseOverride) -> rusqlite::Result<usize> {
    let (at, action, len) = pause_override_to_columns(o).unwrap();
    conn.execute(
        "INSERT INTO segment_override (item_id, at_frame, action, length_ms) VALUES (?1, ?2, ?3, ?4)",
        params![item, at, action, len],
    )
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn zmiany_pauz_zapisane_przez_ramke_zrodla() {
    let (_d, store, _pl, item) = setup();
    let conn = store.conn();
    let overrides = [
        PauseOverride {
            at: 44_100,
            action: PauseAction::Skip,
        },
        PauseOverride {
            at: 1_000_000,
            action: PauseAction::Length { ms: 2_500 },
        },
    ];
    for o in &overrides {
        insert_override(conn, item, o).unwrap();
    }
    // Dwie zmiany w tym samym miejscu tej samej pozycji są niedozwolone.
    assert!(insert_override(conn, item, &overrides[0]).is_err());

    let mut st = conn
        .prepare("SELECT at_frame, action, length_ms FROM segment_override WHERE item_id = ?1 ORDER BY at_frame")
        .unwrap();
    let read: Vec<PauseOverride> = st
        .query_map([item], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
            ))
        })
        .unwrap()
        .map(|r| {
            let (at, a, l) = r.unwrap();
            pause_override_from_columns(at, &a, l).unwrap()
        })
        .collect();
    assert_eq!(read, overrides);
}

#[test]
fn check_odrzuca_bledne_wiersze() {
    let (_d, store, pl, item) = setup();
    let conn = store.conn();
    let bad_overrides = [
        "INSERT INTO segment_override (item_id, at_frame, action, length_ms) VALUES (?1, 1, 'skip', 5)",
        "INSERT INTO segment_override (item_id, at_frame, action, length_ms) VALUES (?1, 1, 'length', NULL)",
        "INSERT INTO segment_override (item_id, at_frame, action, length_ms) VALUES (?1, -1, 'skip', NULL)",
        "INSERT INTO segment_override (item_id, at_frame, action, length_ms) VALUES (?1, 1, 'mute', NULL)",
        "INSERT INTO marker (item_id, at_frame, label, color) VALUES (?1, 1, 'x', 16777216)",
        "INSERT INTO marker (item_id, at_frame, label, color) VALUES (?1, 'abc', 'x', NULL)",
    ];
    for sql in bad_overrides {
        assert!(conn.execute(sql, [item]).is_err(), "przeszło: {sql}");
    }
    assert!(conn
        .execute(
            "INSERT INTO undo_log (playlist_id, seq, undone, label, payload, created_at) VALUES (?1, 1, 2, 'x', '{}', 0)",
            [pl],
        )
        .is_err());
    // Nieistniejąca pozycja playlisty – klucz obcy.
    assert!(conn
        .execute("INSERT INTO marker (item_id, at_frame) VALUES (999, 1)", [],)
        .is_err());
}

#[test]
fn usuniecie_playlisty_kasuje_jej_dane_ale_nie_nagranie() {
    let (_d, store, pl, item) = setup();
    let conn = store.conn();
    insert_override(
        conn,
        item,
        &PauseOverride {
            at: 10,
            action: PauseAction::Skip,
        },
    )
    .unwrap();
    conn.execute(
        "INSERT INTO marker (item_id, at_frame, label, color) VALUES (?1, 500, 'Zadanie 2a', 16711680)",
        [item],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO undo_log (playlist_id, seq, label, payload, created_at) VALUES (?1, 1, 'x', '{}', 0)",
        [pl],
    )
    .unwrap();

    conn.execute("DELETE FROM playlist WHERE id = ?1", [pl])
        .unwrap();
    for t in ["playlist_item", "segment_override", "marker", "undo_log"] {
        assert_eq!(count(conn, t), 0, "{t}");
    }
    assert_eq!(count(conn, "media"), 1);
}
