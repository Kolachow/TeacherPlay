//! Opisy czÄ™Ĺ›ci na widmie (uwagi autora 1.1 pkt 5): co pokazaÄ‡ nad ktĂłrÄ… czÄ™Ĺ›ciÄ…, gdzie
//! narysowaÄ‡ piguĹ‚ki opisĂłw i komenda zapisu. Czyste funkcje (bez egui-okna), testowane.
//!
//! Dane: `tp_core::notes` (kotwica w ramce ĹşrĂłdĹ‚a, reguĹ‚y przypisania po zmianie progu
//! ciszy), zapis: `tp_store::Command::part_note` (jeden krok Ctrl+Z).

use eframe::egui::{pos2, Rect};
use tp_core::{notes_for_parts, sound_parts, FrameRange, PartNote, Segment};
use tp_store::{Command, ItemId};

use super::segments::DisplaySegment;
use super::selection::Selection;
use super::view::TimeView;

/// Opis widoczny nad czÄ™Ĺ›ciÄ… `[start, end)` (ramki ĹşrĂłdĹ‚a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteLabel {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

fn sources(segments: &[DisplaySegment]) -> Vec<Segment> {
    segments.iter().map(|s| s.source).collect()
}

/// Opisy do narysowania: dla kaĹĽdej czÄ™Ĺ›ci z dĹşwiÄ™kiem jej widoczny opis (po zmianie progu
/// ciszy opis zostaje przy czÄ™Ĺ›ci w tym samym miejscu nagrania).
pub fn note_labels(segments: &[DisplaySegment], notes: &[PartNote]) -> Vec<NoteLabel> {
    if notes.is_empty() {
        return Vec::new();
    }
    let parts = sound_parts(&sources(segments));
    parts
        .iter()
        .zip(notes_for_parts(&parts, notes))
        .filter_map(|(p, n)| {
            n.map(|n| NoteLabel {
                start: p.start,
                end: p.end,
                text: n.text.clone(),
            })
        })
        .collect()
}

/// BieĹĽÄ…cy opis czÄ™Ĺ›ci zaczynajÄ…cej siÄ™ w `start` (do pola edycji).
pub fn note_of_part(segments: &[DisplaySegment], notes: &[PartNote], start: u64) -> String {
    note_labels(segments, notes)
        .into_iter()
        .find(|l| l.start == start)
        .map(|l| l.text)
        .unwrap_or_default()
}

/// Komenda ustawienia / zmiany / usuniÄ™cia (pusty tekst) opisu czÄ™Ĺ›ci zaczynajÄ…cej siÄ™
/// w `start`. `None`, gdy takiej czÄ™Ĺ›ci nie ma albo nic siÄ™ nie zmienia.
pub fn note_command(
    item: ItemId,
    segments: &[DisplaySegment],
    notes: &[PartNote],
    start: u64,
    text: &str,
) -> Option<Command> {
    let parts = sound_parts(&sources(segments));
    let index = parts.iter().position(|p| p.start == start)?;
    Command::part_note(item, &parts, notes, index, text)
}

/// Jedyna zaznaczona czÄ™Ĺ›Ä‡ z dĹşwiÄ™kiem (F2 i â€žOpisz czÄ™Ĺ›Ä‡â€¦â€ť dziaĹ‚ajÄ… na niej); zaznaczone
/// pauzy nie przeszkadzajÄ…. `None` przy braku albo kilku czÄ™Ĺ›ciach.
pub fn single_selected_part(
    selection: &Selection,
    segments: &[DisplaySegment],
) -> Option<FrameRange> {
    let mut parts = selection
        .indices(segments)
        .into_iter()
        .filter(|&i| !segments[i].is_pause());
    let first = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let s = segments[first].source;
    FrameRange::new(s.start, s.end)
}

/// NajwÄ™ĹĽsze miejsce, w ktĂłrym opis jest jeszcze rysowany (sam â€žâ€¦â€ť nie ma sensu).
pub const MIN_NOTE_WIDTH: f32 = 24.0;
/// OdstÄ™p piguĹ‚ki od brzegĂłw czÄ™Ĺ›ci.
pub const NOTE_INSET: f32 = 2.0;

