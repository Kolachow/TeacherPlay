//! „Zapisz jako…” jedną transakcją ([`Store::duplicate_playlist`], przegląd po teście 1.1,
//! ustalenie D2): pełna kopia, błąd w środku bez śladu, źródło bez zmian, części bez nagrania
//! w bibliotece, ponowne otwarcie bazy. Wszystko w katalogach tymczasowych.

use tp_core::{FrameRange, PauseAction, StartMarker};
use tp_store::{
    Command, DataDir, Error, FileRef, ItemId, MediaHistory, MediaId, NewDetailPart, NewMarker,
    PlaylistId, Store,
};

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
        self.store = Store::open(self.data.clone()).unwrap();
    }
}

fn r(start: u64, end: u64) -> FrameRange {
    FrameRange::new(start, end).unwrap()
}

/// Linia bez identyfikatorów: (hash, początek, koniec, przerwa, znacznik Start).
type LineState = Vec<(String, u64, u64, u32, Option<u64>)>;

/// Pozycja bez identyfikatorów: nagranie, nazwa, pauzy, znaczniki, opisy części.
type ItemState = (
    MediaId,
    Option<String>,
    Vec<tp_core::PauseOverride>,
    Vec<(u64, String, Option<u32>)>,
    Vec<tp_core::PartNote>,
);

/// Porównywalna zawartość playlisty (bez identyfikatorów i nazwy playlisty).
#[derive(Debug, PartialEq, Eq, Clone)]
struct State {
    items: Vec<ItemState>,
    line: LineState,
    lists: Vec<(String, LineState)>,
}

fn line_state(line: &tp_core::DetailLine) -> LineState {
    line.items
        .iter()
        .map(|i| {
            let start = line.start.filter(|m| m.item == i.id).map(|m| m.at);
            (
                i.recording.as_str().to_owned(),
                i.range.start,
                i.range.end,
                i.gap_after_ms,
                start,
            )
        })
        .collect()
}

fn state(s: &Store, pl: PlaylistId) -> State {
    let items = s
        .items(pl)
        .unwrap()
        .into_iter()
        .map(|i| {
            let markers = s
                .markers(i.id)
                .unwrap()
                .into_iter()
                .map(|m| (m.at, m.label, m.color))
                .collect();
            (
                i.media,
                i.title,
                s.pause_overrides(i.id).unwrap(),
                markers,
                s.part_notes(i.id).unwrap(),
            )
        })
        .collect();
    let lists = s
        .detail_lists(pl)
        .unwrap()
        .into_iter()
        .map(|l| (l.name, line_state(&l.line)))
        .collect();
    State {
        items,
        line: line_state(&s.detail_line(pl).unwrap()),
        lists,
    }
}

/// Liczba wierszy w każdej tabeli zawartości playlist (do sprawdzenia „nic nie zostało”).
fn row_counts(s: &Store) -> Vec<(&'static str, i64)> {
    [
        "playlist",
        "playlist_item",
        "segment_override",
        "marker",
        "part_note",
        "detail_list",
        "detail_item",
        "undo_log",
    ]
    .into_iter()
    .map(|t| {
        let n = s
            .conn()
            .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .unwrap();
        (t, n)
    })
    .collect()
}

