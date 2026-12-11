//! Komendy i historia cofania/ponawiania (PLAN.md §3.3 „Undo/Redo”).

use rusqlite::params;
use tp_core::{PauseAction, PauseOverride};
use tp_store::{
    Command, CommandKind, DataDir, Edit, Error, ItemId, MediaHistory, MediaId, NewMarker,
    PlaylistId, Store, HISTORY_LIMIT,
};

struct Fixture {
    store: Store,
    media: MediaId,
    pl: PlaylistId,
    item: ItemId,
    // Ostatnie pole: pola są zwalniane w kolejności deklaracji, więc sklep (otwarta
    // baza SQLite) musi się zamknąć przed usunięciem katalogu tymczasowego (Windows).
    dir: tempfile::TempDir,
}

fn new_playlist(store: &Store, name: &str) -> PlaylistId {
    store
        .conn()
        .execute(
            "INSERT INTO playlist (name, created_at, updated_at) VALUES (?1, 0, 0)",
            [name],
        )
        .unwrap();
    PlaylistId(store.conn().last_insert_rowid())
}

fn add_item(store: &mut Store, pl: PlaylistId, media: MediaId) -> ItemId {
    let out = store
        .execute(
            pl,
            Command::new(
                CommandKind::ItemAdd,
                Edit::AddItem {
                    media,
                    title: None,
                    index: None,
                    overrides: vec![],
                    markers: vec![],
                },
            ),
        )
        .unwrap();
    out.created_items[0]
}

fn setup() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(dir.path())).unwrap();
    let src = dir.path().join("lekcja.mp3");
    std::fs::write(&src, b"ID3 dane testowe").unwrap();
    let media = store.import_file(&src).unwrap().media.id;
    let pl = new_playlist(&store, "Tydzień 1");
    let item = add_item(&mut store, pl, media);
    store.clear_history(pl).unwrap();
    Fixture {
        dir,
        store,
        media,
        pl,
        item,
    }
}

fn skip(at: u64) -> PauseOverride {
    PauseOverride {
        at,
        action: PauseAction::Skip,
    }
}

fn len(at: u64, ms: u32) -> PauseOverride {
    PauseOverride {
        at,
        action: PauseAction::Length { ms },
    }
}

fn labels(store: &Store, item: ItemId) -> Vec<String> {
    store
        .markers(item)
        .unwrap()
        .into_iter()
        .map(|m| m.label)
        .collect()
}

fn undo_rows(store: &Store) -> i64 {
    store
        .conn()
        .query_row("SELECT COUNT(*) FROM undo_log", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn zmiana_pauzy_cofniecie_i_ponowienie() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    let st = f.store.history_status(pl).unwrap();
    assert!(!st.can_undo() && !st.can_redo());

    let out = f
        .store
        .execute(
            pl,
            Command::set_pause(item, 1000, Some(PauseAction::Length { ms: 2500 })),
        )
        .unwrap();
    assert!(out.recorded);
    assert!(out.affected.items.contains(&item));
    assert!(!out.affected.item_list);
    f.store
        .execute(pl, Command::set_pause(item, 1000, Some(PauseAction::Skip)))
        .unwrap();
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![skip(1000)]);

    let st = f.store.history_status(pl).unwrap();
    assert_eq!(st.undo, Some(CommandKind::PauseSkip));
    assert_eq!(st.undo_steps, 2);

    let u = f.store.undo(pl).unwrap().unwrap();
    assert_eq!(u.kind, CommandKind::PauseSkip);
    assert!(u.affected.items.contains(&item));
    assert_eq!(
        f.store.pause_overrides(item).unwrap(),
        vec![len(1000, 2500)]
    );
    f.store.undo(pl).unwrap().unwrap();
    assert!(f.store.pause_overrides(item).unwrap().is_empty());
    assert!(f.store.undo(pl).unwrap().is_none(), "nie ma czego cofać");

    let st = f.store.history_status(pl).unwrap();
    assert_eq!(st.redo, Some(CommandKind::PauseLength));
    assert_eq!((st.undo_steps, st.redo_steps), (0, 2));

    f.store.redo(pl).unwrap().unwrap();
    f.store.redo(pl).unwrap().unwrap();
    assert!(f.store.redo(pl).unwrap().is_none(), "nie ma czego ponawiać");
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![skip(1000)]);

    // Przywrócenie oryginalnej pauzy też jest krokiem historii.
    f.store
        .execute(pl, Command::set_pause(item, 1000, None))
        .unwrap();
    assert!(f.store.pause_overrides(item).unwrap().is_empty());
    assert_eq!(
        f.store.history_status(pl).unwrap().undo,
        Some(CommandKind::PauseRestore)
    );
    f.store.undo(pl).unwrap();
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![skip(1000)]);
}

