//! Znaczniki (pasek nad widmem) → `store.execute` → cofanie/ponawianie; zaznaczenie na
//! widmie w sesji; linia szczegółowa z wieloma częściami i „Zapisane fragmenty” – na
//! prawdziwej bazie w katalogu tymczasowym (bez `%APPDATA%`).

use std::path::PathBuf;
use std::sync::Arc;

use tp_app::detail::markers::{
    add_marker_command, edit_marker_command, marker_ticks, markers_in, move_marker_command,
    remove_marker_command,
};
use tp_app::detail::play::{default_list_name, play_target, seq_segments, Focus, PlayTarget};
use tp_app::waveform::{ClickKind, Selection, WaveformData};
use tp_audio::PeakCache;
use tp_core::{
    DetailItemId, FrameRange, LevelEnvelope, PlayFrom, Schedule, SilenceParams, StartMarker,
    DEFAULT_GAP_MS,
};
use tp_store::{Command, CommandKind, DataDir, FileRef, MediaId, NewDetailPart, PlaylistId, Store};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tp-audio/tests/fixtures/tone.wav")
}

#[test]
fn znaczniki_przez_komendy_z_cofaniem() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let pl = store.create_playlist("test").unwrap();
    let item = store
        .add_media_to_playlist(pl, media.id)
        .unwrap()
        .created_items[0];

    // Dodanie: jeden krok historii, kotwica = ramka źródła.
    let out = store
        .execute(pl, add_marker_command(item, 30_000, "Zadanie 2a", None))
        .unwrap();
    assert_eq!(out.kind, CommandKind::MarkerAdd);
    let id = out.created_markers[0];
    let m = store.marker(id).unwrap().unwrap();
    assert_eq!((m.at, m.label.as_str()), (30_000, "Zadanie 2a"));

    // Przesunięcie, zmiana opisu i koloru, usunięcie – każde osobno cofane.
    store
        .execute(pl, move_marker_command(&m, 31_000).unwrap())
        .unwrap();
    let m = store.marker(id).unwrap().unwrap();
    assert_eq!(m.at, 31_000);
    let cmd = edit_marker_command(&m, "Część 1", Some(0x0F8A5F))
        .unwrap()
        .unwrap();
    assert_eq!(
        store.execute(pl, cmd).unwrap().kind,
        CommandKind::MarkerEdit
    );
    let m = store.marker(id).unwrap().unwrap();
    assert_eq!((m.label.as_str(), m.color), ("Część 1", Some(0x0F8A5F)));
    assert_eq!(marker_ticks(std::slice::from_ref(&m))[0].frame, 31_000);
    store.execute(pl, remove_marker_command(&m)).unwrap();
    assert!(store.markers(item).unwrap().is_empty());

    store.undo(pl).unwrap().unwrap();
    assert_eq!(store.marker(id).unwrap().unwrap().label, "Część 1");
    store.undo(pl).unwrap().unwrap();
    assert_eq!(store.marker(id).unwrap().unwrap().label, "Zadanie 2a");
    store.undo(pl).unwrap().unwrap();
    assert_eq!(store.marker(id).unwrap().unwrap().at, 30_000);
    store.undo(pl).unwrap().unwrap();
    assert!(store.markers(item).unwrap().is_empty());
    store.redo(pl).unwrap().unwrap();
    store.redo(pl).unwrap().unwrap();
    let ms = store.markers(item).unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].at, 31_000);
    // Znacznik należy do fragmentu, który go obejmuje.
    assert_eq!(markers_in(&ms, 30_000, 40_000).len(), 1);
    assert!(markers_in(&ms, 0, 20_000).is_empty());
}

