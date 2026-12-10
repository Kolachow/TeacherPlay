//! Edycja pauzy z widma → `store.execute` → cofanie/ponawianie, na prawdziwej bazie
//! w katalogu tymczasowym (bez `%APPDATA%`) i prawdziwym nagraniu testowym.

use std::path::PathBuf;
use std::sync::Arc;

use tp_app::waveform::edit::pause_edit_command;
use tp_app::waveform::{SegmentState, WaveformData};
use tp_audio::PeakCache;
use tp_core::{LevelEnvelope, PauseAction, Schedule, SilenceParams};
use tp_store::{CommandKind, DataDir, Store};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tp-audio/tests/fixtures/tone.wav")
}

#[test]
fn pauza_z_widma_przez_komendy_z_cofaniem() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let pl = store.create_playlist("test").unwrap();
    let item = store
        .add_media_to_playlist(pl, media.id)
        .unwrap()
        .created_items[0];

    let peaks = PeakCache::analyze_file(&store.media_path(&media)).unwrap();
    let env = LevelEnvelope::new(
        peaks.rms_db(),
        peaks.window_frames(),
        peaks.sample_rate(),
        peaks.total_frames(),
    );
    let params = SilenceParams {
        min_silence_secs: 0.2,
        ..Default::default()
    };
    let seg = env.detect(&params);
    let mut data = WaveformData::new(Arc::new(peaks), &Schedule::build(&seg, &[]));
    // tone.wav: 0,25 s ciszy, 1 s dźwięku, 0,25 s ciszy.
    let first_pause = *data.segments().iter().find(|s| s.is_pause()).unwrap();
    assert_eq!(first_pause.source.start, 0);

    let reload = |store: &Store, data: &mut WaveformData| {
        let o = store.pause_overrides(item).unwrap();
        data.set_schedule(&Schedule::build(&seg, &o));
        o
    };

    // „×” → pominięcie.
    let cmd = pause_edit_command(item, &first_pause.source, &[], Some(PauseAction::Skip)).unwrap();
    assert_eq!(cmd.kind, CommandKind::PauseSkip);
    store.execute(pl, cmd).unwrap();
    let o = reload(&store, &mut data);
    assert_eq!(o.len(), 1);
    assert_eq!(data.segments()[0].state, SegmentState::PauseSkipped);

    // Wpisana długość – ta sama kotwica, nadal jedna modyfikacja.
    let cmd = pause_edit_command(
        item,
        &first_pause.source,
        &o,
        Some(PauseAction::Length { ms: 2_000 }),
    )
    .unwrap();
    store.execute(pl, cmd).unwrap();
    let o = reload(&store, &mut data);
    assert_eq!(o.len(), 1);
    assert_eq!(data.segments()[0].state, SegmentState::PauseModified);
    assert_eq!(data.segments()[0].played_ms, 2_000);

    // Cofnięcie wraca do pominięcia, drugie – do oryginału; ponowienie – znów pominięta.
    store.undo(pl).unwrap().unwrap();
    reload(&store, &mut data);
    assert_eq!(data.segments()[0].state, SegmentState::PauseSkipped);
    store.undo(pl).unwrap().unwrap();
    reload(&store, &mut data);
    assert_eq!(data.segments()[0].state, SegmentState::Pause);
    store.redo(pl).unwrap().unwrap();
    let o = reload(&store, &mut data);
    assert_eq!(data.segments()[0].state, SegmentState::PauseSkipped);

    // Przywrócenie oryginału.
    let cmd = pause_edit_command(item, &first_pause.source, &o, None).unwrap();
    assert_eq!(cmd.kind, CommandKind::PauseRestore);
    store.execute(pl, cmd).unwrap();
    assert!(reload(&store, &mut data).is_empty());
    assert_eq!(data.segments()[0].state, SegmentState::Pause);
}