#[test]
fn komenda_zlozona_to_jeden_krok() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    let old = f
        .store
        .execute(pl, Command::add_marker(item, NewMarker::new(10, "stary")))
        .unwrap()
        .created_markers[0];
    f.store
        .execute(pl, Command::set_pause(item, 5, Some(PauseAction::Skip)))
        .unwrap();

    // Auto-podział: usuwa stary znacznik, dodaje trzy nowe i zmienia pauzę – jeden krok.
    let mut cmd = Command::composite(
        CommandKind::AutoSplit,
        (1..=3).map(|n| Edit::AddMarker {
            item,
            marker: NewMarker::new(n * 1000, format!("Część {n}")),
        }),
    );
    cmd.push(Edit::RemoveMarker { id: old });
    cmd.push(Edit::SetPause {
        item,
        at: 5,
        action: Some(PauseAction::Length { ms: 300 }),
    });
    let out = f.store.execute(pl, cmd).unwrap();
    assert_eq!(out.created_markers.len(), 3);
    assert_eq!(labels(&f.store, item), ["Część 1", "Część 2", "Część 3"]);
    let st = f.store.history_status(pl).unwrap();
    assert_eq!(st.undo, Some(CommandKind::AutoSplit));
    assert_eq!(st.undo_steps, 3);

    f.store.undo(pl).unwrap().unwrap();
    assert_eq!(labels(&f.store, item), ["stary"]);
    assert_eq!(f.store.marker(old).unwrap().unwrap().label, "stary");
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![skip(5)]);
    assert_eq!(f.store.history_status(pl).unwrap().undo_steps, 2);

    f.store.redo(pl).unwrap().unwrap();
    assert_eq!(labels(&f.store, item), ["Część 1", "Część 2", "Część 3"]);
    // Ponowienie odtwarza te same identyfikatory.
    let ids: Vec<_> = f
        .store
        .markers(item)
        .unwrap()
        .iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, out.created_markers);
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![len(5, 300)]);
}

#[test]
fn nowa_akcja_po_cofnieciu_czysci_ponawianie() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    for at in [100, 200, 300] {
        f.store
            .execute(pl, Command::set_pause(item, at, Some(PauseAction::Skip)))
            .unwrap();
    }
    f.store.undo(pl).unwrap();
    f.store.undo(pl).unwrap();
    assert_eq!(f.store.history_status(pl).unwrap().redo_steps, 2);

    f.store
        .execute(pl, Command::add_marker(item, NewMarker::new(7, "nowy")))
        .unwrap();
    let st = f.store.history_status(pl).unwrap();
    assert_eq!((st.undo_steps, st.redo_steps), (2, 0));
    assert!(f.store.redo(pl).unwrap().is_none());

    // Kolejność cofania: najpierw znacznik, potem pauza 100.
    f.store.undo(pl).unwrap();
    assert!(f.store.markers(item).unwrap().is_empty());
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![skip(100)]);
    f.store.undo(pl).unwrap();
    assert!(f.store.pause_overrides(item).unwrap().is_empty());
}

#[test]
fn komenda_bez_skutku_nie_trafia_do_historii() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    f.store
        .execute(pl, Command::set_pause(item, 50, Some(PauseAction::Skip)))
        .unwrap();
    f.store
        .execute(pl, Command::set_pause(item, 60, Some(PauseAction::Skip)))
        .unwrap();
    f.store.undo(pl).unwrap();

    // Ta sama wartość, pusta komenda złożona, przywrócenie niezmienionej pauzy.
    for cmd in [
        Command::set_pause(item, 50, Some(PauseAction::Skip)),
        Command::composite(CommandKind::Batch, []),
        Command::set_pause(item, 999, None),
    ] {
        let out = f.store.execute(pl, cmd).unwrap();
        assert!(!out.recorded);
        assert!(out.affected.items.is_empty());
    }
    let st = f.store.history_status(pl).unwrap();
    assert_eq!((st.undo_steps, st.redo_steps), (1, 1), "redo nietknięte");
}

