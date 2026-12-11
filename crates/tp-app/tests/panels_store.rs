//! Operacje paneli plików i playlist na prawdziwej bazie w katalogu tymczasowym
//! (bez `%APPDATA%`): pozycje, kolejność, nazwy, „Zapisz jako…”, usuwanie z biblioteki,
//! stan sesji (panel, zaznaczenie, widok widma).

use std::path::PathBuf;

use tp_app::panels::files::{self, DetailUsage, RemovalCheck, RemovalWarnings};
use tp_app::panels::ops;
use tp_app::waveform::view::TimeView;
use tp_core::PauseAction;
use tp_store::{Command, DataDir, Error, FileRef, MediaId, SessionState, Store, WaveformView};

fn tone() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tp-audio/tests/fixtures/tone.wav")
}

/// Kopia nagrania testowego z inną treścią (inny hash) – drugie nagranie w bibliotece.
fn second_recording(dir: &std::path::Path) -> PathBuf {
    let mut bytes = std::fs::read(tone()).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0x01;
    let path = dir.join("drugie.wav");
    std::fs::write(&path, bytes).unwrap();
    path
}

struct Env {
    store: Store,
    a: MediaId,
    b: MediaId,
    // Ostatnie pole: pola są zwalniane w kolejności deklaracji, więc sklep (otwarta
    // baza SQLite) musi się zamknąć przed usunięciem katalogu tymczasowego (Windows).
    _tmp: tempfile::TempDir,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(DataDir::new(tmp.path().join("data"))).unwrap();
    let a = store.import_file(&tone()).unwrap().media.id;
    let b = store
        .import_file(&second_recording(tmp.path()))
        .unwrap()
        .media
        .id;
    Env {
        _tmp: tmp,
        store,
        a,
        b,
    }
}

fn pause_skip(item: tp_store::ItemId) -> Command {
    Command::set_pause(item, 100, Some(PauseAction::Skip))
}

#[test]
fn pierwsza_zmiana_bez_playlisty_tworzy_ja_z_cala_lista() {
    let mut e = env();
    let panel = vec![FileRef::media(e.a), FileRef::media(e.b)];
    let (pl, item, created) =
        ops::ensure_item(&mut e.store, None, "Moja playlista", &panel, e.b, None).unwrap();
    assert!(created);
    // Wszystkie pliki z listy trafiły do playlisty, w kolejności listy; historia czysta.
    let items = e.store.items(pl).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].media, e.a);
    assert_eq!(items[1].id, item);
    assert_eq!(e.store.history_status(pl).unwrap().undo_steps, 0);
    // Drugi raz ta sama pozycja, bez tworzenia czegokolwiek.
    let (pl2, item2, created2) =
        ops::ensure_item(&mut e.store, Some(pl), "x", &panel, e.b, Some(item)).unwrap();
    assert_eq!((pl2, item2, created2), (pl, item, false));
    assert_eq!(e.store.items(pl).unwrap().len(), 2);
    // Panel odbija playlistę.
    let refs = ops::panel_of(&e.store, pl).unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[1], FileRef::item(e.b, item));
}

#[test]
fn zapisz_jako_kopiuje_zmiany_i_nie_zostawia_historii() {
    let mut e = env();
    let src = e.store.create_playlist("źródło").unwrap();
    let item = e
        .store
        .add_media_to_playlist(src, e.a)
        .unwrap()
        .created_items[0];
    e.store.execute(src, pause_skip(item)).unwrap();
    let panel = ops::panel_of(&e.store, src).unwrap();

    let copy = ops::save_as(&mut e.store, &panel, "  kopia  ").unwrap();
    let items = e.store.items(copy).unwrap();
    assert_eq!(items.len(), 1);
    assert_ne!(items[0].id, item);
    assert_eq!(e.store.pause_overrides(items[0].id).unwrap().len(), 1);
    assert_eq!(e.store.history_status(copy).unwrap().undo_steps, 0);
    assert_eq!(e.store.playlist(copy).unwrap().unwrap().name, "kopia");
    // Źródło bez zmian.
    assert_eq!(e.store.items(src).unwrap().len(), 1);

    // Zła nazwa – nic nie zostaje.
    let before = e.store.playlists().unwrap().len();
    assert!(matches!(
        ops::save_as(&mut e.store, &panel, "   "),
        Err(Error::InvalidName)
    ));
    assert_eq!(e.store.playlists().unwrap().len(), before);
}