/// Bogata playlista: dwie pozycje z pauzami, znacznikami, opisem części i własną nazwą,
/// linia z trzema częściami i znacznikiem Start, dwie zapisane listy (druga ze Startem).
fn rich(e: &mut Env) -> (PlaylistId, MediaId, MediaId, MediaId) {
    let a = e.media("Lekcja 1.mp3", b"nagranie A");
    let b = e.media("Lekcja 2.mp3", b"nagranie B");
    let c = e.media("Lekcja 3.mp3", b"nagranie C");
    let s = &mut e.store;
    let pl = s.create_playlist("Tydzień 1").unwrap();
    let ia = s.add_media_to_playlist(pl, a).unwrap().created_items[0];
    let ib = s.add_media_to_playlist(pl, b).unwrap().created_items[0];
    s.execute(pl, Command::set_pause(ia, 500, Some(PauseAction::Skip)))
        .unwrap();
    s.execute(
        pl,
        Command::set_pause(ia, 900, Some(PauseAction::Length { ms: 1500 })),
    )
    .unwrap();
    s.execute(pl, Command::add_marker(ia, NewMarker::new(100, "Początek")))
        .unwrap();
    let mut colored = NewMarker::new(300, "Refren");
    colored.color = Some(0x00ff_8800);
    s.execute(pl, Command::add_marker(ib, colored)).unwrap();
    describe(s, pl, ib, "Dialog w sklepie");
    s.execute(
        pl,
        Command::new(
            tp_store::CommandKind::ItemRename,
            tp_store::Edit::RenameItem {
                item: ib,
                title: Some("Sklep".into()),
            },
        ),
    )
    .unwrap();

    // Lista „L1” z dwiema częściami.
    s.execute(
        pl,
        Command::detail_add_many([(a, r(0, 100)), (b, r(50, 150))], None),
    )
    .unwrap();
    s.execute(pl, Command::detail_list_save("L1")).unwrap();
    // Lista „L2” z trzema częściami i znacznikiem Start.
    let out = s
        .execute(
            pl,
            Command::detail_add_parts([NewDetailPart::new(c, r(10, 90)).with_gap(0)], None),
        )
        .unwrap();
    let ic = out.created_detail_items[0];
    s.execute(
        pl,
        Command::detail_set_start(Some(StartMarker { item: ic, at: 20 })),
    )
    .unwrap();
    s.execute(pl, Command::detail_list_save("L2")).unwrap();
    // Robocza linia: trzy części, Start na drugiej, inne przerwy.
    s.execute(pl, Command::detail_clear()).unwrap();
    let out = s
        .execute(
            pl,
            Command::detail_add_parts(
                [
                    NewDetailPart::new(b, r(0, 40)).with_gap(250),
                    NewDetailPart::new(c, r(100, 200)).with_gap(4000),
                    NewDetailPart::new(a, r(300, 400)),
                ],
                None,
            ),
        )
        .unwrap();
    let second = out.created_detail_items[1];
    s.execute(
        pl,
        Command::detail_set_start(Some(StartMarker {
            item: second,
            at: 150,
        })),
    )
    .unwrap();
    (pl, a, b, c)
}

/// Opis drugiej części pozycji (części ustalone na sztywno).
fn describe(s: &mut Store, pl: PlaylistId, item: ItemId, text: &str) {
    let parts = [r(0, 200), r(400, 800)];
    let notes = s.part_notes(item).unwrap();
    let cmd = Command::part_note(item, &parts, &notes, 1, text).unwrap();
    s.execute(pl, cmd).unwrap();
}

// ---------------------------------------------------------------------------------------------
// Testy
// ---------------------------------------------------------------------------------------------

#[test]
fn pelna_kopia_wszystkich_elementow() {
    let mut e = env();
    let (pl, ..) = rich(&mut e);
    let before = state(&e.store, pl);
    assert_eq!(before.items.len(), 2);
    assert_eq!(before.line.len(), 3);
    assert_eq!(before.lists.len(), 2);
    assert!(before.line[1].4.is_some(), "Start w roboczej linii");
    assert!(before.lists[1].1[2].4.is_some(), "Start w liście L2");

    let (copy, report) = e.store.duplicate_playlist(pl, "  Kopia  ").unwrap();
    assert_ne!(copy, pl);
    assert_eq!(state(&e.store, copy), before);
    assert_eq!(
        report,
        tp_store::DuplicateReport {
            items: 2,
            line_parts: 3,
            lists: 2,
            list_parts: 5,
            missing_recordings: 0,
            files_added: 0,
            files_not_added: 0,
        }
    );

    // Nazwa przycięta, kopia na końcu listy playlist, historia pusta.
    let rec = e.store.playlist(copy).unwrap().unwrap();
    assert_eq!(rec.name, "Kopia");
    assert_eq!(e.store.playlists().unwrap().last().unwrap().id, copy);
    let h = e.store.history_status(copy).unwrap();
    assert!(!h.can_undo() && !h.can_redo());
    assert!(e.store.undo(copy).unwrap().is_none());

    // Kopia jest niezależna: zmiana w niej nie dotyka źródła i odwrotnie.
    e.store.execute(copy, Command::detail_clear()).unwrap();
    let first = e.store.items(copy).unwrap()[0].id;
    e.store
        .execute(copy, Command::add_marker(first, NewMarker::new(7, "Nowy")))
        .unwrap();
    assert_eq!(state(&e.store, pl), before);
    // Cofnięcie w kopii cofa tylko jej własne kroki.
    e.store.undo(copy).unwrap().unwrap();
    e.store.undo(copy).unwrap().unwrap();
    assert_eq!(state(&e.store, copy), before);
    assert!(e.store.undo(copy).unwrap().is_none());
}

