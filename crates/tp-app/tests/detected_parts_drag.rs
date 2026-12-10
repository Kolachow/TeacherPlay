//! Uwaga 9 po teście 1.1: po „Wykryj części” każda wykryta część jest zaznaczona osobno
//! (grupa), przeciągnięcie jednej przenosi na linię szczegółową tylko ją, ale w całości –
//! jeden blok od początku pierwszego do końca ostatniego dźwięku, z pauzą w środku
//! w oryginalnej długości. Ctrl+przeciągnięcie albo menu: wszystkie. Esc czyści, PLAY gra
//! grupy. Bez okna, na prawdziwej bazie i nagraniu w katalogu tymczasowym.

use std::f64::consts::PI;
use std::path::Path;
use std::sync::Arc;

use tp_app::autosplit::{plan_for, PartLabels};
use tp_app::waveform::{ClickKind, Selection, WaveformData};
use tp_audio::PeakCache;
use tp_core::{LevelEnvelope, PartParams, Schedule, SilenceParams, DEFAULT_GAP_MS};
use tp_i18n::{I18n, Language};
use tp_store::{Command, DataDir, NewDetailPart, Store};

const SR: u32 = 16_000;

/// Dwie „części” lekcji: w każdej dwa dźwięki z krótką pauzą (0,4 s), między nimi 3 s ciszy.
fn write_wav(path: &Path) {
    let plan: [(bool, f64); 9] = [
        (false, 0.5),
        (true, 1.2),
        (false, 0.4),
        (true, 1.2),
        (false, 3.0),
        (true, 1.2),
        (false, 0.4),
        (true, 1.5),
        (false, 0.5),
    ];
    let mut pcm = Vec::new();
    let mut i = 0u64;
    for (sound, secs) in plan {
        let n = (secs * f64::from(SR)) as u64;
        for k in 0..n {
            let t = (i + k) as f64 / f64::from(SR);
            let s = if sound {
                0.3 * (2.0 * PI * 330.0 * t).sin()
            } else {
                0.0
            };
            pcm.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
        }
        i += n;
    }
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SR.to_le_bytes());
    out.extend_from_slice(&(SR * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(&pcm);
    std::fs::write(path, out).unwrap();
}

#[test]
fn wykryte_czesci_zaznaczone_osobno_i_przeciagane_w_calosci() {
    let tmp = tempfile::tempdir().unwrap();
    let wav = tmp.path().join("lekcja.wav");
    write_wav(&wav);
    let mut store = Store::open(DataDir::new(tmp.path().join("data"))).unwrap();
    let media = store.import_file(&wav).unwrap().media;
    let pl = store.create_playlist("test").unwrap();

    let peaks = PeakCache::analyze_file(&store.media_path(&media)).unwrap();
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
    let data = WaveformData::new(Arc::new(peaks), &schedule);
    let segs = data.segments();

    // „Wykryj części”: pauza 3 s rozdziela, 0,4 s należy do części.
    let params = PartParams {
        min_gap_secs: 2.0,
        min_part_secs: 0.5,
        ..PartParams::default()
    };
    let i18n = I18n::new(Language::Pl);
    let plan = plan_for(&seg, &params, &[], &PartLabels::all_languages(), &i18n);
    assert_eq!(plan.parts.len(), 2, "{:?}", plan.parts);
    let groups: Vec<(u64, u64)> = plan.parts.iter().map(|p| (p.start, p.end)).collect();

    // Każda wykryta część zaznaczona osobno: dźwięk, pauza w środku, dźwięk.
    let mut sel = Selection::default();
    sel.select_groups(segs, &groups);
    assert_eq!(sel.groups(), groups.as_slice());
    let idx = sel.indices(segs);
    let in_group = |g: usize| {
        idx.iter()
            .filter(|&&i| sel.group_at(segs, i) == Some(g))
            .map(|&i| segs[i].is_pause())
            .collect::<Vec<_>>()
    };
    assert_eq!(in_group(0), vec![false, true, false]);
    assert_eq!(in_group(1), vec![false, true, false]);
    // Cisza między częściami nie jest zaznaczona.
    assert!(idx.iter().all(|&i| sel.group_at(segs, i).is_some()));

    // PLAY gra zaznaczone grupy (od początku pierwszej).
    let ranges = sel.engine_ranges(segs, &schedule);
    assert_eq!(ranges.len(), 6);
    assert_eq!(ranges[0].0, schedule.to_schedule(groups[0].0));

    // Przeciągnięcie drugiej części: tylko ona, w całości, jednym blokiem.
    let one = sel.detail_parts_of(segs, Some(1));
    assert_eq!(one.len(), 1);
    let (range, gap) = one[0];
    assert_eq!((range.start, range.end), groups[1]);
    assert_eq!(gap, DEFAULT_GAP_MS, "za grupą nie ma zaznaczonej pauzy");
    let secs = (range.end - range.start) as f64 / f64::from(SR);
    assert!(
        (2.9..3.4).contains(&secs),
        "1,2 s + 0,4 s pauzy + 1,5 s: {secs}"
    );
    let add = |store: &mut Store, parts: Vec<(tp_core::FrameRange, u32)>| {
        let parts = parts
            .into_iter()
            .map(|(r, g)| NewDetailPart::new(media.id, r).with_gap(g))
            .collect::<Vec<_>>();
        store
            .execute(pl, Command::detail_add_parts(parts, None))
            .unwrap();
    };
    add(&mut store, one);
    let line = store.detail_line(pl).unwrap();
    assert_eq!(line.items.len(), 1);
    assert_eq!(line.items[0].range, range);

    // Ctrl+przeciągnięcie albo menu „Dodaj zaznaczone…”: wszystkie, każda jako blok.
    let all = sel.detail_parts(segs);
    assert_eq!(
        all.iter()
            .map(|(r, _)| (r.start, r.end))
            .collect::<Vec<_>>(),
        groups
    );
    add(&mut store, all);
    assert_eq!(store.detail_line(pl).unwrap().items.len(), 3);

    // Klik na odcinku grupy przy dwóch grupach: zwykłe zaznaczenie tylko tego odcinka.
    let mut c = sel.clone();
    let first = idx[0];
    assert!(c.click(segs, first, ClickKind::Plain));
    assert!(c.groups().is_empty());
    assert_eq!(c.indices(segs), vec![first]);
    // …a drugi klik na nim (jedyny zaznaczony) odznacza.
    assert!(c.click(segs, first, ClickKind::Plain));
    assert!(c.is_empty());

    // Esc czyści grupy.
    assert!(sel.clear());
    assert!(sel.groups().is_empty() && sel.is_empty());
}