/// Uwagi autora 1.1 pkt 1: „Zapisz jako…” zapisuje bieżącą playlistę – pliki, zmiany pauz,
/// opisy części, linię szczegółową (ze Startem i przerwami) i zapisane listy fragmentów.
/// Wcześniej okno wołało `ops::save_as` z samą listą plików: kopia miała pustą linię
/// i żadnych zapisanych list (pierwsza część testu pokazuje to zachowanie).
#[test]
fn zapisz_jako_kopiuje_biezaca_playliste_z_linia_i_listami() {
    use tp_core::{FrameRange, PartNote, StartMarker};
    use tp_store::NewDetailPart;

    let mut e = env();
    let src = e.store.create_playlist("Lekcja").unwrap();
    let a = e
        .store
        .add_media_to_playlist(src, e.a)
        .unwrap()
        .created_items[0];
    e.store.add_media_to_playlist(src, e.b).unwrap();
    e.store.execute(src, pause_skip(a)).unwrap();
    let parts = [FrameRange::new(0, 1000).unwrap()];
    let note = Command::part_note(a, &parts, &[], 0, "Dialog 1").unwrap();
    e.store.execute(src, note).unwrap();
    // Linia: dwie części z różnych nagrań, przerwy 0,3 s i 1,2 s, Start w drugiej.
    let o = e
        .store
        .execute(
            src,
            Command::detail_add_parts(
                [
                    NewDetailPart::new(e.a, FrameRange::new(0, 1000).unwrap()).with_gap(300),
                    NewDetailPart::new(e.b, FrameRange::new(200, 900).unwrap()).with_gap(1200),
                ],
                None,
            ),
        )
        .unwrap();
    let second = o.created_detail_items[1];
    e.store
        .execute(
            src,
            Command::detail_set_start(Some(StartMarker {
                item: second,
                at: 400,
            })),
        )
        .unwrap();
    e.store
        .execute(src, Command::detail_list_save("Zadanie 1"))
        .unwrap();
    e.store
        .execute(src, Command::detail_remove([second]))
        .unwrap();
    e.store
        .execute(src, Command::detail_list_save("Zadanie 2"))
        .unwrap();
    let panel = ops::panel_of(&e.store, src).unwrap();

    // Dawne zachowanie: sama lista plików – linia i zapisane listy przepadały.
    let old = ops::save_as(&mut e.store, &panel, "stara kopia").unwrap();
    assert!(e.store.detail_line(old).unwrap().items.is_empty());
    assert!(e.store.detail_lists(old).unwrap().is_empty());

    let src_steps = e.store.history_status(src).unwrap().undo_steps;
    let (copy, report) = ops::save_playlist_as(&mut e.store, Some(src), &panel, "Kopia").unwrap();
    assert_eq!(
        (
            report.missing_recordings,
            report.files_added,
            report.files_not_added
        ),
        (0, 0, 0)
    );
    assert_eq!(e.store.playlist(copy).unwrap().unwrap().name, "Kopia");
    // Pliki z pauzami i opisami części.
    let items = e.store.items(copy).unwrap();
    assert_eq!(
        items.iter().map(|i| i.media).collect::<Vec<_>>(),
        vec![e.a, e.b]
    );
    assert_eq!(e.store.pause_overrides(items[0].id).unwrap().len(), 1);
    assert_eq!(
        e.store.part_notes(items[0].id).unwrap(),
        vec![PartNote {
            at: PartNote::anchor_of(parts[0]),
            text: "Dialog 1".into()
        }]
    );
    // Linia szczegółowa jak w źródle (zakresy, przerwy).
    let line_of = |store: &tp_store::Store, pl| {
        store
            .detail_line(pl)
            .unwrap()
            .items
            .iter()
            .map(|i| (i.recording.as_str().to_owned(), i.range, i.gap_after_ms))
            .collect::<Vec<_>>()
    };
    assert_eq!(line_of(&e.store, copy), line_of(&e.store, src));
    // Zapisane listy w tej samej kolejności, z tą samą zawartością i znacznikiem Start.
    let lists = |store: &tp_store::Store, pl| {
        store
            .detail_lists(pl)
            .unwrap()
            .into_iter()
            .map(|l| {
                let start = l.line.start.map(|s| {
                    let i = l.line.items.iter().position(|it| it.id == s.item).unwrap();
                    (i, s.at)
                });
                let parts: Vec<_> = l
                    .line
                    .items
                    .iter()
                    .map(|i| (i.range, i.gap_after_ms))
                    .collect();
                (l.name, parts, start)
            })
            .collect::<Vec<_>>()
    };
    let copied = lists(&e.store, copy);
    assert_eq!(copied, lists(&e.store, src));
    assert_eq!(copied.len(), 2);
    assert_eq!(copied[0].2, Some((1, 400)));
    // Kopia bez historii, źródło bez zmian.
    assert_eq!(e.store.history_status(copy).unwrap().undo_steps, 0);
    assert_eq!(e.store.detail_lists(src).unwrap().len(), 2);
    assert_eq!(e.store.history_status(src).unwrap().undo_steps, src_steps);

    // Bez otwartej playlisty – same pliki.
    let (plain, _) = ops::save_playlist_as(&mut e.store, None, &panel, "Pliki").unwrap();
    assert_eq!(e.store.items(plain).unwrap().len(), 2);
}

