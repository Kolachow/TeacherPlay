//! Opisy części w UI (uwagi autora 1.1 pkt 5) na prawdziwej bazie w katalogu tymczasowym
//! (bez `%APPDATA%`): F2 / „Opisz część…” → `note_command` → `store.execute`, opis nad
//! częścią widma, Ctrl+Z, pusty tekst usuwa, zmiana progu ciszy, ponowne otwarcie bazy,
//! opis na bloku linii szczegółowej, F2 według fokusu.

use std::path::PathBuf;

use tp_app::detail::play::{f2_target, F2Target, Focus};
use tp_app::waveform::notes::{note_command, note_labels, note_of_part, single_selected_part};
use tp_app::waveform::segments::display_segments;
use tp_app::waveform::{ClickKind, DisplaySegment, NoteLabel, Selection};
use tp_core::{
    note_for_range, sound_parts, FrameRange, RecordingHash, Schedule, Segment, SegmentKind,
};
use tp_store::{CommandKind, DataDir, Store};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tp-audio/tests/fixtures/tone.wav")
}

fn seg(start: u64, end: u64, pause: bool) -> Segment {
    Segment {
        start,
        end,
        kind: if pause {
            SegmentKind::Pause
        } else {
            SegmentKind::Sound
        },
    }
}

/// Odcinki widma z segmentacji (1 kHz).
fn display(segs: &[Segment]) -> Vec<DisplaySegment> {
    let total = segs.last().map_or(0, |s| s.end);
    display_segments(&Schedule::from_segments(segs, 1000, total, &[]))
}

#[test]
fn opis_czesci_przez_komende_z_cofaniem_progiem_i_restartem() {
    let tmp = tempfile::tempdir().unwrap();
    let data = DataDir::new(tmp.path());
    let mut store = Store::open(data.clone()).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let pl = store.create_playlist("Lekcja").unwrap();
    let item = store
        .add_media_to_playlist(pl, media.id)
        .unwrap()
        .created_items[0];
    let segs = display(&[
        seg(0, 1000, false),
        seg(1000, 2000, true),
        seg(2000, 3000, false),
    ]);

    // F2 na widmie z jedną zaznaczoną częścią → pole opisu tej części.
    let mut sel = Selection::default();
    sel.click(&segs, 2, ClickKind::Plain);
    let part = single_selected_part(&sel, &segs).unwrap();
    assert_eq!(part, FrameRange::new(2000, 3000).unwrap());
    assert_eq!(
        f2_target(Focus::Waveform, true, true, true),
        F2Target::DescribePart
    );
    assert_eq!(note_of_part(&segs, &[], part.start), "");

    // Enter: opis zapisany jednym krokiem i widoczny nad częścią.
    let cmd = note_command(item, &segs, &[], part.start, "  Dialog w sklepie ").unwrap();
    let out = store.execute(pl, cmd).unwrap();
    assert_eq!(out.kind, CommandKind::PartNoteSet);
    let notes = store.part_notes(item).unwrap();
    assert_eq!(
        note_labels(&segs, &notes),
        vec![NoteLabel {
            start: 2000,
            end: 3000,
            text: "Dialog w sklepie".into()
        }]
    );
    // Ten sam tekst – nic do zapisania (bez pustego kroku historii).
    assert!(note_command(item, &segs, &notes, 2000, "Dialog w sklepie").is_none());

    // Zmiana opisu, Ctrl+Z wraca do poprzedniego, ponowienie.
    let cmd = note_command(item, &segs, &notes, 2000, "Zakupy").unwrap();
    assert_eq!(
        store.execute(pl, cmd).unwrap().kind,
        CommandKind::PartNoteEdit
    );
    store.undo(pl).unwrap();
    assert_eq!(
        note_of_part(&segs, &store.part_notes(item).unwrap(), 2000),
        "Dialog w sklepie"
    );
    store.redo(pl).unwrap();
    let notes = store.part_notes(item).unwrap();
    assert_eq!(note_of_part(&segs, &notes, 2000), "Zakupy");

    // Inny próg ciszy (części się zlały): opis zostaje przy części z tym miejscem nagrania.
    let merged = display(&[seg(0, 3000, false)]);
    assert_eq!(note_labels(&merged, &notes)[0].start, 0);
    // Opis na bloku linii szczegółowej: część, w której zaczyna się blok.
    let parts = sound_parts(&segs.iter().map(|s| s.source).collect::<Vec<_>>());
    let block = FrameRange::new(2100, 2900).unwrap();
    let hash = RecordingHash::parse(&media.sha256).unwrap();
    let rec_notes = store.part_notes_for_recording(pl, &hash).unwrap();
    assert_eq!(
        note_for_range(&parts, &rec_notes, block).map(|n| n.text.as_str()),
        Some("Zakupy")
    );

    // Restart: opis wraca z bazy.
    drop(store);
    let mut store = Store::open(data).unwrap();
    let notes = store.part_notes(item).unwrap();
    assert_eq!(note_of_part(&segs, &notes, 2000), "Zakupy");

    // Pusty tekst usuwa opis (jeden krok), Ctrl+Z przywraca.
    let cmd = note_command(item, &segs, &notes, 2000, "").unwrap();
    assert_eq!(
        store.execute(pl, cmd).unwrap().kind,
        CommandKind::PartNoteRemove
    );
    assert!(note_labels(&segs, &store.part_notes(item).unwrap()).is_empty());
    store.undo(pl).unwrap();
    assert_eq!(
        note_of_part(&segs, &store.part_notes(item).unwrap(), 2000),
        "Zakupy"
    );
}

#[test]
fn f2_w_panelu_list_zmienia_nazwe_listy() {
    // Fokus w „Zapisanych fragmentach”: F2 = zmiana nazwy listy, nawet gdy na widmie jest
    // zaznaczona część; na linii szczegółowej i w „Lekcji” – nic.
    assert_eq!(
        f2_target(Focus::Lists, true, true, true),
        F2Target::RenameList
    );
    assert_eq!(
        f2_target(Focus::Detail, true, true, true),
        F2Target::Nothing
    );
    assert_eq!(
        f2_target(Focus::Waveform, true, false, false),
        F2Target::Nothing
    );
}