#[test]
fn limit_dlugosci_historii() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    assert_eq!(f.store.history_limit(), HISTORY_LIMIT);
    for i in 0..(HISTORY_LIMIT as u32 + 5) {
        f.store
            .execute(
                pl,
                Command::set_pause(item, 1000, Some(PauseAction::Length { ms: i })),
            )
            .unwrap();
    }
    assert_eq!(
        f.store.history_status(pl).unwrap().undo_steps,
        HISTORY_LIMIT
    );

    // Mniejszy limit: najstarsze kroki znikają przy następnej komendzie.
    f.store.set_history_limit(3);
    f.store
        .execute(pl, Command::set_pause(item, 2000, Some(PauseAction::Skip)))
        .unwrap();
    assert_eq!(f.store.history_status(pl).unwrap().undo_steps, 3);
    for _ in 0..3 {
        f.store.undo(pl).unwrap().unwrap();
    }
    assert!(f.store.undo(pl).unwrap().is_none());
    // Zostaje stan sprzed trzech ostatnich kroków (ms = 202), starszych nie da się cofnąć.
    let ms = HISTORY_LIMIT as u32 + 2;
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![len(1000, ms)]);

    // Limit 0 – komendy działają, ale historia nie jest zapisywana.
    f.store.set_history_limit(0);
    f.store
        .execute(pl, Command::set_pause(item, 3000, Some(PauseAction::Skip)))
        .unwrap();
    let st = f.store.history_status(pl).unwrap();
    assert_eq!((st.undo_steps, st.redo_steps), (0, 0));
}

#[test]
fn historia_przetrwa_restart() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    f.store
        .execute(pl, Command::add_marker(item, NewMarker::new(1, "a")))
        .unwrap();
    f.store
        .execute(pl, Command::add_marker(item, NewMarker::new(2, "b")))
        .unwrap();
    f.store.undo(pl).unwrap();
    drop(f.store);

    let mut store = Store::open(DataDir::new(f.dir.path())).unwrap();
    let st = store.history_status(pl).unwrap();
    assert_eq!(st.undo, Some(CommandKind::MarkerAdd));
    assert_eq!((st.undo_steps, st.redo_steps), (1, 1));
    store.redo(pl).unwrap().unwrap();
    assert_eq!(labels(&store, item), ["a", "b"]);
    store.undo(pl).unwrap();
    store.undo(pl).unwrap();
    assert!(store.markers(item).unwrap().is_empty());
}

#[test]
fn blad_w_srodku_komendy_zlozonej_nic_nie_zmienia() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    f.store
        .execute(pl, Command::set_pause(item, 1, Some(PauseAction::Skip)))
        .unwrap();
    f.store
        .execute(pl, Command::set_pause(item, 2, Some(PauseAction::Skip)))
        .unwrap();
    f.store.undo(pl).unwrap();
    let rows_before = undo_rows(&f.store);

    let cmd = Command::composite(
        CommandKind::AutoSplit,
        [
            Edit::AddMarker {
                item,
                marker: NewMarker::new(10, "Część 1"),
            },
            Edit::SetPause {
                item,
                at: 1,
                action: None,
            },
            Edit::RemoveMarker {
                id: tp_store::MarkerId(9999),
            },
        ],
    );
    let err = f.store.execute(pl, cmd).unwrap_err();
    assert!(
        matches!(
            err,
            Error::NotFound {
                what: "znacznik",
                ..
            }
        ),
        "{err:?}"
    );
    assert!(f.store.markers(item).unwrap().is_empty());
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![skip(1)]);
    assert_eq!(undo_rows(&f.store), rows_before);
    let st = f.store.history_status(pl).unwrap();
    assert_eq!(
        (st.undo_steps, st.redo_steps),
        (1, 1),
        "redo nie wyczyszczone"
    );

    // Błąd zgłoszony przez bazę (CHECK koloru) też wycofuje całość.
    let bad = Command::composite(
        CommandKind::Batch,
        [
            Edit::SetPause {
                item,
                at: 1,
                action: None,
            },
            Edit::AddMarker {
                item,
                marker: NewMarker {
                    at: 0,
                    label: "zły kolor".into(),
                    color: Some(0x0100_0000),
                },
            },
        ],
    );
    assert!(matches!(
        f.store.execute(pl, bad).unwrap_err(),
        Error::Sqlite(_)
    ));
    assert_eq!(f.store.pause_overrides(item).unwrap(), vec![skip(1)]);
    assert_eq!(undo_rows(&f.store), rows_before);
}