/// Odcinki tone.wav (0,25 s ciszy, 1 s dźwięku, 0,25 s ciszy) przy progu z testów.
fn tone_data(store: &Store, media: &tp_store::MediaRecord) -> (WaveformData, Schedule) {
    let peaks = PeakCache::analyze_file(&store.media_path(media)).unwrap();
    let env = LevelEnvelope::new(
        peaks.rms_db(),
        peaks.window_frames(),
        peaks.sample_rate(),
        peaks.total_frames(),
    );
    let seg = env.detect(&SilenceParams {
        min_silence_secs: 0.2,
        ..Default::default()
    });
    let schedule = Schedule::build(&seg, &[]);
    (WaveformData::new(Arc::new(peaks), &schedule), schedule)
}

#[test]
fn zaznaczenie_w_sesji_i_czesci_na_linie() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let (data, schedule) = tone_data(&store, &media);
    let segs = data.segments();
    assert_eq!(segs.len(), 3, "pauza, dźwięk, pauza");
    let (sound, tail) = (segs[1], segs[2]);
    assert!(!sound.is_pause() && tail.is_pause());

    // Klik na części: zaznaczona tylko ona; na linię z domyślną przerwą.
    let mut sel = Selection::default();
    assert!(sel.click(segs, 1, ClickKind::Plain));
    assert_eq!(sel.indices(segs), vec![1]);
    let range = FrameRange::new(sound.source.start, sound.source.end).unwrap();
    assert_eq!(sel.detail_parts(segs), vec![(range, DEFAULT_GAP_MS)]);
    // Silnik: zakres w czasie harmonogramu.
    let ranges = sel.engine_ranges(segs, &schedule);
    assert_eq!(ranges[0].0, schedule.to_schedule(sound.source.start));

    // Shift+klik na pauzie za częścią: zakres; przerwa = długość zaznaczonej pauzy.
    sel.click(segs, 2, ClickKind::Range);
    assert_eq!(sel.indices(segs), vec![1, 2]);
    assert_eq!(sel.detail_parts(segs), vec![(range, tail.played_ms as u32)]);

    // Zapis w sesji i odczyt po ponownym otwarciu bazy.
    let mut session = store.load_session().unwrap().state;
    session.files.selected = Some(FileRef::media(media.id));
    session.selection = sel.to_session(data.sample_rate());
    store.save_session(&session).unwrap();
    drop(store);
    let store = Store::open(DataDir::new(tmp.path())).unwrap();
    let restored = store.load_session().unwrap().state;
    let back =
        Selection::from_session(&restored.selection, data.sample_rate(), data.total_frames());
    assert_eq!(back.indices(segs), vec![1, 2]);

    // Ctrl+klik usuwa część; same pauzy nie trafiają na linię. Esc czyści.
    let mut sel = back;
    sel.click(segs, 1, ClickKind::Toggle);
    assert_eq!(sel.indices(segs), vec![2]);
    assert!(sel.detail_parts(segs).is_empty());
    assert!(sel.clear());
    assert!(sel.is_empty());
}

fn setup_two() -> (tempfile::TempDir, Store, PlaylistId, MediaId, MediaId) {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    let a = store.import_file(&fixture()).unwrap().media.id;
    let b = store
        .import_file(&fixture().with_file_name("tone.flac"))
        .unwrap()
        .media
        .id;
    let pl = store.create_playlist("lekcja").unwrap();
    store.add_media_to_playlist(pl, a).unwrap();
    store.add_media_to_playlist(pl, b).unwrap();
    (tmp, store, pl, a, b)
}

fn ids(store: &Store, pl: PlaylistId) -> Vec<DetailItemId> {
    store
        .detail_line(pl)
        .unwrap()
        .items
        .iter()
        .map(|i| i.id)
        .collect()
}