/// Przegląd po teście D2: pliki z listy bez pozycji źródła trafiają na koniec kopii (ta
/// sama transakcja), plik usunięty z biblioteki jest liczony, a części linii bez nagrania
/// w bibliotece są kopiowane i liczone w raporcie.
#[test]
fn zapisz_jako_dodaje_pliki_spoza_playlisty_i_liczy_brakujace_nagrania() {
    use tp_core::FrameRange;
    use tp_store::{MediaHistory, RecordingState};

    let mut e = env();
    // Trzecie nagranie: tylko w linii szczegółowej, potem usunięte z biblioteki.
    let third = {
        let path = second_recording(e._tmp.path());
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[0] ^= 0x01;
        let path = e._tmp.path().join("trzecie.wav");
        std::fs::write(&path, bytes).unwrap();
        e.store.import_file(&path).unwrap().media.id
    };
    let src = e.store.create_playlist("Lekcja").unwrap();
    e.store.add_media_to_playlist(src, e.a).unwrap();
    e.store
        .execute(
            src,
            Command::detail_add_many(
                [
                    (e.a, FrameRange::new(0, 500).unwrap()),
                    (third, FrameRange::new(0, 500).unwrap()),
                ],
                None,
            ),
        )
        .unwrap();
    e.store
        .remove_media_with(third, MediaHistory::Keep)
        .unwrap();

    // Lista: pozycja źródła, samo nagranie B i nagranie, którego już nie ma.
    let mut panel = ops::panel_of(&e.store, src).unwrap();
    panel.push(FileRef::media(e.b));
    panel.push(FileRef::media(third));
    let (copy, report) = ops::save_playlist_as(&mut e.store, Some(src), &panel, "Kopia").unwrap();
    assert_eq!(report.items, 1);
    assert_eq!((report.files_added, report.files_not_added), (1, 1));
    assert_eq!(report.missing_recordings, 1);
    let media: Vec<_> = e
        .store
        .items(copy)
        .unwrap()
        .iter()
        .map(|i| i.media)
        .collect();
    assert_eq!(media, vec![e.a, e.b]);
    let entries = e.store.detail_entries(copy).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].state, RecordingState::NotInLibrary);
    assert_eq!(e.store.history_status(copy).unwrap().undo_steps, 0);
    // Źródło bez zmian.
    assert_eq!(e.store.items(src).unwrap().len(), 1);
}