#[test]
fn komenda_niewykonalna_nie_zmienia_stanu() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    let other = new_playlist(&f.store, "Inna");
    let other_item = add_item(&mut f.store, other, f.media);
    let rows_before = undo_rows(&f.store);

    // Pozycja z innej playlisty.
    let err = f
        .store
        .execute(
            pl,
            Command::set_pause(other_item, 1, Some(PauseAction::Skip)),
        )
        .unwrap_err();
    assert!(matches!(err, Error::WrongPlaylist));
    // Nieistniejąca pozycja, znacznik i playlista.
    let err = f
        .store
        .execute(
            pl,
            Command::set_pause(ItemId(4242), 1, Some(PauseAction::Skip)),
        )
        .unwrap_err();
    assert!(matches!(
        err,
        Error::NotFound {
            what: "pozycja",
            ..
        }
    ));
    let err = f
        .store
        .execute(
            pl,
            Command::update_marker(tp_store::MarkerId(1), NewMarker::new(0, "x")),
        )
        .unwrap_err();
    assert!(matches!(
        err,
        Error::NotFound {
            what: "znacznik",
            ..
        }
    ));
    let err = f
        .store
        .execute(
            PlaylistId(777),
            Command::set_pause(item, 1, Some(PauseAction::Skip)),
        )
        .unwrap_err();
    assert!(matches!(
        err,
        Error::NotFound {
            what: "playlista",
            ..
        }
    ));
    // Ramka poza zakresem kolumny INTEGER.
    let err = f
        .store
        .execute(
            pl,
            Command::set_pause(item, u64::MAX, Some(PauseAction::Skip)),
        )
        .unwrap_err();
    assert!(matches!(err, Error::InvalidData(_)));
    // Nagranie spoza biblioteki.
    let err = f
        .store
        .execute(
            pl,
            Command::new(
                CommandKind::ItemAdd,
                Edit::AddItem {
                    media: MediaId(555),
                    title: None,
                    index: None,
                    overrides: vec![],
                    markers: vec![],
                },
            ),
        )
        .unwrap_err();
    assert!(matches!(err, Error::Sqlite(_)));

    assert!(f.store.pause_overrides(item).unwrap().is_empty());
    assert!(f.store.pause_overrides(other_item).unwrap().is_empty());
    assert_eq!(undo_rows(&f.store), rows_before);
}

#[test]
fn rozbieznosc_danych_blokuje_cofniecie_bez_zmian() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    let m = f
        .store
        .execute(pl, Command::add_marker(item, NewMarker::new(5, "a")))
        .unwrap()
        .created_markers[0];
    f.store
        .execute(pl, Command::set_pause(item, 9, Some(PauseAction::Skip)))
        .unwrap();
    // Zmiana z pominięciem komend.
    f.store
        .conn()
        .execute("UPDATE marker SET label = 'ręcznie' WHERE id = ?1", [m.0])
        .unwrap();

    // Pierwsze cofnięcie (pauza) działa, drugie (znacznik) wykrywa rozbieżność.
    f.store.undo(pl).unwrap().unwrap();
    let err = f.store.undo(pl).unwrap_err();
    assert!(matches!(err, Error::HistoryMismatch(_)), "{err:?}");
    assert_eq!(labels(&f.store, item), ["ręcznie"]);
    let st = f.store.history_status(pl).unwrap();
    assert_eq!((st.undo_steps, st.redo_steps), (1, 1));

    f.store.clear_history(pl).unwrap();
    assert!(!f.store.history_status(pl).unwrap().can_undo());
}