#[test]
fn linia_z_dwoch_nagran_kolejnosc_i_cofanie() {
    let (_tmp, mut store, pl, a, b) = setup_two();
    let r = |s, e| FrameRange::new(s, e).unwrap();
    // Dodanie zaznaczenia (dwie części, przerwy z zaznaczenia) = jeden krok historii.
    let out = store
        .execute(
            pl,
            Command::detail_add_parts(
                vec![
                    NewDetailPart::new(a, r(12_000, 60_000)).with_gap(250),
                    NewDetailPart::new(b, r(12_000, 60_000)).with_gap(0),
                ],
                None,
            ),
        )
        .unwrap();
    assert_eq!(out.kind, CommandKind::DetailAdd);
    let line = ids(&store, pl);
    assert_eq!(line.len(), 2);
    let gaps: Vec<u32> = store
        .detail_line(pl)
        .unwrap()
        .items
        .iter()
        .map(|i| i.gap_after_ms)
        .collect();
    assert_eq!(gaps, vec![250, 0]);
    store.undo(pl).unwrap().unwrap();
    assert!(ids(&store, pl).is_empty());
    store.redo(pl).unwrap().unwrap();
    assert_eq!(ids(&store, pl), line);

    // Upuszczenie pojedynczej części na początek linii (domyślna przerwa).
    store
        .execute(
            pl,
            Command::detail_add_parts(vec![NewDetailPart::new(b, r(0, 6_000))], Some(0)),
        )
        .unwrap();
    let three = ids(&store, pl);
    assert_eq!(&three[1..], &line[..]);

    // Przeciągnięcie ostatniej części na początek i cofnięcie.
    store
        .execute(pl, Command::detail_move([three[2]], 0))
        .unwrap();
    assert_eq!(ids(&store, pl), vec![three[2], three[0], three[1]]);
    store.undo(pl).unwrap().unwrap();
    assert_eq!(ids(&store, pl), three);

    // Przerwa, znacznik Start i sekwencja dla silnika od znacznika.
    store
        .execute(pl, Command::detail_set_gap([three[0]], 1_000))
        .unwrap();
    let start = StartMarker {
        item: three[1],
        at: 20_000,
    };
    store
        .execute(pl, Command::detail_set_start(Some(start)))
        .unwrap();
    let plan = store.detail_sequence(pl, PlayFrom::StartMarker).unwrap();
    assert_eq!(plan.segments[0].item, three[1]);
    assert_eq!(plan.segments[0].start_frame, 20_000);
    let segs = seq_segments(&plan);
    assert_eq!(segs.len(), 2, "od znacznika: druga i trzecia część");

    // Usunięcie (Delete), „Wyczyść” – każde cofane osobno.
    store
        .execute(pl, Command::detail_remove([three[0]]))
        .unwrap();
    store.execute(pl, Command::detail_clear()).unwrap();
    assert!(ids(&store, pl).is_empty());
    store.undo(pl).unwrap().unwrap();
    assert_eq!(ids(&store, pl), vec![three[1], three[2]]);

    // PLAY przy fokusie linii gra sekwencję, przy fokusie widma – nagranie.
    assert_eq!(
        play_target(Focus::Detail, false, true, false),
        PlayTarget::Line
    );
    assert_eq!(
        play_target(Focus::Waveform, false, true, false),
        PlayTarget::File
    );
}