/// ProstokÄ…ty piguĹ‚ek opisĂłw w widoku: nad czÄ™Ĺ›ciÄ… (u gĂłry przebiegu), przyciÄ™te do
/// widocznej czÄ™Ĺ›ci i obszaru `wave`, z odstÄ™pem od jej brzegĂłw, wiÄ™c sÄ…siednie opisy siÄ™
/// nie nakĹ‚adajÄ… (czÄ™Ĺ›ci siÄ™ nie nakĹ‚adajÄ…). Zwraca `(indeks w labels, prostokÄ…t)`;
/// czÄ™Ĺ›ci wÄ™ĹĽsze niĹĽ [`MIN_NOTE_WIDTH`] sÄ… pomijane.
pub fn note_rects(
    labels: &[NoteLabel],
    view: &TimeView,
    wave: Rect,
    height: f32,
) -> Vec<(usize, Rect)> {
    let (left, width) = (wave.left(), wave.width());
    labels
        .iter()
        .enumerate()
        .filter(|(_, l)| (l.end as f64) > view.start() && (l.start as f64) < view.end())
        .filter_map(|(i, l)| {
            let x0 = view
                .frame_to_x(l.start as f64, left, width)
                .max(wave.left())
                + NOTE_INSET;
            let x1 = view.frame_to_x(l.end as f64, left, width).min(wave.right()) - NOTE_INSET;
            (x1 - x0 >= MIN_NOTE_WIDTH).then(|| {
                let top = wave.top() + NOTE_INSET;
                (i, Rect::from_min_max(pos2(x0, top), pos2(x1, top + height)))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_core::{Schedule, SegmentKind};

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

    fn display(segs: &[Segment]) -> Vec<DisplaySegment> {
        let total = segs.last().map_or(0, |s| s.end);
        let schedule = Schedule::from_segments(segs, 1000, total, &[]);
        crate::waveform::segments::display_segments(&schedule)
    }

    #[test]
    fn opis_nad_czescia_i_po_zmianie_progu() {
        let segs = display(&[
            seg(0, 1000, false),
            seg(1000, 2000, true),
            seg(2000, 3000, false),
        ]);
        let notes = vec![PartNote {
            at: 2500,
            text: "Dialog".into(),
        }];
        let labels = note_labels(&segs, &notes);
        assert_eq!(
            labels,
            vec![NoteLabel {
                start: 2000,
                end: 3000,
                text: "Dialog".into()
            }]
        );
        // Inny prĂłg: czÄ™Ĺ›ci siÄ™ zlaĹ‚y â€“ opis zostaje przy czÄ™Ĺ›ci z tym miejscem nagrania.
        let merged = display(&[seg(0, 3000, false)]);
        assert_eq!(note_labels(&merged, &notes)[0].start, 0);
        assert_eq!(note_of_part(&merged, &notes, 0), "Dialog");
        assert_eq!(note_of_part(&segs, &notes, 0), "");
    }

    #[test]
    fn komenda_opisu_tylko_dla_czesci() {
        let segs = display(&[
            seg(0, 1000, false),
            seg(1000, 2000, true),
            seg(2000, 3000, false),
        ]);
        assert!(note_command(ItemId(1), &segs, &[], 2000, "Opis").is_some());
        // Pauza i nieistniejÄ…cy poczÄ…tek â€“ nic.
        assert!(note_command(ItemId(1), &segs, &[], 1000, "Opis").is_none());
        // Pusty tekst bez opisu â€“ nic do usuniÄ™cia.
        assert!(note_command(ItemId(1), &segs, &[], 0, "  ").is_none());
    }

    #[test]
    fn jedna_zaznaczona_czesc() {
        let segs = display(&[
            seg(0, 1000, false),
            seg(1000, 2000, true),
            seg(2000, 3000, false),
        ]);
        let mut sel = Selection::default();
        assert_eq!(single_selected_part(&sel, &segs), None);
        sel.click(&segs, 1, crate::waveform::ClickKind::Plain);
        assert_eq!(single_selected_part(&sel, &segs), None);
        sel.click(&segs, 2, crate::waveform::ClickKind::Toggle);
        assert_eq!(
            single_selected_part(&sel, &segs),
            FrameRange::new(2000, 3000)
        );
        sel.click(&segs, 0, crate::waveform::ClickKind::Toggle);
        assert_eq!(single_selected_part(&sel, &segs), None);
    }

    #[test]
    fn pigulki_w_czesciach_bez_nakladania_i_z_przewijaniem() {
        let labels = vec![
            NoteLabel {
                start: 0,
                end: 1000,
                text: "a".into(),
            },
            NoteLabel {
                start: 1000,
                end: 2000,
                text: "b".into(),
            },
            NoteLabel {
                start: 2000,
                end: 2010,
                text: "c".into(),
            },
        ];
        let wave = Rect::from_min_size(pos2(10.0, 50.0), eframe::egui::vec2(300.0, 100.0));
        let mut view = TimeView::new(3000, 1000);
        let rects = note_rects(&labels, &view, wave, 18.0);
        // Trzecia czÄ™Ĺ›Ä‡ za wÄ…ska; dwie pierwsze obok siebie, w obszarze widma, u gĂłry.
        assert_eq!(rects.len(), 2);
        assert!(rects[0].1.right() < rects[1].1.left());
        for (_, r) in &rects {
            assert!(wave.contains_rect(*r));
            assert!((r.top() - (wave.top() + NOTE_INSET)).abs() < 1e-3);
        }
        // PrzybliĹĽenie i przewiniÄ™cie: opis idzie za czÄ™Ĺ›ciÄ…, poza widokiem znika.
        assert!(view.zoom(3.0, 0.0));
        let zoomed = note_rects(&labels, &view, wave, 18.0);
        assert_eq!(zoomed.len(), 1);
        assert!(zoomed[0].1.width() > rects[0].1.width());
        view.scroll_px(-1000.0, wave.width());
        let scrolled = note_rects(&labels, &view, wave, 18.0);
        assert!(scrolled.iter().all(|(i, _)| *i != 0));
    }
}