#[test]
fn zrodlo_bez_zmian() {
    let mut e = env();
    let (pl, ..) = rich(&mut e);
    let before = state(&e.store, pl);
    let rec_before = e.store.playlist(pl).unwrap().unwrap();
    let hist_before = e.store.history_status(pl).unwrap();
    let ids_before: Vec<_> = e.store.items(pl).unwrap();
    let line_ids: Vec<_> = e
        .store
        .detail_line(pl)
        .unwrap()
        .items
        .iter()
        .map(|i| i.id)
        .collect();

    e.store.duplicate_playlist(pl, "Kopia").unwrap();

    assert_eq!(state(&e.store, pl), before);
    assert_eq!(e.store.playlist(pl).unwrap().unwrap(), rec_before);
    assert_eq!(e.store.history_status(pl).unwrap(), hist_before);
    assert_eq!(e.store.items(pl).unwrap(), ids_before);
    let line_after: Vec<_> = e
        .store
        .detail_line(pl)
        .unwrap()
        .items
        .iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(line_after, line_ids);
    // Historia źródła nadal działa (cofa ostatni krok: znacznik Start).
    let out = e.store.undo(pl).unwrap().unwrap();
    assert!(out.recorded);
    assert!(e.store.detail_line(pl).unwrap().start.is_none());
}

/// Błąd wstrzyknięty wyzwalaczem `RAISE(ABORT)` na kolejnych tabelach (od pierwszego
/// wstawienia do ostatniego): nie zostaje żaden wiersz kopii, źródło jest bez zmian.
#[test]
fn blad_w_polowie_nic_nie_zostawia() {
    let mut e = env();
    let (pl, ..) = rich(&mut e);
    let before = state(&e.store, pl);
    let counts = row_counts(&e.store);
    let playlists = e.store.playlists().unwrap();

    let cases = [
        // Po wstawieniu playlisty i pierwszej pozycji – druga pozycja.
        "playlist_item WHEN (SELECT COUNT(*) FROM playlist_item WHERE playlist_id = NEW.playlist_id) >= 1",
        "segment_override",
        "marker",
        "part_note",
        // Robocza linia już skopiowana, lista jeszcze nie.
        "detail_list",
        // Pierwsza lista z częściami jest już skopiowana, druga lista – nie.
        "detail_item WHEN NEW.list_id IS NOT NULL AND (SELECT COUNT(*) FROM detail_list WHERE playlist_id = NEW.playlist_id) >= 2",
    ];
    for case in cases {
        e.store
            .conn()
            .execute_batch(&format!(
                "CREATE TEMP TRIGGER fail_copy BEFORE INSERT ON {case}
                 BEGIN SELECT RAISE(ABORT, 'test: wstrzyknięty błąd'); END;"
            ))
            .unwrap();
        let err = e.store.duplicate_playlist(pl, "Kopia").unwrap_err();
        assert!(matches!(err, Error::Sqlite(_)), "{case}: {err:?}");
        e.store
            .conn()
            .execute_batch("DROP TRIGGER fail_copy")
            .unwrap();

        assert_eq!(row_counts(&e.store), counts, "{case}");
        assert_eq!(e.store.playlists().unwrap(), playlists, "{case}");
        assert_eq!(state(&e.store, pl), before, "{case}");
    }

    // Po usunięciu wyzwalacza kopia się udaje (transakcja nie została otwarta).
    let (copy, _) = e.store.duplicate_playlist(pl, "Kopia").unwrap();
    assert_eq!(state(&e.store, copy), before);
}

#[test]
fn nazwa_i_brak_zrodla() {
    let mut e = env();
    let (pl, ..) = rich(&mut e);
    let counts = row_counts(&e.store);
    for bad in ["", "   ", "a\nb", &"x".repeat(201)] {
        assert!(matches!(
            e.store.duplicate_playlist(pl, bad),
            Err(Error::InvalidName)
        ));
    }
    assert!(matches!(
        e.store.duplicate_playlist(PlaylistId(9999), "Kopia"),
        Err(Error::NotFound {
            what: "playlista",
            id: 9999
        })
    ));
    assert_eq!(row_counts(&e.store), counts);

    // Powtórzona nazwa jest dozwolona, jak w `create_playlist`.
    let (copy, _) = e.store.duplicate_playlist(pl, "Tydzień 1").unwrap();
    assert_eq!(e.store.playlist(copy).unwrap().unwrap().name, "Tydzień 1");

    // Pusta playlista: pusta kopia.
    let empty = e.store.create_playlist("Pusta").unwrap();
    let (copy, report) = e.store.duplicate_playlist(empty, "Pusta 2").unwrap();
    assert_eq!(report, tp_store::DuplicateReport::default());
    assert!(e.store.items(copy).unwrap().is_empty());
    assert!(e.store.detail_line(copy).unwrap().items.is_empty());
}