#[test]
fn zapisane_fragmenty_zapis_nazwa_wczytanie_i_playlisty() {
    let (_tmp, mut store, pl, a, b) = setup_two();
    let r = |s, e| FrameRange::new(s, e).unwrap();
    store
        .execute(
            pl,
            Command::detail_add_parts(
                vec![
                    NewDetailPart::new(a, r(12_000, 60_000)),
                    NewDetailPart::new(b, r(0, 30_000)),
                ],
                None,
            ),
        )
        .unwrap();
    let line = ids(&store, pl);

    // „Zapisz”: nazwa domyślna „Fragmenty N”.
    let names = |s: &Store| -> Vec<String> {
        s.detail_lists(pl)
            .unwrap()
            .into_iter()
            .map(|l| l.name)
            .collect()
    };
    let name = default_list_name("Fragmenty", names(&store).iter().map(String::as_str));
    assert_eq!(name, "Fragmenty 1");
    let out = store.execute(pl, Command::detail_list_save(name)).unwrap();
    assert_eq!(out.kind, CommandKind::DetailListSave);
    let first = out.created_detail_lists[0];
    let name = default_list_name("Fragmenty", names(&store).iter().map(String::as_str));
    assert_eq!(name, "Fragmenty 2");
    let second = store
        .execute(pl, Command::detail_list_save(name))
        .unwrap()
        .created_detail_lists[0];

    // Zmiana nazwy (F2) i kolejności (przeciągnięcie) – każda cofana.
    store
        .execute(pl, Command::detail_list_rename(first, "Dialog"))
        .unwrap();
    assert_eq!(names(&store), vec!["Dialog", "Fragmenty 2"]);
    store
        .execute(pl, Command::detail_list_move(second, 0))
        .unwrap();
    assert_eq!(names(&store), vec!["Fragmenty 2", "Dialog"]);
    store.undo(pl).unwrap().unwrap();
    assert_eq!(names(&store), vec!["Dialog", "Fragmenty 2"]);

    // Dwuklik: lista zastępuje linię (jeden krok Ctrl+Z).
    store.execute(pl, Command::detail_clear()).unwrap();
    assert!(ids(&store, pl).is_empty());
    let out = store.execute(pl, Command::detail_list_load(first)).unwrap();
    assert_eq!(out.kind, CommandKind::DetailListLoad);
    assert_eq!(store.detail_line(pl).unwrap().len(), line.len());
    store.undo(pl).unwrap().unwrap();
    assert!(ids(&store, pl).is_empty());

    // Inna playlista ma własne listy (panel po przełączeniu jest pusty).
    let other = store.create_playlist("inna").unwrap();
    assert!(store.detail_lists(other).unwrap().is_empty());
    assert_eq!(store.detail_lists(pl).unwrap().len(), 2);

    // Usunięcie listy (Delete) i cofnięcie.
    store
        .execute(pl, Command::detail_list_remove(second))
        .unwrap();
    assert_eq!(names(&store), vec!["Dialog"]);
    store.undo(pl).unwrap().unwrap();
    assert_eq!(names(&store), vec!["Dialog", "Fragmenty 2"]);
}