#[test]
fn historie_playlist_sa_niezalezne_a_id_nie_sa_ponownie_uzywane() {
    let mut f = setup();
    let (a, item_a) = (f.pl, f.item);
    let b = new_playlist(&f.store, "B");
    let item_b = add_item(&mut f.store, b, f.media);

    // A: dodaj i usuń znacznik (to najwyższe id w tabeli).
    let m = f
        .store
        .execute(a, Command::add_marker(item_a, NewMarker::new(1, "A")))
        .unwrap()
        .created_markers[0];
    f.store.execute(a, Command::remove_marker(m)).unwrap();
    // B: nowy znacznik nie może dostać id usuniętego znacznika z A.
    let mb = f
        .store
        .execute(b, Command::add_marker(item_b, NewMarker::new(1, "B")))
        .unwrap()
        .created_markers[0];
    assert_ne!(mb, m);

    // Cofnięcie w A przywraca znacznik pod tym samym id; B bez zmian.
    f.store.undo(a).unwrap().unwrap();
    assert_eq!(f.store.marker(m).unwrap().unwrap().label, "A");
    assert_eq!(labels(&f.store, item_b), ["B"]);
    assert_eq!(f.store.history_status(b).unwrap().undo_steps, 2);

    // To samo dla pozycji playlisty.
    f.store
        .execute(
            a,
            Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item: item_a }),
        )
        .unwrap();
    let new_b = add_item(&mut f.store, b, f.media);
    assert_ne!(new_b, item_a);
    f.store.undo(a).unwrap().unwrap();
    assert_eq!(labels(&f.store, item_a), ["A"]);
}