/// Części, których nagranie usunięto z biblioteki („Usuń mimo to”), są kopiowane jako
/// „brak nagrania” i liczone w raporcie; ponowny import przywraca je w kopii.
#[test]
fn czesci_bez_nagrania_w_raporcie() {
    let mut e = env();
    let (pl, _, _, c) = rich(&mut e);
    // C nie jest pozycją playlisty, jest tylko w linii (1 część) i w liście L2 (1 część).
    e.store.remove_media_with(c, MediaHistory::Keep).unwrap();
    let before = state(&e.store, pl);

    let (copy, report) = e.store.duplicate_playlist(pl, "Kopia").unwrap();
    assert_eq!(report.missing_recordings, 2);
    assert_eq!(report.line_parts, 3);
    assert_eq!(report.list_parts, 5);
    assert_eq!(state(&e.store, copy), before);
    let entries = e.store.detail_entries(copy).unwrap();
    assert_eq!(entries[1].state, tp_store::RecordingState::NotInLibrary);
    assert_eq!(entries[1].name, "Lekcja 3.mp3");

    // Ponowny import tego samego pliku przywraca część w kopii.
    e.media("Lekcja 3.mp3", b"nagranie C");
    let entries = e.store.detail_entries(copy).unwrap();
    assert!(entries.iter().all(|x| x.state.is_ready()));
}

#[test]
fn kopia_przetrwa_ponowne_otwarcie() {
    let mut e = env();
    let (pl, ..) = rich(&mut e);
    let before = state(&e.store, pl);
    let (copy, _) = e.store.duplicate_playlist(pl, "Kopia").unwrap();
    e.reopen();
    assert_eq!(state(&e.store, copy), before);
    assert_eq!(state(&e.store, pl), before);
    assert_eq!(e.store.playlist(copy).unwrap().unwrap().name, "Kopia");
    assert!(!e.store.history_status(copy).unwrap().can_undo());
    assert!(e.store.history_status(pl).unwrap().can_undo());
}

/// Pliki spoza playlisty w tej samej transakcji: pozycja z innej playlisty (z modyfikacjami),
/// samo nagranie i pliki, których już nie ma (pominięte, policzone).
#[test]
fn dodatkowe_pliki_w_tej_samej_transakcji() {
    let mut e = env();
    let (pl, a, _, c) = rich(&mut e);
    let before = state(&e.store, pl);
    let other = e.store.create_playlist("Inna").unwrap();
    let foreign = e
        .store
        .add_media_to_playlist(other, a)
        .unwrap()
        .created_items[0];
    e.store
        .execute(
            other,
            Command::add_marker(foreign, NewMarker::new(42, "Obcy")),
        )
        .unwrap();
    let extra = [
        FileRef::media(c),
        FileRef::item(a, foreign),
        FileRef::media(MediaId(9999)),
        FileRef::item(a, ItemId(9999)),
    ];

    let (copy, report) = e
        .store
        .duplicate_playlist_with(pl, "Kopia", &extra)
        .unwrap();
    assert_eq!((report.files_added, report.files_not_added), (2, 2));
    let after = state(&e.store, copy);
    assert_eq!(after.items[..2], before.items[..]);
    assert_eq!(after.items.len(), 4);
    assert_eq!(after.items[2], (c, None, vec![], vec![], vec![]));
    assert_eq!(after.items[3].0, a);
    assert_eq!(after.items[3].3, vec![(42, "Obcy".to_owned(), None)]);
    assert_eq!((after.line, after.lists), (before.line, before.lists));
    assert!(!e.store.history_status(copy).unwrap().can_undo());

    // Błąd w środku dopisywania cofa też skopiowaną część.
    let counts = row_counts(&e.store);
    e.store
        .conn()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_copy BEFORE INSERT ON marker
             WHEN NEW.label = 'Obcy' BEGIN SELECT RAISE(ABORT, 'test'); END;",
        )
        .unwrap();
    assert!(e
        .store
        .duplicate_playlist_with(pl, "Kopia 2", &extra)
        .is_err());
    assert_eq!(row_counts(&e.store), counts);
}