/// D4 (przegląd Fazy 9): widma nagrań linii nie zostają w pamięci na zawsze – brak cache
/// widma (nagranie z importu, jeszcze nieotwierane) jest sprawdzany ponownie, nowy albo
/// zmieniony plik `.peaks` wczytuje się od nowa, zmiana progu ciszy zmienia podział,
/// a nagrania spoza linii są zwalniane.
#[test]
fn widma_linii_odswiezaja_sie_po_pojawieniu_i_zmianie_cache() {
    use tp_app::detail::recordings::LineRecordings;

    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let pl = store.create_playlist("test").unwrap();
    let range = FrameRange::new(11_025, 55_125).unwrap();
    store
        .execute(
            pl,
            Command::detail_add_parts([NewDetailPart::new(media.id, range)], None),
        )
        .unwrap();
    let params = SilenceParams::default();
    let mut cache = LineRecordings::default();
    let entries = store.detail_entries(pl).unwrap();

    // Jeszcze bez cache widma – bez przebiegu.
    let peaks_path = store.peaks_path(&media);
    let _ = std::fs::remove_file(&peaks_path);
    cache.refresh(&store, &entries, &params);
    assert!(cache.get(media.id).is_none());

    // Nagranie otwarte (cache powstał) – następne odświeżenie ma przebieg (wcześniej `None`
    // zostawało do restartu programu).
    std::fs::create_dir_all(peaks_path.parent().unwrap()).unwrap();
    PeakCache::analyze_file(&fixture())
        .unwrap()
        .save(&peaks_path)
        .unwrap();
    cache.refresh(&store, &entries, &params);
    let data = cache.get(media.id).expect("widmo po pojawieniu się cache");
    assert_eq!(data.sample_rate(), 44_100);

    // Cache zmieniony (inne nagranie o tej samej treści, np. po ponownym przeliczeniu):
    // 1 s dźwięku, 1 s ciszy, 1 s dźwięku przy 48 kHz.
    let mut samples = vec![0.0f32; 144_000];
    for (i, s) in samples.iter_mut().enumerate() {
        if !(48_000..96_000).contains(&i) {
            *s = 0.5 * (i as f32 * 0.0577).sin();
        }
    }
    PeakCache::from_mono(&samples, 48_000)
        .save(&peaks_path)
        .unwrap();
    cache.refresh(&store, &entries, &params);
    let data = cache.get(media.id).unwrap();
    assert_eq!(
        data.sample_rate(),
        48_000,
        "zmieniony cache wczytany od nowa"
    );
    let with_pause = data.segments().len();
    assert!(with_pause >= 3, "{with_pause}");

    // Inny próg ciszy: pauza 1 s krótsza niż „Min. cisza” – jeden odcinek.
    let long_silence = SilenceParams {
        min_silence_secs: 5.0,
        ..params
    };
    cache.refresh(&store, &entries, &long_silence);
    assert_eq!(cache.get(media.id).unwrap().segments().len(), 1);
    cache.refresh(&store, &entries, &params);
    assert_eq!(cache.get(media.id).unwrap().segments().len(), with_pause);

    // Nagranie zniknęło z linii – pamięć zwolniona.
    store.execute(pl, Command::detail_clear()).unwrap();
    cache.refresh(&store, &store.detail_entries(pl).unwrap(), &params);
    assert!(cache.is_empty());
}

/// D3 (przegląd Fazy 9): linia z częściami dwóch nagrań, z których jednego nie da się
/// otworzyć (uszkodzony plik w bibliotece) – gra reszta, części złego nagrania są pominięte.
#[test]
fn linia_gra_mimo_uszkodzonego_nagrania() {
    use tp_app::detail::play::load_skipping_unreadable;
    use tp_audio::SequenceLayout;

    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(tmp.path().join("data"))).unwrap();
    let good = store.import_file(&fixture()).unwrap().media;
    let junk = tmp.path().join("zepsute.m4a");
    std::fs::write(&junk, vec![0x5Au8; 8192]).unwrap();
    let bad = store.import_file(&junk).unwrap().media;
    let pl = store.create_playlist("test").unwrap();
    let r1 = FrameRange::new(11_025, 22_050).unwrap();
    let r2 = FrameRange::new(22_050, 44_100).unwrap();
    store
        .execute(
            pl,
            Command::detail_add_parts(
                [
                    NewDetailPart::new(bad.id, r1),
                    NewDetailPart::new(good.id, r1),
                    NewDetailPart::new(bad.id, r2),
                    NewDetailPart::new(good.id, r2),
                ],
                None,
            ),
        )
        .unwrap();
    let plan = store.detail_sequence(pl, PlayFrom::Beginning).unwrap();
    assert_eq!(plan.segments.len(), 4);
    // Bez pomijania cała linia się nie wczytuje.
    assert!(SequenceLayout::build(&seq_segments(&plan)).is_err());

    let load = load_skipping_unreadable(&plan.segments, SequenceLayout::build);
    let layout = load.loaded.as_ref().expect("reszta linii gra");
    assert_eq!(layout.entries().len(), 2);
    assert_eq!(load.segments.len(), 2);
    assert!(load
        .segments
        .iter()
        .all(|s| s.path == store.media_path(&good)));
    assert_eq!(load.unreadable, vec![store.media_path(&bad)]);
    assert_eq!(load.skipped(&plan.segments), 2);
    assert_eq!(load.errors.len(), 1, "jeden błąd na plik, nie na część");
}
