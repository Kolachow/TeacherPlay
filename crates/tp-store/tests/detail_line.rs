//! Linia szczegółowa jako sekwencja części i zapisane listy fragmentów (PLAN.md §13):
//! migracja z 1.0, komendy z cofaniem (także po ponownym otwarciu bazy), brakujące nagrania,
//! plan odtwarzania, `.tpplaylist`. Wszystko w katalogach tymczasowych.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use sha2::{Digest, Sha256};
use tp_core::{FrameRange, PlayFrom, SkipReason, StartMarker, DEFAULT_GAP_MS};
use tp_store::schema::MIGRATIONS;
use tp_store::snapshot::{find_restore_point, restore_snapshot};
use tp_store::{
    next_detail_list_number, AppOpenOptions, Command, CommandKind, DataDir, DetailListId, Edit,
    Error, ExportMode, ImportLimits, ImportWarning, MediaHistory, MediaId, MediaInfo,
    NewDetailPart, PlaylistId, RecordingState, Store, SCHEMA_VERSION,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

// ---------------------------------------------------------------------------------------------
// Narzędzia
// ---------------------------------------------------------------------------------------------

struct Env {
    data: DataDir,
    store: Store,
    // Ostatnie pole: pola są zwalniane w kolejności deklaracji, więc sklep (otwarta
    // baza SQLite) musi się zamknąć przed usunięciem katalogu tymczasowego (Windows).
    dir: tempfile::TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path().join("dane"));
    let store = Store::open(data.clone()).unwrap();
    Env { dir, data, store }
}

impl Env {
    fn media(&self, name: &str, data: &[u8]) -> MediaId {
        let src = self.dir.path().join("zrodla");
        std::fs::create_dir_all(&src).unwrap();
        let p = src.join(name);
        std::fs::write(&p, data).unwrap();
        self.store.import_file(&p).unwrap().media.id
    }

