//! Auto-podział → `store.execute` jako jedna komenda złożona: cofanie jednym krokiem,
//! ponowne wykrycie (stare części zastąpione, znaczniki użytkownika bez zmian) – na prawdziwej
//! bazie w katalogu tymczasowym (bez `%APPDATA%`).

use std::path::PathBuf;

use tp_app::autosplit::{decide, part_label, plan_for, ApplyDecision, PartLabels, SplitPlan};
use tp_app::detail::markers::add_marker_command;
use tp_audio::PeakCache;
use tp_core::{LevelEnvelope, Part, PartParams, SilenceParams};
use tp_i18n::{I18n, Language};
use tp_store::{CommandKind, DataDir, ItemId, PlaylistId, Store};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tp-audio/tests/fixtures/tone.wav")
}

fn setup(tmp: &tempfile::TempDir) -> (Store, PlaylistId, ItemId) {
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let pl = store.create_playlist("test").unwrap();
    let item = store
        .add_media_to_playlist(pl, media.id)
        .unwrap()
        .created_items[0];
    (store, pl, item)
}

fn plan(store: &Store, item: ItemId, starts: &[u64], i18n: &I18n) -> SplitPlan {
    let parts: Vec<Part> = starts
        .iter()
        .map(|&s| Part {
            start: s,
            end: s + 100,
        })
        .collect();
    let markers = store.markers(item).unwrap();
    SplitPlan::new(&parts, &markers, &PartLabels::all_languages(), |n| {
        part_label(i18n, n)
    })
}

fn labels_at(store: &Store, item: ItemId) -> Vec<(u64, String)> {
    let mut v: Vec<_> = store
        .markers(item)
        .unwrap()
        .into_iter()
        .map(|m| (m.at, m.label))
        .collect();
    v.sort();
    v
}

#[test]
fn zastosowanie_to_jeden_krok_cofania() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut store, pl, item) = setup(&tmp);
    let i18n = I18n::new(Language::Pl);
    let user = store
        .execute(pl, add_marker_command(item, 15_000, "Zadanie 2a", None))
        .unwrap()
        .created_markers[0];

    let p = plan(&store, item, &[1000, 20_000, 40_000], &i18n);
    assert_eq!(p.user_markers, 1);
    let cmd = match decide(&p, p.clone(), item) {
        ApplyDecision::Execute(cmd) => cmd,
        other => panic!("{other:?}"),
    };
    let out = store.execute(pl, cmd).unwrap();
    assert_eq!(out.kind, CommandKind::AutoSplit);
    assert_eq!(out.created_markers.len(), 3);
    assert_eq!(
        labels_at(&store, item),
        vec![
            (1000, "Część 1".to_owned()),
            (15_000, "Zadanie 2a".to_owned()),
            (20_000, "Część 2".to_owned()),
            (40_000, "Część 3".to_owned()),
        ]
    );
    let h = store.history_status(pl).unwrap();
    assert_eq!(h.undo, Some(CommandKind::AutoSplit));

    // Jedno cofnięcie usuwa wszystkie znaczniki części, znacznik użytkownika zostaje.
    store.undo(pl).unwrap().unwrap();
    let left = store.markers(item).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, user);
    // Ponowienie przywraca całość.
    store.redo(pl).unwrap().unwrap();
    assert_eq!(store.markers(item).unwrap().len(), 4);
}

#[test]
fn ponowne_wykrycie_zastepuje_stare_czesci() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut store, pl, item) = setup(&tmp);
    let pl_i18n = I18n::new(Language::Pl);
    let first = plan(&store, item, &[1000, 20_000, 40_000], &pl_i18n);
    store.execute(pl, first.command(item).unwrap()).unwrap();
    store
        .execute(pl, add_marker_command(item, 30_000, "Słówka", None))
        .unwrap();

    // Po zmianie progu: 2 części w innych miejscach, interfejs po angielsku.
    let en = I18n::new(Language::En);
    let second = plan(&store, item, &[1500, 25_000], &en);
    assert_eq!(
        (second.added(), second.updated(), second.removed.len()),
        (0, 2, 1)
    );
    store.execute(pl, second.command(item).unwrap()).unwrap();
    assert_eq!(
        labels_at(&store, item),
        vec![
            (1500, "Part 1".to_owned()),
            (25_000, "Part 2".to_owned()),
            (30_000, "Słówka".to_owned()),
        ]
    );
    // Trzecie wykrycie z tym samym wynikiem – nic do zapisania, historia bez nowego kroku.
    let third = plan(&store, item, &[1500, 25_000], &en);
    assert_eq!(
        decide(&third, third.clone(), item),
        ApplyDecision::NothingToDo
    );
    // Cofnięcie drugiego podziału przywraca pierwszy w całości.
    store.undo(pl).unwrap().unwrap();
    assert_eq!(
        labels_at(&store, item),
        vec![
            (1000, "Część 1".to_owned()),
            (20_000, "Część 2".to_owned()),
            (30_000, "Słówka".to_owned()),
            (40_000, "Część 3".to_owned()),
        ]
    );
}

#[test]
fn plan_z_prawdziwego_nagrania() {
    // tone.wav: 0,25 s ciszy, 1 s tonu, 0,25 s ciszy – jedna część od początku tonu.
    let tmp = tempfile::tempdir().unwrap();
    let (store, _pl, item) = setup(&tmp);
    let peaks = PeakCache::analyze_file(&fixture()).unwrap();
    let env = LevelEnvelope::new(
        peaks.rms_db(),
        peaks.window_frames(),
        peaks.sample_rate(),
        peaks.total_frames(),
    );
    let seg = env.detect(&SilenceParams {
        min_silence_secs: 0.2,
        ..SilenceParams::default()
    });
    let i18n = I18n::new(Language::Pl);
    let params = PartParams {
        min_part_secs: 0.5,
        ..PartParams::default()
    };
    let p = plan_for(
        &seg,
        &params,
        &store.markers(item).unwrap(),
        &PartLabels::all_languages(),
        &i18n,
    );
    assert_eq!(p.parts.len(), 1);
    let start_secs = p.parts[0].start as f64 / f64::from(peaks.sample_rate());
    assert!((0.2..0.3).contains(&start_secs), "{start_secs}");
    assert_eq!(p.parts[0].label, "Część 1");
}