fn item_order(store: &Store, pl: PlaylistId) -> Vec<ItemId> {
    let mut st = store
        .conn()
        .prepare("SELECT id FROM playlist_item WHERE playlist_id = ?1 ORDER BY position, id")
        .unwrap();
    st.query_map([pl.0], |r| Ok(ItemId(r.get(0)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn pozycje_playlisty_dodawanie_przenoszenie_usuwanie() {
    let mut f = setup();
    let (pl, first) = (f.pl, f.item);
    let second = add_item(&mut f.store, pl, f.media);
    f.store.clear_history(pl).unwrap();

    // Dodanie z modyfikacjami na początek listy.
    let out = f
        .store
        .execute(
            pl,
            Command::new(
                CommandKind::ItemAdd,
                Edit::AddItem {
                    media: f.media,
                    title: Some("Dialog".into()),
                    index: Some(0),
                    overrides: vec![skip(10), len(20, 700)],
                    markers: vec![NewMarker::new(15, "Zadanie 1")],
                },
            ),
        )
        .unwrap();
    let third = out.created_items[0];
    assert!(out.affected.item_list);
    assert_eq!(item_order(&f.store, pl), [third, first, second]);
    assert_eq!(
        f.store.pause_overrides(third).unwrap(),
        vec![skip(10), len(20, 700)]
    );

    // Przeniesienie na koniec, zmiana nazwy, usunięcie – i cofnięcie wszystkiego.
    f.store
        .execute(
            pl,
            Command::new(
                CommandKind::ItemMove,
                Edit::MoveItem {
                    item: third,
                    index: 99,
                },
            ),
        )
        .unwrap();
    assert_eq!(item_order(&f.store, pl), [first, second, third]);
    // Przeniesienie na to samo miejsce nic nie robi.
    let out = f
        .store
        .execute(
            pl,
            Command::new(
                CommandKind::ItemMove,
                Edit::MoveItem {
                    item: third,
                    index: 2,
                },
            ),
        )
        .unwrap();
    assert!(!out.recorded);
    f.store
        .execute(
            pl,
            Command::new(
                CommandKind::ItemRename,
                Edit::RenameItem {
                    item: third,
                    title: None,
                },
            ),
        )
        .unwrap();
    f.store
        .execute(
            pl,
            Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item: third }),
        )
        .unwrap();
    assert_eq!(item_order(&f.store, pl), [first, second]);
    assert!(f.store.markers(third).unwrap().is_empty());

    f.store.undo(pl).unwrap().unwrap(); // usunięcie
    assert_eq!(item_order(&f.store, pl), [first, second, third]);
    assert_eq!(labels(&f.store, third), ["Zadanie 1"]);
    assert_eq!(f.store.pause_overrides(third).unwrap().len(), 2);
    f.store.undo(pl).unwrap().unwrap(); // nazwa
    let title: Option<String> = f
        .store
        .conn()
        .query_row(
            "SELECT title FROM playlist_item WHERE id = ?1",
            [third.0],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(title.as_deref(), Some("Dialog"));
    f.store.undo(pl).unwrap().unwrap(); // przeniesienie
    assert_eq!(item_order(&f.store, pl), [third, first, second]);
    f.store.undo(pl).unwrap().unwrap(); // dodanie
    assert_eq!(item_order(&f.store, pl), [first, second]);
    assert!(f.store.pause_overrides(third).unwrap().is_empty());

    for _ in 0..4 {
        f.store.redo(pl).unwrap().unwrap();
    }
    assert_eq!(item_order(&f.store, pl), [first, second]);
    assert!(f.store.undo(pl).unwrap().is_some());
}

#[test]
fn wyslij_do_playlisty_kopiuje_modyfikacje_i_cofa_sie_w_docelowej() {
    let mut f = setup();
    let (src_pl, src) = (f.pl, f.item);
    f.store
        .execute(
            src_pl,
            Command::set_pause(src, 100, Some(PauseAction::Skip)),
        )
        .unwrap();
    f.store
        .execute(
            src_pl,
            Command::add_marker(src, NewMarker::new(50, "Zadanie 2a")),
        )
        .unwrap();
    let target = new_playlist(&f.store, "Tydzień 2");

    let out = f
        .store
        .execute(target, Command::send_to_playlist(src))
        .unwrap();
    let copy = out.created_items[0];
    assert_ne!(copy, src);
    assert_eq!(f.store.pause_overrides(copy).unwrap(), vec![skip(100)]);
    assert_eq!(labels(&f.store, copy), ["Zadanie 2a"]);

    // Kopia ma własne modyfikacje.
    f.store
        .execute(target, Command::set_pause(copy, 100, None))
        .unwrap();
    assert_eq!(f.store.pause_overrides(src).unwrap(), vec![skip(100)]);

    assert_eq!(
        f.store.history_status(src_pl).unwrap().undo_steps,
        2,
        "źródło bez nowego kroku"
    );
    f.store.undo(target).unwrap();
    let u = f.store.undo(target).unwrap().unwrap();
    assert_eq!(u.kind, CommandKind::SendToPlaylist);
    assert!(item_order(&f.store, target).is_empty());
    assert_eq!(labels(&f.store, src), ["Zadanie 2a"]);
}

#[test]
fn zmiana_nazwy_playlisty() {
    let mut f = setup();
    let pl = f.pl;
    let out = f
        .store
        .execute(
            pl,
            Command::new(
                CommandKind::PlaylistRename,
                Edit::RenamePlaylist {
                    name: "Kurs A1".into(),
                },
            ),
        )
        .unwrap();
    assert!(out.affected.playlist_name);
    let name = |s: &Store| -> String {
        s.conn()
            .query_row("SELECT name FROM playlist WHERE id = ?1", [pl.0], |r| {
                r.get(0)
            })
            .unwrap()
    };
    assert_eq!(name(&f.store), "Kurs A1");
    f.store.undo(pl).unwrap();
    assert_eq!(name(&f.store), "Tydzień 1");
}

#[test]
fn edycja_znacznika() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    let m = f
        .store
        .execute(pl, Command::add_marker(item, NewMarker::new(5, "a")))
        .unwrap()
        .created_markers[0];
    let moved = NewMarker {
        at: 900,
        label: "Zadanie 3".into(),
        color: Some(0x00_80_FF),
    };
    f.store
        .execute(pl, Command::update_marker(m, moved.clone()))
        .unwrap();
    let got = f.store.marker(m).unwrap().unwrap();
    assert_eq!(
        (got.at, got.label.as_str(), got.color),
        (900, "Zadanie 3", Some(0x00_80_FF))
    );
    assert!(
        !f.store
            .execute(pl, Command::update_marker(m, moved))
            .unwrap()
            .recorded
    );
    f.store.undo(pl).unwrap();
    let got = f.store.marker(m).unwrap().unwrap();
    assert_eq!((got.at, got.label.as_str(), got.color), (5, "a", None));
}

#[test]
fn historia_wskazuje_nagrania_do_przywrocenia() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    assert!(!f.store.history_references_media(f.media).unwrap());
    f.store
        .execute(
            pl,
            Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item }),
        )
        .unwrap();
    assert!(f.store.history_references_media(f.media).unwrap());
    // Nagranie nie jest już w żadnej playliście, więc biblioteka pozwala je usunąć –
    // wtedy cofnięcie usunięcia pozycji się nie uda i niczego nie zmieni.
    f.store.remove_media(f.media).unwrap();
    assert!(matches!(f.store.undo(pl).unwrap_err(), Error::Sqlite(_)));
    assert!(f.store.history_status(pl).unwrap().can_undo());
}

