//! Opisy części nagrania (PLAN.md §13, uwaga 5): kotwiczenie po zmianie progu, komendy
//! z cofaniem (także po ponownym otwarciu bazy), sprzątanie z pozycją i playlistą, migracja
//! baz 1.0 i 1.1 (schemat 3) z kopią i powrotem, `.tpplaylist` z opisami i bez nich, spreparowane
//! wartości w imporcie. Wszystko w katalogach tymczasowych.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use sha2::{Digest, Sha256};
use tp_core::{
    note_for_range, notes_for_parts, FrameRange, PartNote, RecordingHash, MAX_PART_NOTE_CHARS,
    MAX_SOURCE_FRAMES,
};
use tp_store::schema::MIGRATIONS;
use tp_store::snapshot::{find_restore_point, restore_snapshot};
use tp_store::{
    AppOpenOptions, Command, CommandKind, DataDir, Edit, Error, ExportMode, ImportLimits,
    ImportWarning, ItemId, MediaId, MediaInfo, PlaylistId, Store, SCHEMA_VERSION,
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

    /// Playlista z jedną pozycją nagrania.
    fn playlist_with(&mut self, media: MediaId) -> (PlaylistId, ItemId) {
        let pl = self.store.create_playlist("Tydzień 1").unwrap();
        let out = self.store.add_media_to_playlist(pl, media).unwrap();
        (pl, out.created_items[0])
    }

    /// Ustawia opis części `index` przez komendę i zwraca jej rodzaj.
    fn describe(
        &mut self,
        pl: PlaylistId,
        item: ItemId,
        parts: &[FrameRange],
        index: usize,
        text: &str,
    ) -> Option<CommandKind> {
        let notes = self.store.part_notes(item).unwrap();
        let cmd = Command::part_note(item, parts, &notes, index, text)?;
        let out = self.store.execute(pl, cmd).unwrap();
        assert!(out.recorded);
        assert!(out.affected.items.contains(&item));
        Some(out.kind)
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

fn shown(store: &Store, item: ItemId, parts: &[FrameRange]) -> Vec<Option<String>> {
    let notes = store.part_notes(item).unwrap();
    notes_for_parts(parts, &notes)
        .into_iter()
        .map(|n| n.map(|n| n.text.clone()))
        .collect()
}

fn s(x: &str) -> Option<String> {
    Some(x.to_owned())
}

/// Części przy progu A i po zmianie progu (B: granice przesunięte, C: pierwsza część pękła).
const PARTS_A: [FrameRange; 3] = [
    FrameRange {
        start: 1_000,
        end: 2_000,
    },
    FrameRange {
        start: 3_000,
        end: 4_000,
    },
    FrameRange {
        start: 5_000,
        end: 6_000,
    },
];

// ---------------------------------------------------------------------------------------------
// Komendy, cofanie, restart, kotwiczenie
// ---------------------------------------------------------------------------------------------

#[test]
fn ustaw_zmien_usun_z_cofaniem_takze_po_ponownym_otwarciu() {
    let mut e = env();
    let a = e.media("Lekcja 1.mp3", b"ID3 lekcja 1");
    let (pl, item) = e.playlist_with(a);
    let parts = PARTS_A;

    assert_eq!(
        e.describe(pl, item, &parts, 1, "  Dialog\nz Anną "),
        Some(CommandKind::PartNoteSet)
    );
    assert_eq!(
        e.store.part_notes(item).unwrap(),
        [PartNote {
            at: 3_500,
            text: "Dialog z Anną".into()
        }]
    );
    // Ten sam tekst – brak komendy.
    assert_eq!(e.describe(pl, item, &parts, 1, "Dialog z Anną"), None);
    assert_eq!(
        e.describe(pl, item, &parts, 1, "Rozmowa"),
        Some(CommandKind::PartNoteEdit)
    );
    assert_eq!(
        e.describe(pl, item, &parts, 0, "Wstęp"),
        Some(CommandKind::PartNoteSet)
    );
    assert_eq!(
        e.describe(pl, item, &parts, 1, ""),
        Some(CommandKind::PartNoteRemove)
    );
    assert_eq!(shown(&e.store, item, &parts), [s("Wstęp"), None, None]);
    assert_eq!(
        e.store.history_status(pl).unwrap().undo,
        Some(CommandKind::PartNoteRemove)
    );

    // Restart: opisy i historia z bazy.
    e.reopen();
    assert_eq!(shown(&e.store, item, &parts), [s("Wstęp"), None, None]);
    e.store.undo(pl).unwrap().unwrap();
    assert_eq!(
        shown(&e.store, item, &parts),
        [s("Wstęp"), s("Rozmowa"), None]
    );
    e.store.undo(pl).unwrap().unwrap();
    e.store.undo(pl).unwrap().unwrap();
    assert_eq!(
        shown(&e.store, item, &parts),
        [None, s("Dialog z Anną"), None]
    );
    e.reopen();
    e.store.undo(pl).unwrap().unwrap();
    assert!(e.store.part_notes(item).unwrap().is_empty());
    for _ in 0..4 {
        e.store.redo(pl).unwrap().unwrap();
    }
    e.reopen();
    assert_eq!(shown(&e.store, item, &parts), [s("Wstęp"), None, None]);
    assert!(e.store.redo(pl).unwrap().is_none());

    // Edycja niskiego poziomu: limit tekstu, zła kotwica, cudza pozycja.
    let long = "x".repeat(1_000);
    e.store
        .execute(
            pl,
            Command::new(
                CommandKind::PartNoteSet,
                Edit::SetPartNote {
                    item,
                    at: 5_500,
                    text: Some(long),
                },
            ),
        )
        .unwrap();
    let notes = e.store.part_notes(item).unwrap();
    assert_eq!(notes[1].text.chars().count(), MAX_PART_NOTE_CHARS);
    let bad = Command::new(
        CommandKind::PartNoteSet,
        Edit::SetPartNote {
            item,
            at: MAX_SOURCE_FRAMES,
            text: s("x"),
        },
    );
    assert!(matches!(
        e.store.execute(pl, bad),
        Err(Error::InvalidData(_))
    ));
    let other = e.store.create_playlist("Inna").unwrap();
    let foreign = Command::new(
        CommandKind::PartNoteSet,
        Edit::SetPartNote {
            item,
            at: 1,
            text: s("x"),
        },
    );
    assert!(matches!(
        e.store.execute(other, foreign),
        Err(Error::WrongPlaylist)
    ));
    assert_eq!(e.store.part_notes(item).unwrap(), notes);
}

#[test]
fn opis_zostaje_przy_czesci_po_zmianie_progu() {
    let mut e = env();
    let a = e.media("Lekcja 1.mp3", b"ID3 lekcja 1");
    let (pl, item) = e.playlist_with(a);
    e.describe(pl, item, &PARTS_A, 0, "Dialog").unwrap();
    e.describe(pl, item, &PARTS_A, 1, "Pytanie").unwrap();
    e.reopen();

    // Próg B: granice przesunięte, nowa krótka część na początku.
    let parts_b = [
        r(100, 300),
        r(1_200, 1_900),
        r(2_900, 4_100),
        r(5_000, 6_000),
    ];
    assert_eq!(
        shown(&e.store, item, &parts_b),
        [None, s("Dialog"), s("Pytanie"), None]
    );
    // Próg C: pierwsza część pękła w środku (kotwica w pauzie) – opis przy najbliższej.
    let parts_c = [r(1_000, 1_450), r(1_520, 2_000), r(3_000, 4_000)];
    assert_eq!(
        shown(&e.store, item, &parts_c),
        [None, s("Dialog"), s("Pytanie")]
    );
    // Próg D: części zlały się – widoczny jeden opis, drugi zostaje w danych.
    let parts_d = [r(1_000, 4_000)];
    assert_eq!(shown(&e.store, item, &parts_d), [s("Dialog")]);
    assert_eq!(e.store.part_notes(item).unwrap().len(), 2);
    // Zmiana opisu zlanej części zastępuje oba (jeden krok, cofany razem).
    assert_eq!(
        e.describe(pl, item, &parts_d, 0, "Całość"),
        Some(CommandKind::PartNoteEdit)
    );
    assert_eq!(
        e.store.part_notes(item).unwrap(),
        [PartNote {
            at: 1_500,
            text: "Całość".into()
        }]
    );
    e.store.undo(pl).unwrap().unwrap();
    assert_eq!(
        shown(&e.store, item, &PARTS_A),
        [s("Dialog"), s("Pytanie"), None]
    );

    // Opis zakresu (linia szczegółowa, blok grupy) i opisy nagrania w playliście.
    let notes = e.store.part_notes(item).unwrap();
    assert_eq!(
        note_for_range(&PARTS_A, &notes, r(2_500, 6_000))
            .unwrap()
            .text,
        "Pytanie"
    );
    let sha = e.store.media(a).unwrap().unwrap().sha256;
    let rec = RecordingHash::parse(&sha).unwrap();
    assert_eq!(e.store.part_notes_for_recording(pl, &rec).unwrap(), notes);
    let other = e.store.create_playlist("Inna").unwrap();
    assert!(e
        .store
        .part_notes_for_recording(other, &rec)
        .unwrap()
        .is_empty());
}

#[test]
fn opisy_znikaja_z_pozycja_i_playlista_a_kopia_pozycji_je_zabiera() {
    let mut e = env();
    let a = e.media("Lekcja 1.mp3", b"ID3 lekcja 1");
    let (pl, item) = e.playlist_with(a);
    e.describe(pl, item, &PARTS_A, 2, "Koniec").unwrap();

    // „Wyślij do playlisty” / „Zapisz jako…” kopiują opisy z pozycją.
    let copy_pl = e.store.create_playlist("Kopia").unwrap();
    let out = e.store.send_to_playlist(item, copy_pl).unwrap();
    let copy = out.created_items[0];
    assert_eq!(shown(&e.store, copy, &PARTS_A), [None, None, s("Koniec")]);

    // Usunięcie pozycji (jak zmiany pauz): opisy znikają, cofnięcie je przywraca.
    e.store
        .execute(
            pl,
            Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item }),
        )
        .unwrap();
    assert!(e.store.part_notes(item).unwrap().is_empty());
    e.reopen();
    e.store.undo(pl).unwrap().unwrap();
    assert_eq!(shown(&e.store, item, &PARTS_A), [None, None, s("Koniec")]);
    e.store.redo(pl).unwrap().unwrap();
    assert!(e.store.part_notes(item).unwrap().is_empty());

    // Usunięcie playlisty: opisy jej pozycji znikają (kaskada).
    assert!(e.store.delete_playlist(copy_pl).unwrap());
    let c = Connection::open(e.data.db_path()).unwrap();
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM part_note", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

// ---------------------------------------------------------------------------------------------
// Migracja
// ---------------------------------------------------------------------------------------------

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Baza zbudowana wydanymi migracjami `1..=schema` z danymi pozycji (jak 1.0) i – od
/// schematu 3 – częścią linii szczegółowej (jak 1.1 sprzed opisów).
fn make_old_database(data: &DataDir, schema: u32) {
    data.ensure().unwrap();
    std::fs::write(data.library_dir().join(format!("{SHA_A}.mp3")), b"ID3").unwrap();
    let c = Connection::open(data.db_path()).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    for m in &MIGRATIONS[..schema as usize] {
        c.execute_batch(m).unwrap();
    }
    c.pragma_update(None, "user_version", schema).unwrap();
    c.execute_batch(&format!(
        r#"
        INSERT INTO media (id, sha256, ext, original_name, size_bytes, duration_ms, sample_rate,
                           channels, added_at)
            VALUES (1, '{SHA_A}', 'mp3', 'Lekcja 1.mp3', 3, 60000, 44100, 2, 1);
        INSERT INTO playlist (id, name, position, created_at, updated_at)
            VALUES (1, 'Tydzień 1', 0, 1, 1);
        INSERT INTO playlist_item (id, playlist_id, media_id, position, title, created_at)
            VALUES (1, 1, 1, 0, 'Dialog', 1);
        INSERT INTO segment_override (item_id, at_frame, action, length_ms)
            VALUES (1, 88200, 'length', 2500);
        INSERT INTO marker (id, item_id, at_frame, label, color)
            VALUES (1, 1, 44100, 'Zadanie 2a', NULL);
        INSERT INTO undo_log (playlist_id, seq, undone, label, payload, created_at)
            VALUES (1, 1, 0, 'item-remove',
                    '{{"v":1,"changes":[{{"op":"item_delete","item":{{"id":2,"playlist":1,"media":1,"position":1,"title":null,"created_at":1,"overrides":[],"markers":[]}}}}]}}',
                    1);
        "#
    ))
    .unwrap();
    if schema >= 3 {
        c.execute_batch(&format!(
            "INSERT INTO detail_item (playlist_id, list_id, position, media_sha256, media_ext,
                 media_name, start_frame, end_frame, gap_after_ms, start_at, created_at)
             VALUES (1, NULL, 0, '{SHA_A}', 'mp3', 'Lekcja 1.mp3', 100, 900, 600, NULL, 1);"
        ))
        .unwrap();
    }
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
fn migracja_baz_1_0_i_1_1_z_kopia_i_powrotem() {
    assert_eq!(SCHEMA_VERSION, 4);
    for (schema, previous) in [(2u32, "1.0.1"), (3, "1.1.0-beta")] {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        make_old_database(&data, schema);

        let opts = AppOpenOptions {
            app_version: "1.1.0".into(),
            pre_migration_label: Some(previous.into()),
        };
        let mut store = Store::open_for_app(data.clone(), &opts).unwrap().store;
        assert_eq!(store.migration().from, schema);
        assert_eq!(store.migration().to, 4);

        // Kopia sprzed migracji w starym schemacie, bez tabeli opisów.
        let copy = data.snapshots_dir().join(previous).join("teacherplay.db");
        assert_eq!(user_version(&copy), schema);
        assert!(!has_table(&copy, "part_note"));

        // Dane bez zmian, opisów brak; stary zapis historii (bez opisów) działa.
        let pl = PlaylistId(1);
        let items = store.items(pl).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(store.pause_overrides(items[0].id).unwrap().len(), 1);
        assert_eq!(store.markers(items[0].id).unwrap()[0].label, "Zadanie 2a");
        assert!(store.part_notes(items[0].id).unwrap().is_empty());
        assert_eq!(
            store.detail_line(pl).unwrap().items.len(),
            usize::from(schema >= 3)
        );
        store.undo(pl).unwrap().unwrap();
        assert_eq!(store.items(pl).unwrap().len(), 2);
        store.redo(pl).unwrap().unwrap();

        // Opis zrobiony po aktualizacji.
        let item = items[0].id;
        let cmd = Command::part_note(item, &PARTS_A, &[], 0, "Nowy").unwrap();
        store.execute(pl, cmd).unwrap();
        drop(store);

        // Powrót do poprzedniej wersji (§4.3): schemat się zmienił, więc wraca kopia, a baza
        // z opisem trafia do `rolled-back-*` (nic nie znika).
        let point = find_restore_point(&data, previous, schema).expect("kopia");
        let report = restore_snapshot(&data, &point).unwrap();
        assert_eq!(user_version(&data.db_path()), schema);
        assert!(!has_table(&data.db_path(), "part_note"));
        let preserved = report.preserved.expect("baza 1.1 odłożona");
        let c = Connection::open(preserved.join("teacherplay.db")).unwrap();
        let text: String = c
            .query_row("SELECT text FROM part_note", [], |r| r.get(0))
            .unwrap();
        assert_eq!(text, "Nowy");
        drop(c);

        // Ponowna aktualizacja migruje przywróconą bazę od nowa.
        let again = Store::open_for_app(data.clone(), &opts).unwrap().store;
        assert_eq!(again.migration().from, schema);
        assert!(again.part_notes(item).unwrap().is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// Eksport i import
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

fn build_zip(path: &Path, json: &str) {
    let mut zip = ZipWriter::new(std::fs::File::create(path).unwrap());
    zip.start_file(
        "playlist.json",
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(json.as_bytes()).unwrap();
    zip.finish().unwrap();
}

#[test]
fn eksport_i_import_z_opisami_i_bez_nich() {
    let mut e = env();
    let data = b"ID3 lekcja 1".to_vec();
    let a = e.media("Lekcja 1.mp3", &data);
    let (pl, item) = e.playlist_with(a);

    // Bez opisów i linii – najniższy format 1.
    let plain = e.file("plain.tpplaylist");
    let rep = e
        .store
        .export_playlist(pl, &plain, ExportMode::ModificationsOnly)
        .unwrap();
    assert_eq!(rep.part_notes, 0);
    let doc = read_json(&plain);
    assert_eq!(doc["version"], 1);
    assert!(doc["items"][0].get("notes").is_none());

    // Z linią szczegółową, bez opisów – format 2 (czyta go 1.1 sprzed opisów).
    e.store
        .execute(pl, Command::detail_add(a, r(100, 200), None))
        .unwrap();
    let detail = e.file("detail.tpplaylist");
    e.store
        .export_playlist(pl, &detail, ExportMode::ModificationsOnly)
        .unwrap();
    assert_eq!(read_json(&detail)["version"], 2);

    // Z opisami – format 3.
    e.describe(pl, item, &PARTS_A, 0, "Dialog „A”").unwrap();
    e.describe(pl, item, &PARTS_A, 2, "Koniec").unwrap();
    let full = e.file("full.tpplaylist");
    let rep = e
        .store
        .export_playlist(pl, &full, ExportMode::WithRecordings)
        .unwrap();
    assert_eq!(rep.part_notes, 2);
    let doc = read_json(&full);
    assert_eq!(doc["version"], 3);
    assert_eq!(doc["items"][0]["notes"][0]["at"], 1_500);
    assert_eq!(doc["items"][0]["notes"][0]["text"], "Dialog „A”");

    // Inny komputer: opisy wracają, bez historii cofania.
    let dir2 = tempfile::tempdir().unwrap();
    let mut other = Store::open(DataDir::new(dir2.path())).unwrap();
    let imp = other.import_playlist(&full).unwrap();
    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
    assert_eq!(imp.part_notes, 2);
    let new_item = other.items(imp.playlist).unwrap()[0].id;
    assert_eq!(
        other.part_notes(new_item).unwrap(),
        e.store.part_notes(item).unwrap()
    );
    assert_eq!(other.history_status(imp.playlist).unwrap().undo_steps, 0);

    // Plik 1.1 sprzed opisów (wersja 2) i 1.0 (wersja 1) wczytują się bez opisów.
    let imp = other.import_playlist(&detail).unwrap();
    assert_eq!(imp.part_notes, 0);
    let imp = other.import_playlist(&plain).unwrap();
    let it = other.items(imp.playlist).unwrap()[0].id;
    assert!(other.part_notes(it).unwrap().is_empty());
}

fn doc_with_notes(sha: &str, notes: &str) -> String {
    format!(
        r#"{{"format":"tpplaylist","version":3,"name":"Obca","items":[{{"title":null,"sha256":"{sha}","ext":"mp3","original_name":"x.mp3","size_bytes":3,"pauses":[],"markers":[],"notes":[{notes}]}}]}}"#
    )
}

#[test]
fn spreparowane_wartosci_w_imporcie_odrzucone_albo_przyciete() {
    let mut e = env();
    let data = b"ID3 znane".to_vec();
    let a = e.media("Lekcja.mp3", &data);
    // Długość znana: 1 s przy 44,1 kHz = 44 100 ramek.
    e.store
        .set_media_info(
            a,
            MediaInfo {
                duration_ms: 1_000,
                sample_rate: 44_100,
                channels: 2,
            },
        )
        .unwrap();
    let sha = hex(&data);
    let p = e.file("obcy.tpplaylist");

    let long = "ą".repeat(5_000);
    let notes = format!(
        r#"{{"at":10,"text":"\u0007Dzwonek\u001b[0m\n\tnowa linia\u202e"}},
           {{"at":20,"text":"{long}"}},
           {{"at":30,"text":"   "}},
           {{"at":40}},
           {{"at":44100,"text":"za końcem nagrania"}},
           {{"at":{max},"text":"za granicą ramek"}},
           {{"at":18446744073709551615,"text":"u64::MAX"}},
           {{"at":50,"text":"pierwszy"}},
           {{"at":50,"text":"drugi wygrywa"}}"#,
        max = MAX_SOURCE_FRAMES
    );
    build_zip(&p, &doc_with_notes(&sha, &notes));
    let imp = e.store.import_playlist(&p).unwrap();
    let item = e.store.items(imp.playlist).unwrap()[0].id;
    let got = e.store.part_notes(item).unwrap();
    let texts: Vec<(u64, String)> = got.into_iter().map(|n| (n.at, n.text)).collect();
    assert_eq!(texts.len(), 3, "{texts:?}");
    assert_eq!(texts[0], (10, "Dzwonek[0m nowa linia".into()));
    assert_eq!(texts[1].0, 20);
    assert_eq!(texts[1].1.chars().count(), MAX_PART_NOTE_CHARS);
    assert_eq!(texts[2], (50, "drugi wygrywa".into()));
    assert_eq!(imp.part_notes, 3);
    // Pusty tekst ×2, poza granicą ramek ×2, za końcem nagrania ×1.
    let bad = imp
        .warnings
        .iter()
        .filter(|w| **w == ImportWarning::InvalidPartNote { item: 0 })
        .count();
    assert_eq!(bad, 5, "{:?}", imp.warnings);

    // Zły typ pola – czytelny błąd pliku, bez paniki i bez śladów.
    let before = e.store.playlists().unwrap().len();
    build_zip(&p, &doc_with_notes(&sha, r#"{"at":-1,"text":"x"}"#));
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));
    build_zip(&p, &doc_with_notes(&sha, r#"{"at":1,"text":7}"#));
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));
    build_zip(&p, &doc_with_notes(&sha, r#""tekst""#));
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));

    // Limit liczby opisów – twardy błąd bez skutków ubocznych.
    let many: Vec<String> = (0..5)
        .map(|i| format!(r#"{{"at":{i},"text":"n{i}"}}"#))
        .collect();
    build_zip(&p, &doc_with_notes(&sha, &many.join(",")));
    let limits = ImportLimits {
        max_part_notes: 4,
        ..ImportLimits::default()
    };
    assert!(matches!(
        e.store.import_playlist_with(&p, &limits),
        Err(Error::PlaylistFileTooLarge(_))
    ));
    let too_many: Vec<String> = (0..=tp_core::MAX_PART_NOTES)
        .map(|i| format!(r#"{{"at":{i},"text":"n"}}"#))
        .collect();
    build_zip(&p, &doc_with_notes(&sha, &too_many.join(",")));
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::PlaylistFileTooLarge(_))
    ));
    assert_eq!(e.store.playlists().unwrap().len(), before);

    // Nowsza wersja formatu jest odrzucana.
    let newer = doc_with_notes(&sha, "").replace(r#""version":3"#, r#""version":4"#);
    build_zip(&p, &newer);
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::PlaylistFileTooNew {
            found: 4,
            supported: 3
        })
    ));
}