#[test]
fn wyslij_do_playlisty_pozycje_i_samo_nagranie() {
    let mut e = env();
    let src = e.store.create_playlist("A").unwrap();
    let dst = e.store.create_playlist("B").unwrap();
    let item = e
        .store
        .add_media_to_playlist(src, e.a)
        .unwrap()
        .created_items[0];
    e.store.execute(src, pause_skip(item)).unwrap();

    ops::send_file(&mut e.store, FileRef::item(e.a, item), dst).unwrap();
    ops::send_file(&mut e.store, FileRef::media(e.b), dst).unwrap();
    let items = e.store.items(dst).unwrap();
    assert_eq!(items.len(), 2);
    // Kopia ma własne modyfikacje; oryginał zostaje.
    assert_eq!(e.store.pause_overrides(items[0].id).unwrap().len(), 1);
    assert_eq!(e.store.pause_overrides(item).unwrap().len(), 1);
    // Cofnięcie w playliście docelowej usuwa ostatnio wysłane.
    e.store.undo(dst).unwrap().unwrap();
    assert_eq!(e.store.items(dst).unwrap().len(), 1);
}

#[test]
fn nazwa_kolejnosc_i_usuniecie_pozycji_z_cofaniem() {
    let mut e = env();
    let pl = e.store.create_playlist("P").unwrap();
    let i1 = e
        .store
        .add_media_to_playlist(pl, e.a)
        .unwrap()
        .created_items[0];
    let i2 = e
        .store
        .add_media_to_playlist(pl, e.b)
        .unwrap()
        .created_items[0];

    ops::rename_item(&mut e.store, i2, files::clean_title("  Dialog 2 ")).unwrap();
    let rows = files::build_rows(&e.store, &ops::panel_of(&e.store, pl).unwrap());
    assert_eq!(rows[1].name, "Dialog 2");
    assert_eq!(rows[0].name, "tone.wav");
    // Pusta nazwa wraca do nazwy pliku.
    ops::rename_item(&mut e.store, i2, files::clean_title("")).unwrap();
    let rows = files::build_rows(&e.store, &ops::panel_of(&e.store, pl).unwrap());
    assert_eq!(rows[1].name, "drugie.wav");

    // Przesunięcie w górę wg planu z panelu.
    let panel = ops::panel_of(&e.store, pl).unwrap();
    let items = e.store.items(pl).unwrap();
    let plan = files::plan_move(&panel, 1, -1, &items).unwrap();
    let (item, to) = plan.playlist_move.unwrap();
    ops::move_item(&mut e.store, item, to).unwrap();
    let order: Vec<_> = e.store.items(pl).unwrap().iter().map(|i| i.id).collect();
    assert_eq!(order, vec![i2, i1]);
    e.store.undo(pl).unwrap().unwrap();
    let order: Vec<_> = e.store.items(pl).unwrap().iter().map(|i| i.id).collect();
    assert_eq!(order, vec![i1, i2]);

    // Usunięcie pozycji też da się cofnąć.
    ops::remove_item(&mut e.store, i1).unwrap();
    assert_eq!(e.store.items(pl).unwrap().len(), 1);
    e.store.undo(pl).unwrap().unwrap();
    assert_eq!(e.store.items(pl).unwrap().len(), 2);
}

#[test]
fn usuwanie_z_biblioteki_sprawdza_playlisty_i_historie() {
    let mut e = env();
    let pl = e.store.create_playlist("P").unwrap();
    let item = e
        .store
        .add_media_to_playlist(pl, e.a)
        .unwrap()
        .created_items[0];

    // Nagranie w playliście – blokada z nazwą playlisty.
    assert_eq!(
        ops::check_removal(&e.store, e.a).unwrap(),
        RemovalCheck::InPlaylists(vec!["P".into()])
    );
    assert!(matches!(
        ops::delete_media(&mut e.store, e.a, true),
        Err(Error::MediaInUse)
    ));
    assert!(e.store.media(e.a).unwrap().is_some());

    // Po usunięciu pozycji historia nadal odwołuje się do nagrania.
    ops::remove_item(&mut e.store, item).unwrap();
    assert_eq!(
        ops::check_removal(&e.store, e.a).unwrap(),
        RemovalCheck::Confirm(RemovalWarnings {
            clears_history: true,
            detail: DetailUsage::default()
        })
    );
    // Bez zgody na czyszczenie nic się nie dzieje.
    assert!(ops::delete_media(&mut e.store, e.a, false).is_err());
    assert!(e.store.media(e.a).unwrap().is_some());
    // Ze zgodą: historia wyczyszczona, nagranie usunięte (plik też).
    let rec = e.store.media(e.a).unwrap().unwrap();
    let path = e.store.media_path(&rec);
    ops::delete_media(&mut e.store, e.a, true).unwrap();
    assert!(e.store.media(e.a).unwrap().is_none());
    assert!(!path.exists());
    assert_eq!(e.store.history_status(pl).unwrap().undo_steps, 0);

    // Drugie nagranie nigdzie nieużywane – wolne.
    assert_eq!(
        ops::check_removal(&e.store, e.b).unwrap(),
        RemovalCheck::Confirm(RemovalWarnings::default())
    );
}