#[test]
fn czas_zmiany_playlisty_aktualizowany() {
    let mut f = setup();
    let (pl, item) = (f.pl, f.item);
    f.store
        .conn()
        .execute(
            "UPDATE playlist SET updated_at = 0 WHERE id = ?1",
            params![pl.0],
        )
        .unwrap();
    f.store
        .execute(pl, Command::set_pause(item, 1, Some(PauseAction::Skip)))
        .unwrap();
    let t: i64 = f
        .store
        .conn()
        .query_row(
            "SELECT updated_at FROM playlist WHERE id = ?1",
            [pl.0],
            |r| r.get(0),
        )
        .unwrap();
    assert!(t > 0);
}

/// Plik nagrania otwarty bez `FILE_SHARE_DELETE` (jak przez antywirus): nie da się go ani
/// usunąć, ani przenieść.
#[cfg(windows)]
fn lock_file(path: &std::path::Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .unwrap()
}

fn library_names(store: &Store) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(store.dirs().library_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Przegląd Fazy 7, D5: zablokowany plik nagrania – usunięcie się nie udaje i niczego nie
/// zmienia (ani wpisu, ani pliku, ani historii cofania); po zwolnieniu pliku usuwa wszystko
/// w jednej transakcji i nie zostawia plików w bibliotece.
#[cfg(windows)]
#[test]
fn usuniecie_nagrania_z_zablokowanym_plikiem_niczego_nie_zmienia() {
    let mut f = setup();
    let (pl, item, media) = (f.pl, f.item, f.media);
    f.store
        .execute(
            pl,
            Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item }),
        )
        .unwrap();
    assert!(f.store.history_references_media(media).unwrap());
    let rec = f.store.media(media).unwrap().unwrap();
    let path = f.store.media_path(&rec);
    let before = library_names(&f.store);

    let lock = lock_file(&path);
    let err = f
        .store
        .remove_media_with(media, MediaHistory::ClearAll)
        .unwrap_err();
    assert!(matches!(err, Error::Io { .. }), "{err:?}");
    assert!(f.store.media(media).unwrap().is_some(), "wpis usunięty");
    assert!(path.is_file());
    assert!(
        f.store.history_status(pl).unwrap().can_undo(),
        "historia wyczyszczona mimo błędu"
    );
    assert_eq!(library_names(&f.store), before);
    drop(lock);

    f.store
        .remove_media_with(media, MediaHistory::ClearAll)
        .unwrap();
    assert!(f.store.media(media).unwrap().is_none());
    assert!(!path.exists());
    assert_eq!(f.store.history_status(pl).unwrap().undo_steps, 0);
    assert!(library_names(&f.store).is_empty());
}

/// Przegląd Fazy 7, D5: przerwane usuwanie (plik odłożony jako `*.trash-*`, wpis w bazie
/// został) – przy następnym otwarciu plik wraca; odłożony plik bez wpisu jest kasowany.
#[test]
fn przerwane_usuwanie_nagrania_jest_naprawiane_przy_otwarciu() {
    let f = setup();
    let rec = f.store.media(f.media).unwrap().unwrap();
    let path = f.store.media_path(&rec);
    let lib = f.store.dirs().library_dir();
    let trash = lib.join(format!("{}.trash-1-0", rec.file_name()));
    std::fs::rename(&path, &trash).unwrap();
    let orphan = lib.join(format!("{}.mp3.trash-1-1", "0".repeat(64)));
    std::fs::write(&orphan, b"bez wpisu").unwrap();
    let dirs = f.store.dirs().clone();
    drop(f.store);

    let store = Store::open(dirs).unwrap();
    assert!(path.is_file(), "plik nagrania nie wrócił");
    assert!(!trash.exists());
    assert!(!orphan.exists());
    assert!(store.missing_media().unwrap().is_empty());
    // Najpierw zamknij bazę, dopiero potem usuń katalog (na Windows otwarty plik blokuje usunięcie).
    drop(store);
    drop(f.dir);
}