    fn reopen(&mut self) {
        let fresh = Store::open(self.data.clone()).unwrap();
        self.store = fresh;
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

fn hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn r(start: u64, end: u64) -> FrameRange {
    FrameRange::new(start, end).unwrap()
}

/// Porównywalny stan: robocza linia (hash, zakres, przerwa, znacznik) i listy (nazwa, linia).
type LineState = Vec<(String, u64, u64, u32, Option<u64>)>;

#[derive(Debug, PartialEq, Eq, Clone)]
struct State {
    line: LineState,
    lists: Vec<(String, LineState)>,
}

fn line_state(line: &tp_core::DetailLine) -> LineState {
    line.items
        .iter()
        .map(|i| {
            let start = line.start.filter(|m| m.item == i.id).map(|m| m.at);
            (
                i.recording.as_str()[..8].to_owned(),
                i.range.start,
                i.range.end,
                i.gap_after_ms,
                start,
            )
        })
        .collect()
}

fn state(store: &Store, pl: PlaylistId) -> State {
    State {
        line: line_state(&store.detail_line(pl).unwrap()),
        lists: store
            .detail_lists(pl)
            .unwrap()
            .into_iter()
            .map(|l| (l.name, line_state(&l.line)))
            .collect(),
    }
}

fn ids(store: &Store, pl: PlaylistId) -> Vec<tp_core::DetailItemId> {
    store
        .detail_line(pl)
        .unwrap()
        .items
        .iter()
        .map(|i| i.id)
        .collect()
}

fn lists(store: &Store, pl: PlaylistId) -> Vec<DetailListId> {
    store
        .detail_lists(pl)
        .unwrap()
        .iter()
        .map(|l| l.id)
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Migracja z bazy 1.0
// ---------------------------------------------------------------------------------------------

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Baza w formacie 1.0: schemat 2 zbudowany wydanymi migracjami 1–2 (wydanych migracji się
/// nie zmienia, więc to dokładnie schemat 1.0.x) i dane zapisane tak, jak zapisuje je 1.0
/// (w tym krok historii w formacie `payload` v1 i stan sesji z fragmentem linii).
fn make_v1_0_database(data: &DataDir) {
    data.ensure().unwrap();
    std::fs::write(
        data.library_dir().join(format!("{SHA_A}.mp3")),
        b"ID3 lekcja",
    )
    .unwrap();
    let c = Connection::open(data.db_path()).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.execute_batch(MIGRATIONS[0]).unwrap();
    c.execute_batch(MIGRATIONS[1]).unwrap();
    c.pragma_update(None, "user_version", 2).unwrap();
    c.execute_batch(&format!(
        r#"
        INSERT INTO media (id, sha256, ext, original_name, size_bytes, duration_ms, sample_rate,
                           channels, added_at)
            VALUES (1, '{SHA_A}', 'mp3', 'Lekcja 1.mp3', 10, 60000, 44100, 2, 1);
        INSERT INTO playlist (id, name, position, created_at, updated_at)
            VALUES (1, 'Tydzień 1', 0, 1, 1);
        INSERT INTO playlist_item (id, playlist_id, media_id, position, title, created_at)
            VALUES (1, 1, 1, 0, 'Dialog', 1);
        INSERT INTO segment_override (item_id, at_frame, action, length_ms)
            VALUES (1, 88200, 'length', 2500);
        INSERT INTO marker (id, item_id, at_frame, label, color)
            VALUES (1, 1, 44100, 'Zadanie 2a', NULL);
        INSERT INTO undo_log (playlist_id, seq, undone, label, payload, created_at)
            VALUES (1, 1, 0, 'marker-add',
                    '{{"v":1,"changes":[{{"op":"marker_insert","marker":{{"id":1,"item":1,"at":44100,"label":"Zadanie 2a","color":null}}}}]}}',
                    1);
        INSERT INTO session_state (key, value) VALUES
            ('format', '1'), ('clean_exit', '1'), ('playlist', '1'),
            ('files', '{{"panel":[{{"media":1,"item":1}}],"selected":{{"media":1,"item":1}}}}'),
            ('detail', '{{"at_ms":5000}}');
        "#
    ))
    .unwrap();
}

fn user_version(path: &Path) -> u32 {
    let c = Connection::open(path).unwrap();
    c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .unwrap() as u32
}

fn has_table(path: &Path, name: &str) -> bool {
    let c = Connection::open(path).unwrap();
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn migracja_bazy_1_0_z_kopia_i_powrot_do_1_0() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    make_v1_0_database(&data);

    let opts = AppOpenOptions {
        app_version: "1.1.0".into(),
        pre_migration_label: Some("1.0.1".into()),
    };
    let opened = Store::open_for_app(data.clone(), &opts).unwrap();
    assert!(opened.restored.is_none());
    let mut store = opened.store;
    assert_eq!(store.migration().from, 2);
    assert_eq!(store.migration().to, SCHEMA_VERSION);
    assert_eq!(SCHEMA_VERSION, 4);

    // Kopia sprzed migracji: schemat 1.0 z danymi.
    let copy = data.snapshots_dir().join("1.0.1").join("teacherplay.db");
    assert_eq!(user_version(&copy), 2);
    assert!(!has_table(&copy, "detail_item"));
    {
        let c = Connection::open(&copy).unwrap();
        let label: String = c
            .query_row("SELECT label FROM marker WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(label, "Zadanie 2a");
    }

    // Dane 1.0 bez zmian, linia i listy puste.
    let pl = PlaylistId(1);
    let items = store.items(pl).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title.as_deref(), Some("Dialog"));
    assert_eq!(store.pause_overrides(items[0].id).unwrap().len(), 1);
    assert_eq!(store.markers(items[0].id).unwrap()[0].label, "Zadanie 2a");
    assert!(store.detail_line(pl).unwrap().is_empty());
    assert!(store.detail_lists(pl).unwrap().is_empty());
    // Historia z 1.0 działa po migracji.
    assert_eq!(store.history_status(pl).unwrap().undo_steps, 1);
    store.undo(pl).unwrap().unwrap();
    assert!(store.markers(items[0].id).unwrap().is_empty());
    store.redo(pl).unwrap().unwrap();
    assert_eq!(store.markers(items[0].id).unwrap().len(), 1);

    // Fragment linii z 1.0 czeka na przejęcie; sekcja `detail` sesji przeniesiona.
    let legacy = store.legacy_detail().unwrap().expect("fragment z 1.0");
    assert_eq!(legacy.media, MediaId(1));
    assert_eq!(legacy.item, Some(items[0].id));
    assert_eq!(legacy.playlist, Some(pl));
    assert_eq!(legacy.at_ms, 5000);
    assert!(store.load_session().unwrap().state.detail.is_none());
    // UI wyznacza fragment (odcinek zawierający 5 s) i przejmuje go – bez kroku historii.
    let steps = store.history_status(pl).unwrap().undo_steps;
    let id = store
        .adopt_legacy_detail(&legacy, pl, Some(r(200_000, 260_000)))
        .unwrap()
        .expect("nowa część");
    assert_eq!(store.history_status(pl).unwrap().undo_steps, steps);
    let line = store.detail_line(pl).unwrap();
    assert_eq!(line.items.len(), 1);
    assert_eq!(line.items[0].id, id);
    assert_eq!(line.items[0].recording.as_str(), SHA_A);
    assert_eq!(line.items[0].gap_after_ms, DEFAULT_GAP_MS);
    assert!(store.legacy_detail().unwrap().is_none());
    // Kolejne otwarcie nie migruje i nie przejmuje drugi raz.
    drop(store);
    let again = Store::open_for_app(data.clone(), &opts).unwrap();
    assert!(!again.store.migration().migrated());
    assert!(again.store.legacy_detail().unwrap().is_none());
    drop(again);

    // Powrót do 1.0.x: program 1.0 zna schemat 2 – przywraca kopię sprzed migracji
    // (to robi `open_for_app` 1.0), a bazę 1.1 odkłada do `rolled-back-*`.
    let point = find_restore_point(&data, "1.0.1", 2).expect("kopia 1.0.1");
    let report = restore_snapshot(&data, &point).unwrap();
    assert_eq!(user_version(&data.db_path()), 2);
    assert!(!has_table(&data.db_path(), "detail_item"));
    {
        let c = Connection::open(data.db_path()).unwrap();
        let detail: String = c
            .query_row(
                "SELECT value FROM session_state WHERE key = 'detail'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(detail, r#"{"at_ms":5000}"#);
    }
    let preserved = report.preserved.expect("baza 1.1 odłożona");
    let c = Connection::open(preserved.join("teacherplay.db")).unwrap();
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM detail_item", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn fragment_1_0_bez_zakresu_lub_z_uszkodzonym_zapisem() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDir::new(dir.path());
    make_v1_0_database(&data);
    {
        let c = Connection::open(data.db_path()).unwrap();
        c.execute(
            "UPDATE session_state SET value = '{\"at_ms\": \"zepsute' WHERE key = 'detail'",
            [],
        )
        .unwrap();
    }
    // Uszkodzony zapis sesji nie zatrzymuje migracji; fragmentu po prostu nie ma.
    let mut store = Store::open(data.clone()).unwrap();
    assert!(store.legacy_detail().unwrap().is_none());
    store.discard_legacy_detail().unwrap();
    assert!(store.detail_line(PlaylistId(1)).unwrap().is_empty());

    // Fragment bez zakresu (UI nie umiał go wyznaczyć) – tylko usunięcie zapisu.
    let dir2 = tempfile::tempdir().unwrap();
    let data2 = DataDir::new(dir2.path());
    make_v1_0_database(&data2);
    let mut store2 = Store::open(data2).unwrap();
    let legacy = store2.legacy_detail().unwrap().unwrap();
    assert_eq!(
        store2
            .adopt_legacy_detail(&legacy, PlaylistId(1), None)
            .unwrap(),
        None
    );
    assert!(store2.legacy_detail().unwrap().is_none());
    assert!(store2.detail_line(PlaylistId(1)).unwrap().is_empty());
}

// ---------------------------------------------------------------------------------------------
// Komendy, cofanie, ponowne otwarcie
// ---------------------------------------------------------------------------------------------

#[test]
fn kazda_komenda_cofa_sie_jednym_krokiem_takze_po_ponownym_otwarciu() {
    let mut e = env();
    let a = e.media("Lekcja 1.mp3", b"ID3 lekcja pierwsza");
    let b = e.media("Lekcja 3.wav", b"RIFF lekcja trzecia");
    let pl = e.store.create_playlist("Tydzień 1").unwrap();

    let mut states = vec![state(&e.store, pl)];
    let mut kinds = Vec::new();
    let mut run = |store: &mut Store, cmd: Command| {
        let kind = cmd.kind;
        let out = store.execute(pl, cmd).unwrap();
        assert!(out.recorded, "{kind:?}");
        kinds.push(kind);
        states.push(state(store, pl));
        out
    };

    // Części z dwóch różnych nagrań.
    let out = run(&mut e.store, Command::detail_add(a, r(0, 1_000), None));
    assert!(out.affected.detail_line && !out.affected.detail_lists);
    assert_eq!(out.created_detail_items.len(), 1);
    run(&mut e.store, Command::detail_add(b, r(5_000, 9_000), None));
    run(
        &mut e.store,
        Command::detail_add_parts(
            [
                NewDetailPart::new(a, r(2_000, 3_000)).with_gap(0),
                NewDetailPart::new(b, r(9_500, 9_900)).with_gap(1_250),
            ],
            Some(1),
        ),
    );
    let i = ids(&e.store, pl);
    run(&mut e.store, Command::detail_move([i[3], i[0]], 1));
    let i = ids(&e.store, pl);
    run(&mut e.store, Command::detail_set_gap([i[2]], 3_000));
    run(
        &mut e.store,
        Command::detail_set_start(Some(StartMarker {
            item: i[1],
            at: 500,
        })),
    );
    // Przeniesienie znacznika na inną część = jeden krok.
    run(
        &mut e.store,
        Command::detail_set_start(Some(StartMarker {
            item: i[3],
            at: 6_000,
        })),
    );
    let out = run(&mut e.store, Command::detail_list_save("Fragmenty 1"));
    assert!(out.affected.detail_lists);
    let l1 = out.created_detail_lists[0];
    run(&mut e.store, Command::detail_remove([i[0]]));
    run(&mut e.store, Command::detail_list_save("Fragmenty 2"));
    let l2 = lists(&e.store, pl)[1];
    run(
        &mut e.store,
        Command::detail_list_rename(l1, "  Dialog\tlekcja 1 i 3 "),
    );
    run(&mut e.store, Command::detail_list_move(l2, 0));
    run(&mut e.store, Command::detail_clear());
    run(&mut e.store, Command::detail_add(a, r(7, 8), None));
    run(&mut e.store, Command::detail_list_replace(l2));
    run(&mut e.store, Command::detail_list_load(l1));
    run(&mut e.store, Command::detail_list_remove(l2));
    run(&mut e.store, Command::detail_set_start(None));

    // Sprawdzenia stanu końcowego.
    let last = states.last().unwrap().clone();
    assert_eq!(last.lists.len(), 1);
    assert_eq!(last.lists[0].0, "Dialoglekcja 1 i 3");
    assert_eq!(
        last.line,
        last.lists[0]
            .1
            .iter()
            .map(|x| (x.0.clone(), x.1, x.2, x.3, None))
            .collect::<Vec<_>>()
    );
    assert_eq!(states[3].line.len(), 4);
    assert_eq!(states[3].line[1].3, 0); // przerwa osobno dla każdej części
    assert_eq!(states[3].line[2].3, 1_250);

    // Restart: cofanie wszystkiego po kolei, potem ponawianie – stany jak przy wykonaniu.
    e.reopen();
    let n = kinds.len();
    assert_eq!(e.store.history_status(pl).unwrap().undo_steps, n);
    for k in (0..n).rev() {
        let out = e.store.undo(pl).unwrap().unwrap();
        assert_eq!(out.kind, kinds[k]);
        assert_eq!(state(&e.store, pl), states[k], "cofnięcie kroku {k}");
        if k == n / 2 {
            e.reopen();
        }
    }
    assert!(e.store.undo(pl).unwrap().is_none());
    e.reopen();
    for k in 0..n {
        e.store.redo(pl).unwrap().unwrap();
        assert_eq!(state(&e.store, pl), states[k + 1], "ponowienie kroku {k}");
    }
}

#[test]
fn dodanie_wielu_czesci_na_pozycje_n_jest_jednym_krokiem() {
    let mut e = env();
    let a = e.media("a.mp3", b"ID3 a");
    let b = e.media("b.mp3", b"ID3 b");
    let pl = e.store.create_playlist("P").unwrap();
    e.store
        .execute(
            pl,
            Command::detail_add_many([(b, r(0, 10)), (b, r(10, 20)), (b, r(20, 30))], None),
        )
        .unwrap();
    let before = state(&e.store, pl);
    assert_eq!(e.store.history_status(pl).unwrap().undo_steps, 1);

    // Zaznaczone części i pauzy z widma: przerwa = długość zaznaczonej pauzy za częścią
    // albo 0, gdy pauza jest odznaczona.
    let out = e
        .store
        .execute(
            pl,
            Command::detail_add_parts(
                [
                    NewDetailPart::new(a, r(100, 200)).with_gap(800),
                    NewDetailPart::new(a, r(300, 400)).with_gap(0),
                    NewDetailPart::new(a, r(500, 600)).with_gap(2_340),
                ],
                Some(1),
            ),
        )
        .unwrap();
    assert_eq!(out.kind, CommandKind::DetailAdd);
    assert_eq!(out.created_detail_items.len(), 3);
    let line = e.store.detail_line(pl).unwrap();
    let got: Vec<(u64, u32)> = line
        .items
        .iter()
        .map(|i| (i.range.start, i.gap_after_ms))
        .collect();
    assert_eq!(
        got,
        vec![
            (0, DEFAULT_GAP_MS),
            (100, 800),
            (300, 0),
            (500, 2_340),
            (10, DEFAULT_GAP_MS),
            (20, DEFAULT_GAP_MS)
        ]
    );
    assert_eq!(
        line.items[1..4].iter().map(|i| i.id).collect::<Vec<_>>(),
        out.created_detail_items
    );
    // Jeden krok Ctrl+Z, także po restarcie.
    assert_eq!(e.store.history_status(pl).unwrap().undo_steps, 2);
    e.reopen();
    e.store.undo(pl).unwrap().unwrap();
    assert_eq!(state(&e.store, pl), before);
    // Pozycja poza końcem = na końcu.
    e.store
        .execute(
            pl,
            Command::detail_add_parts([NewDetailPart::new(a, r(1, 2))], Some(99)),
        )
        .unwrap();
    assert_eq!(e.store.detail_line(pl).unwrap().items[3].range.start, 1);
}

#[test]
fn blad_w_srodku_komendy_niczego_nie_zmienia() {
    let mut e = env();
    let a = e.media("a.mp3", b"ID3 a");
    let pl = e.store.create_playlist("P").unwrap();
    e.store
        .execute(pl, Command::detail_add(a, r(0, 10), None))
        .unwrap();
    e.store.execute(pl, Command::detail_list_save("L")).unwrap();
    let before = state(&e.store, pl);
    let history = e.store.history_status(pl).unwrap();

    type Check = fn(&Error) -> bool;
    let attempts: Vec<(Command, Check)> = vec![
        // Druga edycja wskazuje nieistniejące nagranie.
        (
            Command::composite(
                CommandKind::DetailAdd,
                [
                    Edit::AddDetailItem {
                        media: a,
                        range: r(20, 30),
                        gap_after_ms: 0,
                        index: Some(0),
                    },
                    Edit::AddDetailItem {
                        media: MediaId(999),
                        range: r(20, 30),
                        gap_after_ms: 0,
                        index: None,
                    },
                ],
            ),
            |e| matches!(e, Error::MediaNotFound),
        ),
        // Przerwa ponad limit po poprawnym wyczyszczeniu linii.
        (
            Command::composite(
                CommandKind::Batch,
                [
                    Edit::ClearDetailLine,
                    Edit::AddDetailItem {
                        media: a,
                        range: r(0, 5),
                        gap_after_ms: tp_core::MAX_GAP_MS + 1,
                        index: None,
                    },
                ],
            ),
            |e| matches!(e, Error::InvalidDetailItem(_)),
        ),
        // Pusty zakres (pola publiczne – zakres z pominięciem `FrameRange::new`).
        (
            Command::detail_add(a, FrameRange { start: 9, end: 9 }, None),
            |e| matches!(e, Error::InvalidDetailItem(_)),
        ),
        // Zapis listy, potem błędna nazwa przy zmianie nazwy.
        (
            Command::composite(
                CommandKind::Batch,
                [
                    Edit::SaveDetailList { name: "X".into() },
                    Edit::RenameDetailList {
                        id: DetailListId(999),
                        name: "Y".into(),
                    },
                ],
            ),
            |e| matches!(e, Error::NotFound { .. }),
        ),
        (Command::detail_list_save(" \t "), |e| {
            matches!(e, Error::InvalidName)
        }),
        (
            Command::detail_remove([tp_core::DetailItemId(12_345)]),
            |e| matches!(e, Error::NotFound { .. }),
        ),
    ];
    for (cmd, check) in attempts {
        let err = e.store.execute(pl, cmd).unwrap_err();
        assert!(check(&err), "{err:?}");
        assert_eq!(state(&e.store, pl), before);
        assert_eq!(e.store.history_status(pl).unwrap(), history);
    }

    // Część innej playlisty i część zapisanej listy nie są częściami tej linii.
    let other = e.store.create_playlist("Inna").unwrap();
    let theirs = e
        .store
        .execute(other, Command::detail_add(a, r(0, 10), None))
        .unwrap()
        .created_detail_items[0];
    assert!(matches!(
        e.store.execute(pl, Command::detail_remove([theirs])),
        Err(Error::WrongPlaylist)
    ));
    let in_list = e.store.detail_lists(pl).unwrap()[0].line.items[0].id;
    assert!(matches!(
        e.store.execute(pl, Command::detail_set_gap([in_list], 0)),
        Err(Error::NotFound { .. })
    ));
    // Komenda bez skutku nie trafia do historii.
    let same = e.store.detail_line(pl).unwrap().items[0].clone();
    let out = e
        .store
        .execute(pl, Command::detail_set_gap([same.id], same.gap_after_ms))
        .unwrap();
    assert!(!out.recorded);
    let l = lists(&e.store, pl)[0];
    assert!(
        !e.store
            .execute(pl, Command::detail_list_replace(l))
            .unwrap()
            .recorded
    );
    assert!(
        !e.store
            .execute(pl, Command::detail_list_load(l))
            .unwrap()
            .recorded
    );
    assert_eq!(e.store.history_status(pl).unwrap(), history);
}

#[test]
fn zapisana_lista_jest_kopia_a_nazwy_sa_porzadkowane() {
    let mut e = env();
    let a = e.media("a.mp3", b"ID3 a");
    let pl = e.store.create_playlist("P").unwrap();
    e.store
        .execute(pl, Command::detail_add(a, r(0, 10), None))
        .unwrap();
    let l = e
        .store
        .execute(pl, Command::detail_list_save("Fragmenty 1"))
        .unwrap()
        .created_detail_lists[0];
    e.store
        .execute(pl, Command::detail_add(a, r(10, 20), None))
        .unwrap();
    assert_eq!(e.store.detail_list(l).unwrap().unwrap().line.len(), 1);
    assert_eq!(e.store.detail_line(pl).unwrap().len(), 2);
    // Duplikaty nazw są dozwolone; długie nazwy skracane.
    e.store
        .execute(pl, Command::detail_list_save("Fragmenty 1"))
        .unwrap();
    let long = "x".repeat(500);
    e.store
        .execute(pl, Command::detail_list_save(long.as_str()))
        .unwrap();
    let names: Vec<String> = e
        .store
        .detail_lists(pl)
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names[0], names[1]);
    assert_eq!(
        names[2].chars().count(),
        tp_store::MAX_DETAIL_LIST_NAME_CHARS
    );
    assert_eq!(
        next_detail_list_number(names.iter().map(String::as_str), "Fragmenty"),
        2
    );
    assert_eq!(next_detail_list_number([], "Fragmenty"), 1);
    // Usunięcie playlisty usuwa jej linię i listy.
    assert!(e.store.delete_playlist(pl).unwrap());
    let n: i64 = e
        .store
        .conn()
        .query_row(
            "SELECT (SELECT COUNT(*) FROM detail_item) + (SELECT COUNT(*) FROM detail_list)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
}

// ---------------------------------------------------------------------------------------------
// Brakujące nagrania, plan odtwarzania
// ---------------------------------------------------------------------------------------------

#[test]
fn nagranie_usuniete_z_biblioteki_jest_pomijane_i_wraca_po_imporcie() {
    let mut e = env();
    let a_data = b"ID3 lekcja 1".to_vec();
    let b_data = b"ID3 lekcja 3".to_vec();
    let a = e.media("Lekcja 1.mp3", &a_data);
    let b = e.media("Lekcja 3.mp3", &b_data);
    let pl = e.store.create_playlist("P").unwrap();
    // Nagranie A jest też pozycją playlisty.
    let item = e.store.add_media_to_playlist(pl, a).unwrap().created_items[0];
    e.store
        .execute(
            pl,
            Command::detail_add_many([(a, r(0, 100)), (b, r(0, 100)), (a, r(200, 300))], None),
        )
        .unwrap();
    let l = e
        .store
        .execute(pl, Command::detail_list_save("L"))
        .unwrap()
        .created_detail_lists[0];
    assert!(e.store.detail_references_media(b).unwrap());

    // Usunięcie pozycji playlisty nie zmienia linii.
    e.store
        .execute(
            pl,
            Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item }),
        )
        .unwrap();
    assert_eq!(e.store.detail_line(pl).unwrap().len(), 3);

    // B usunięte z biblioteki: części zostają, oznaczone, pomijane przy odtwarzaniu.
    e.store.remove_media_with(b, MediaHistory::Keep).unwrap();
    let entries = e.store.detail_entries(pl).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[1].state, RecordingState::NotInLibrary);
    assert_eq!(entries[1].name, "Lekcja 3.mp3");
    assert_eq!(entries[1].media, None);
    assert!(entries[0].state.is_ready() && entries[2].state.is_ready());
    let saved = e.store.detail_list_entries(l).unwrap();
    assert_eq!(saved[1].state, RecordingState::NotInLibrary);
    let plan = e.store.detail_sequence(pl, PlayFrom::Beginning).unwrap();
    assert_eq!(plan.segments.len(), 2);
    assert_eq!(plan.skipped.len(), 1);
    assert_eq!(plan.skipped[0].index, 1);
    assert_eq!(plan.skipped[0].reason, SkipReason::RecordingMissing);
    // Komendy dalej działają na linii z brakującym nagraniem (także wczytanie listy).
    e.store.execute(pl, Command::detail_list_load(l)).unwrap();
    e.store.undo(pl).unwrap().unwrap();

    // Plik A zniknął z dysku: „brak nagrania” (wpis jest).
    let rec_a = e.store.media(a).unwrap().unwrap();
    std::fs::remove_file(e.store.media_path(&rec_a)).unwrap();
    assert_eq!(
        e.store.detail_entries(pl).unwrap()[0].state,
        RecordingState::FileMissing
    );
    assert!(e
        .store
        .detail_sequence(pl, PlayFrom::Beginning)
        .unwrap()
        .is_empty());

    // Ponowny import plików o tej treści przywraca części.
    e.media("Lekcja 1 kopia.mp3", &a_data);
    e.media("Lekcja 3 kopia.mp3", &b_data);
    assert!(e
        .store
        .detail_entries(pl)
        .unwrap()
        .iter()
        .all(|x| x.state.is_ready()));
    assert_eq!(
        e.store
            .detail_sequence(pl, PlayFrom::Beginning)
            .unwrap()
            .segments
            .len(),
        3
    );
}

#[test]
fn segmenty_dla_silnika_z_dwoch_nagran_o_roznych_czestotliwosciach() {
    let mut e = env();
    let a = e.media("a.mp3", b"ID3 44k");
    let b = e.media("b.wav", b"RIFF 48k");
    let info = |duration_ms, sample_rate| MediaInfo {
        duration_ms,
        sample_rate,
        channels: 2,
    };
    e.store.set_media_info(a, info(10_000, 44_100)).unwrap();
    e.store.set_media_info(b, info(2_000, 48_000)).unwrap();
    let pl = e.store.create_playlist("P").unwrap();
    e.store
        .execute(
            pl,
            Command::detail_add_parts(
                [
                    NewDetailPart::new(a, r(44_100, 88_200)).with_gap(600),
                    // Koniec za długością nagrania (2 s przy 48 kHz = 96 000 ramek).
                    NewDetailPart::new(b, r(48_000, 120_000)).with_gap(0),
                    NewDetailPart::new(a, r(0, 22_050)).with_gap(1_000),
                ],
                None,
            ),
        )
        .unwrap();
    let ids = ids(&e.store, pl);
    let plan = e.store.detail_sequence(pl, PlayFrom::Beginning).unwrap();
    let s = &plan.segments;
    assert_eq!(s.len(), 3);
    let rec_a = e.store.media(a).unwrap().unwrap();
    let rec_b = e.store.media(b).unwrap().unwrap();
    assert_eq!(s[0].path, e.store.media_path(&rec_a));
    assert_eq!(s[1].path, e.store.media_path(&rec_b));
    assert_eq!((s[0].start_frame, s[0].end_frame), (44_100, 88_200));
    assert_eq!((s[1].start_frame, s[1].end_frame), (48_000, 96_000));
    assert_eq!(s[0].sample_rate, Some(44_100));
    assert_eq!(s[1].sample_rate, Some(48_000));
    assert!((s[0].duration_secs(44_100) - 1.0).abs() < 1e-9);
    assert!((s[1].duration_secs(48_000) - 1.0).abs() < 1e-9);
    assert_eq!(s[0].gap_after_frames(44_100), 26_460);
    assert_eq!(s[2].gap_after_frames(48_000), 48_000);
    assert_eq!(s[1].gap_after_ms, 0);

    // Start od znacznika na części z nagrania 48 kHz.
    e.store
        .execute(
            pl,
            Command::detail_set_start(Some(StartMarker {
                item: ids[1],
                at: 72_000,
            })),
        )
        .unwrap();
    let plan = e.store.detail_sequence(pl, PlayFrom::StartMarker).unwrap();
    assert_eq!(plan.segments.len(), 2);
    assert_eq!(plan.segments[0].start_frame, 72_000);
    assert_eq!(plan.segments[1].item, ids[2]);
    // Znacznik poza częścią jest przycinany do jej zakresu.
    e.store
        .execute(
            pl,
            Command::detail_set_start(Some(StartMarker {
                item: ids[0],
                at: 1,
            })),
        )
        .unwrap();
    assert_eq!(e.store.detail_line(pl).unwrap().start.unwrap().at, 44_100);
}

// ---------------------------------------------------------------------------------------------
// `.tpplaylist`
// ---------------------------------------------------------------------------------------------

fn read_json(path: &Path) -> serde_json::Value {
    let mut zip = ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut s = String::new();
    zip.by_name("playlist.json")
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    serde_json::from_str(&s).unwrap()
}

#[test]
fn eksport_i_import_linii_i_list_w_obie_strony() {
    let mut e = env();
    let a_data = b"ID3 lekcja 1".to_vec();
    let c_data = b"ID3 tylko w linii".to_vec();
    let a = e.media("Lekcja 1.mp3", &a_data);
    let c = e.media("Lekcja 3.mp3", &c_data);
    let pl = e.store.create_playlist("Tydzień 1").unwrap();
    e.store.add_media_to_playlist(pl, a).unwrap();

    // Bez linii – plik w formacie 1 (czyta go też 1.0).
    let plain = e.file("plain.tpplaylist");
    let rep = e
        .store
        .export_playlist(pl, &plain, ExportMode::ModificationsOnly)
        .unwrap();
    assert_eq!(rep.detail_items, 0);
    assert_eq!(read_json(&plain)["version"], 1);
    assert!(read_json(&plain).get("detail").is_none());

    e.store
        .execute(
            pl,
            Command::detail_add_parts(
                [
                    NewDetailPart::new(c, r(100, 200)).with_gap(0),
                    NewDetailPart::new(a, r(300, 400)).with_gap(900),
                ],
                None,
            ),
        )
        .unwrap();
    let i = ids(&e.store, pl);
    e.store
        .execute(
            pl,
            Command::detail_set_start(Some(StartMarker {
                item: i[1],
                at: 350,
            })),
        )
        .unwrap();
    e.store
        .execute(pl, Command::detail_list_save("Dialog"))
        .unwrap();
    e.store.execute(pl, Command::detail_remove([i[0]])).unwrap();
    e.store
        .execute(pl, Command::detail_list_save("Sam koniec"))
        .unwrap();
    let expected = state(&e.store, pl);

    let full = e.file("pelny.tpplaylist");
    let rep = e
        .store
        .export_playlist(pl, &full, ExportMode::WithRecordings)
        .unwrap();
    assert_eq!(rep.items, 1);
    assert_eq!(rep.detail_lists, 2);
    assert_eq!(rep.detail_items, 1 + 2 + 1);
    // Nagranie C jest tylko w linii (nie w pozycjach) – też trafia do archiwum.
    assert_eq!(rep.recordings_included, 2);
    assert_eq!(read_json(&full)["version"], 2);

    // Inny komputer: wszystko wraca, nagrania z archiwum, bez historii cofania.
    let dir2 = tempfile::tempdir().unwrap();
    let mut other = Store::open(DataDir::new(dir2.path())).unwrap();
    let imp = other.import_playlist(&full).unwrap();
    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
    assert_eq!(imp.detail_lists, 2);
    assert_eq!(imp.detail_items, 4);
    assert_eq!(imp.recordings_added, 2);
    assert_eq!(state(&other, imp.playlist), expected);
    assert_eq!(other.history_status(imp.playlist).unwrap().undo_steps, 0);
    let names: Vec<String> = other
        .detail_lists(imp.playlist)
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names, ["Dialog", "Sam koniec"]);
    assert!(other
        .detail_list_entries(lists(&other, imp.playlist)[0])
        .unwrap()
        .iter()
        .all(|x| x.state.is_ready()));

    // Tylko modyfikacje na trzecim komputerze: części zostają, nagrania „brak nagrania”.
    let mods = e.file("mods.tpplaylist");
    e.store
        .export_playlist(pl, &mods, ExportMode::ModificationsOnly)
        .unwrap();
    let dir3 = tempfile::tempdir().unwrap();
    let mut third = Store::open(DataDir::new(dir3.path())).unwrap();
    let imp = third.import_playlist(&mods).unwrap();
    assert_eq!(state(&third, imp.playlist), expected);
    assert_eq!(imp.missing.len(), 2);
    assert!(third
        .detail_entries(imp.playlist)
        .unwrap()
        .iter()
        .all(|x| x.state == RecordingState::FileMissing));

    // Część z nagraniem usuniętym z biblioteki też jest eksportowana (z zapamiętanym opisem).
    e.store
        .execute(pl, Command::detail_list_load(lists(&e.store, pl)[0]))
        .unwrap();
    e.store.remove_media_with(c, MediaHistory::Keep).unwrap();
    let gone = e.file("gone.tpplaylist");
    let rep = e
        .store
        .export_playlist(pl, &gone, ExportMode::WithRecordings)
        .unwrap();
    assert_eq!(rep.recordings_missing, vec![hex(&c_data)]);
    let doc = read_json(&gone);
    assert_eq!(doc["detail"]["items"][0]["original_name"], "Lekcja 3.mp3");
    assert_eq!(doc["detail"]["items"][0]["ext"], "mp3");
    assert_eq!(doc["detail"]["start"]["item"], 1);
}

#[test]
fn import_starego_pliku_1_0_bez_linii() {
    let mut e = env();
    let data = b"ID3 stare";
    let p = e.file("stary.tpplaylist");
    let json = format!(
        r#"{{"format":"tpplaylist","version":1,"app_version":"1.0.1","name":"Stara","items":[{{"title":null,"sha256":"{}","ext":"mp3","original_name":"x.mp3","size_bytes":9,"pauses":[{{"at":10,"action":"skip"}}],"markers":[]}}]}}"#,
        hex(data)
    );
    build_zip(&p, &json, &[(&format!("audio/{}.mp3", hex(data)), data)]);
    let imp = e.store.import_playlist(&p).unwrap();
    assert_eq!(imp.items, 1);
    assert_eq!(imp.detail_items, 0);
    assert!(e.store.detail_line(imp.playlist).unwrap().is_empty());
    assert!(e.store.detail_lists(imp.playlist).unwrap().is_empty());
}

fn build_zip(path: &Path, json: &str, entries: &[(&str, &[u8])]) {
    let mut zip = ZipWriter::new(std::fs::File::create(path).unwrap());
    zip.start_file(
        "playlist.json",
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(json.as_bytes()).unwrap();
    for (name, data) in entries {
        zip.start_file(
            *name,
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn detail_item_json(data: &[u8], ext: &str, start: u64, end: u64, gap: u32) -> String {
    format!(
        r#"{{"sha256":"{}","ext":"{ext}","original_name":"..\\..\\evil.{ext}","size_bytes":{},"start":{start},"end":{end},"gap_ms":{gap}}}"#,
        hex(data),
        data.len()
    )
}

fn doc_with(detail: &str, lists: &str) -> String {
    format!(
        r#"{{"format":"tpplaylist","version":2,"name":"Obca","items":[],"detail":{detail},"detail_lists":[{lists}]}}"#
    )
}

fn assert_untouched(s: &Store) {
    assert!(s.playlists().unwrap().is_empty());
    assert!(s.list_media().unwrap().is_empty());
    let n = std::fs::read_dir(s.dirs().library_dir()).map_or(0, Iterator::count);
    assert_eq!(n, 0);
}

#[test]
fn zabezpieczenia_importu_obejmuja_linie_i_listy() {
    let mut e = env();
    let p = e.file("obcy.tpplaylist");
    let ok = detail_item_json(b"ID3 ok", "mp3", 0, 10, 0);

    // Wideo w linii albo w liście odrzuca cały plik.
    for bad in ["mp4", "mkv"] {
        let video = detail_item_json(b"wideo", bad, 0, 10, 0);
        build_zip(
            &p,
            &doc_with(&format!(r#"{{"items":[{ok},{video}]}}"#), ""),
            &[],
        );
        assert!(matches!(
            e.store.import_playlist(&p),
            Err(Error::VideoNotSupported)
        ));
        build_zip(
            &p,
            &doc_with("null", &format!(r#"{{"name":"L","items":[{video}]}}"#)),
            &[],
        );
        assert!(matches!(
            e.store.import_playlist(&p),
            Err(Error::VideoNotSupported)
        ));
    }
    // Nieznane rozszerzenie i zły hash.
    let exe = detail_item_json(b"x", "exe", 0, 10, 0);
    build_zip(&p, &doc_with(&format!(r#"{{"items":[{exe}]}}"#), ""), &[]);
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));
    let bad_hash = r#"{"items":[{"sha256":"..\\..\\x","ext":"mp3","start":0,"end":1}]}"#;
    build_zip(&p, &doc_with(bad_hash, ""), &[]);
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));

    // Limity: części jednej linii i liczba list.
    let limits = ImportLimits {
        max_detail_items: 2,
        max_detail_lists: 1,
        ..ImportLimits::default()
    };
    build_zip(
        &p,
        &doc_with(&format!(r#"{{"items":[{ok},{ok},{ok}]}}"#), ""),
        &[],
    );
    assert!(matches!(
        e.store.import_playlist_with(&p, &limits),
        Err(Error::PlaylistFileTooLarge(_))
    ));
    build_zip(
        &p,
        &doc_with(
            "null",
            &format!(r#"{{"name":"A","items":[{ok},{ok},{ok}]}}"#),
        ),
        &[],
    );
    assert!(matches!(
        e.store.import_playlist_with(&p, &limits),
        Err(Error::PlaylistFileTooLarge(_))
    ));
    build_zip(
        &p,
        &doc_with("null", r#"{"name":"A","items":[]},{"name":"B","items":[]}"#),
        &[],
    );
    assert!(matches!(
        e.store.import_playlist_with(&p, &limits),
        Err(Error::PlaylistFileTooLarge(_))
    ));
    assert_untouched(&e.store);

    // Nagranie tylko z linii: zły hash treści i ponad limit rozmiaru – pomijane, część zostaje
    // jako „brak nagrania”. Nazwy wpisów to nie ścieżki.
    let real = b"ID3 prawdziwe nagranie".to_vec();
    let big = vec![7u8; 4096];
    let item_real = detail_item_json(&real, "mp3", 0, 10, 0);
    let item_big = detail_item_json(&big, "mp3", 0, 10, 0);
    build_zip(
        &p,
        &doc_with(&format!(r#"{{"items":[{item_real},{item_big}]}}"#), ""),
        &[
            (&format!("audio/{}.mp3", hex(&real)), b"podmieniona tresc"),
            (&format!("audio/{}.mp3", hex(&big)), &big),
            ("../../evil.mp3", b"zle"),
        ],
    );
    let small = ImportLimits {
        max_recording_bytes: 1024,
        ..ImportLimits::default()
    };
    let imp = e.store.import_playlist_with(&p, &small).unwrap();
    assert!(imp
        .warnings
        .contains(&ImportWarning::RecordingCorrupt { sha256: hex(&real) }));
    assert!(imp
        .warnings
        .contains(&ImportWarning::RecordingTooLarge { sha256: hex(&big) }));
    let entries = e.store.detail_entries(imp.playlist).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .all(|x| x.state == RecordingState::FileMissing));
    assert_eq!(entries[0].name, "evil.mp3");
    assert!(!e.dir.path().join("evil.mp3").exists());
}

#[test]
fn nieprawidlowe_czesci_i_znaczniki_sa_pomijane_z_ostrzezeniem() {
    let mut e = env();
    let p = e.file("dziwny.tpplaylist");
    let ok = detail_item_json(b"ID3 ok", "mp3", 10, 20, 600);
    let empty = detail_item_json(b"ID3 ok", "mp3", 20, 20, 0);
    let gap = detail_item_json(b"ID3 ok", "mp3", 0, 5, tp_core::MAX_GAP_MS + 1);
    let huge = detail_item_json(b"ID3 ok", "mp3", 0, u64::MAX, 0);
    let detail = format!(r#"{{"items":[{empty},{ok},{gap},{huge}],"start":{{"item":1,"at":15}}}}"#);
    let lists = format!(
        r#"{{"name":"  ","items":[{ok}],"start":{{"item":0,"at":99}}}},{{"name":"B","items":[{ok}],"start":{{"item":7,"at":10}}}}"#
    );
    build_zip(&p, &doc_with(&detail, &lists), &[]);
    let imp = e.store.import_playlist(&p).unwrap();
    let w = &imp.warnings;
    for item in [0, 2, 3] {
        assert!(w.contains(&ImportWarning::InvalidDetailItem { list: None, item }));
    }
    assert!(w.contains(&ImportWarning::InvalidDetailStart { list: Some(0) }));
    assert!(w.contains(&ImportWarning::InvalidDetailStart { list: Some(1) }));
    assert!(w.contains(&ImportWarning::DetailListRenamed { list: 0 }));
    let line = e.store.detail_line(imp.playlist).unwrap();
    assert_eq!(line.len(), 1);
    // Znacznik wskazywał część nr 1 w pliku = pierwszą zachowaną.
    assert_eq!(line.start.unwrap().item, line.items[0].id);
    assert_eq!(line.start.unwrap().at, 15);
    let names: Vec<String> = e
        .store
        .detail_lists(imp.playlist)
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names, ["#1", "B"]);
}