/// W1 (przegląd Fazy 9): nagranie używane tylko w linii szczegółowej albo w zapisanych
/// listach fragmentów – okno usuwania mówi, gdzie jest użyte; usunięcie dopiero po
/// zgodzie, a potem części pokazują „brak nagrania”.
#[test]
fn usuwanie_z_biblioteki_uprzedza_o_linii_i_zapisanych_listach() {
    use tp_core::FrameRange;
    use tp_store::{NewDetailPart, RecordingState};

    let mut e = env();
    let range = FrameRange::new(11_025, 55_125).unwrap();
    let pl = e.store.create_playlist("P").unwrap();
    let item = e
        .store
        .add_media_to_playlist(pl, e.a)
        .unwrap()
        .created_items[0];
    e.store
        .execute(
            pl,
            Command::detail_add_parts([NewDetailPart::new(e.a, range)], None),
        )
        .unwrap();
    e.store
        .execute(pl, Command::detail_list_save("Fragmenty 1"))
        .unwrap();
    e.store
        .execute(pl, Command::detail_list_save("Fragmenty 2"))
        .unwrap();
    // Druga playlista: nagranie tylko w jej linii (bez pozycji).
    let other = e.store.create_playlist("Q").unwrap();
    e.store
        .execute(
            other,
            Command::detail_add_parts([NewDetailPart::new(e.a, range)], None),
        )
        .unwrap();
    // Pozycja usunięta – linia i listy zostają (jak w projekcie).
    ops::remove_item(&mut e.store, item).unwrap();
    e.store.clear_history(pl).unwrap();
    e.store.clear_history(other).unwrap();

    assert_eq!(
        ops::check_removal(&e.store, e.a).unwrap(),
        RemovalCheck::Confirm(RemovalWarnings {
            clears_history: false,
            detail: DetailUsage { lines: 2, lists: 2 }
        })
    );
    // Tylko zapisane listy.
    e.store.execute(pl, Command::detail_clear()).unwrap();
    e.store.execute(other, Command::detail_clear()).unwrap();
    e.store.clear_history(pl).unwrap();
    e.store.clear_history(other).unwrap();
    assert_eq!(
        ops::detail_usage(&e.store, e.a).unwrap(),
        DetailUsage { lines: 0, lists: 2 }
    );
    // Tylko linia.
    let lists = e.store.detail_lists(pl).unwrap();
    e.store
        .execute(pl, Command::detail_list_load(lists[0].id))
        .unwrap();
    for l in &lists {
        e.store
            .execute(pl, Command::detail_list_remove(l.id))
            .unwrap();
    }
    e.store.clear_history(pl).unwrap();
    assert_eq!(
        ops::detail_usage(&e.store, e.a).unwrap(),
        DetailUsage { lines: 1, lists: 0 }
    );
    // Drugie nagranie nigdzie nieużywane.
    assert!(ops::detail_usage(&e.store, e.b).unwrap().is_empty());

    // Zgoda („Usuń mimo to”): nagranie znika, linia pokazuje „brak nagrania”.
    ops::delete_media(&mut e.store, e.a, false).unwrap();
    assert!(e.store.media(e.a).unwrap().is_none());
    let entries = e.store.detail_entries(pl).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].state, RecordingState::NotInLibrary);
}

