//! Znaczniki z linii szczegółowej → `store.execute` → cofanie/ponawianie oraz kotwica
//! fragmentu w `session_state`, na prawdziwej bazie w katalogu tymczasowym (bez `%APPDATA%`).

use std::path::PathBuf;
use std::sync::Arc;

use tp_app::detail::markers::{
    add_marker_command, edit_marker_command, marker_ticks, markers_in, move_marker_command,
    remove_marker_command,
};
use tp_app::detail::{DetailAnchor, DetailLine, DetailState};
use tp_app::waveform::WaveformData;
use tp_audio::PeakCache;
use tp_core::{LevelEnvelope, PauseAction, Schedule, SilenceParams};
use tp_store::{CommandKind, DataDir, FileRef, Store};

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

#[test]
fn fragment_linii_szczegolowej_w_sesji_i_po_zmianie_pauz() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let pl = store.create_playlist("test").unwrap();
    let item = store
        .add_media_to_playlist(pl, media.id)
        .unwrap()
        .created_items[0];
    let peaks = PeakCache::analyze_file(&store.media_path(&media)).unwrap();
    let sr = peaks.sample_rate();
    let total = peaks.total_frames();
    let env = LevelEnvelope::new(peaks.rms_db(), peaks.window_frames(), sr, total);
    let seg = env.detect(&SilenceParams {
        min_silence_secs: 0.2,
        ..Default::default()
    });
    let mut data = WaveformData::new(Arc::new(peaks), &Schedule::build(&seg, &[]));
    // tone.wav: 0,25 s ciszy, 1 s dźwięku, 0,25 s ciszy → drugi odcinek to dźwięk.
    let sound = data.segments()[1];
    assert!(!sound.is_pause());

    let mut state = DetailState::new();
    state.open(DetailAnchor::for_segment(
        sound.source.start,
        sound.source.end,
    ));
    assert_eq!(
        DetailLine::fragment(&data, &state).unwrap().source,
        sound.source
    );

    // Zmiana pauzy (inny harmonogram) – linia nadal pokazuje ten sam moment nagrania.
    let pause = data.segments()[0];
    store
        .execute(
            pl,
            tp_store::Command::set_pause(item, pause.source.start, Some(PauseAction::Skip)),
        )
        .unwrap();
    data.set_schedule(&Schedule::build(
        &seg,
        &store.pause_overrides(item).unwrap(),
    ));
    assert_eq!(
        DetailLine::fragment(&data, &state).unwrap().source,
        sound.source
    );

    // Zapis i odczyt sesji: kotwica czasu wraca do tego samego fragmentu.
    let mut session = store.load_session().unwrap().state;
    session.files.selected = Some(FileRef::item(media.id, item));
    session.detail = state.anchor().map(|a| a.to_session(sr));
    store.save_session(&session).unwrap();
    drop(store);
    let store = Store::open(DataDir::new(tmp.path())).unwrap();
    let restored = store.load_session().unwrap().state;
    let d = restored.detail.expect("fragment zapisany w sesji");
    let mut state2 = DetailState::new();
    state2.open(DetailAnchor::from_session(&d, sr, total));
    assert_eq!(
        DetailLine::fragment(&data, &state2).unwrap().source,
        sound.source
    );
    state2.close();
    assert!(DetailLine::fragment(&data, &state2).is_none());
}