#[test]
fn tekst_okna_usuwania_mowi_gdzie_nagranie_jest_uzyte() {
    use tp_app::panels::view::{detail_usage_text, remove_confirm_key};
    use tp_i18n::{I18n, Language};

    let both = DetailUsage { lines: 1, lists: 2 };
    for lang in Language::ALL {
        let i18n = I18n::new(lang);
        assert_eq!(detail_usage_text(&i18n, DetailUsage::default()), None);
        let mut texts = Vec::new();
        for usage in [
            DetailUsage { lines: 1, lists: 0 },
            DetailUsage { lines: 3, lists: 0 },
            DetailUsage { lines: 0, lists: 1 },
            DetailUsage { lines: 0, lists: 2 },
            both,
        ] {
            let t = detail_usage_text(&i18n, usage).unwrap();
            assert!(!t.contains('{') && !t.contains("pnl-"), "{lang:?}: {t}");
            texts.push(t);
        }
        // Liczby list są w tekście; wszystkie warianty różne.
        assert!(texts[3].contains('2') && texts[4].contains('2'), "{lang:?}");
        assert!(texts[1].contains('3'), "{lang:?}");
        let mut unique = texts.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), texts.len(), "{lang:?}: {texts:?}");
    }
    let pl = I18n::new(Language::Pl);
    assert_eq!(
        detail_usage_text(&pl, both).unwrap(),
        "Nagranie jest użyte w linii szczegółowej i w 2 zapisanych listach \
         fragmentów. Te części pokażą „brak nagrania” i nie zagrają."
    );
    let warn = RemovalWarnings {
        clears_history: false,
        detail: both,
    };
    assert_eq!(pl.tr(remove_confirm_key(&warn)), "Usuń mimo to");
    assert_eq!(
        pl.tr(remove_confirm_key(&RemovalWarnings::default())),
        "Usuń"
    );
}

#[test]
fn usuniecie_playlisty_zeruje_odwolania_w_sesji() {
    let mut e = env();
    let pl = e.store.create_playlist("P").unwrap();
    let item = e
        .store
        .add_media_to_playlist(pl, e.a)
        .unwrap()
        .created_items[0];
    let mut s = SessionState {
        open_playlist: Some(pl),
        ..Default::default()
    };
    s.files.panel = vec![FileRef::item(e.a, item)];
    s.files.selected = Some(FileRef::item(e.a, item));
    e.store.save_session(&s).unwrap();
    e.store.delete_playlist(pl).unwrap();
    let restored = e.store.load_session().unwrap();
    assert_eq!(restored.state.open_playlist, None);
    assert!(restored.state.files.panel.is_empty());
    assert_eq!(restored.state.files.selected, None);
}

#[test]
fn sesja_zapamietuje_panel_zaznaczenie_i_widok_widma() {
    let mut e = env();
    let mut s = SessionState {
        files: tp_store::FilesState {
            panel: vec![FileRef::media(e.a), FileRef::media(e.b)],
            selected: Some(FileRef::media(e.b)),
        },
        ..Default::default()
    };
    // Widok widma zapisywany jak w `ViewChanged`: z `TimeView::to_ms`.
    let (sr, total) = (44_100u32, 44_100u64 * 600);
    let view = TimeView::from_ms(total, sr, 90_000, 20_000);
    let (start_ms, visible_ms) = view.to_ms();
    s.waveform = WaveformView {
        start_ms,
        visible_ms,
    };
    s.playback.position_ms = 91_500;
    e.store.save_session(&s).unwrap();

    let r = e.store.load_session().unwrap().state;
    assert_eq!(r.files.panel, s.files.panel);
    assert_eq!(r.files.selected, s.files.selected);
    assert_eq!(r.playback.position_ms, 91_500);
    // Przy otwarciu pliku widok wraca do zapisanego (dokładność do ms).
    let back = TimeView::from_ms(total, sr, r.waveform.start_ms, r.waveform.visible_ms);
    assert!((back.start() - view.start()).abs() < 50.0);
    assert!((back.visible() - view.visible()).abs() < 50.0);
    // Panel: kolejne i poprzednie pliki względem zaznaczenia (⏮ ⏭ na pasku).
    assert_eq!(
        files::neighbors(&r.files.panel, r.files.selected),
        (true, false)
    );
    assert_eq!(
        files::step(&r.files.panel, r.files.selected, -1),
        Some(FileRef::media(e.a))
    );
}
