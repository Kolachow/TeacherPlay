//! Zamiana zdarzenia „zmień pauzę” z widma na komendę `tp_store::Command`.
//!
//! Pauzy są kotwiczone ramką źródła (`PauseOverride.at`). Po zmianie progu ciszy w jednej
//! pauzie może leżeć kilka kotwic (z różnych podziałów) – wtedy zostaje jedna, a reszta
//! jest usuwana w tej samej komendzie złożonej (jeden krok cofania).

use tp_core::{PauseAction, PauseOverride, Segment};
use tp_store::{Command, CommandKind, Edit, ItemId};

/// Komenda ustawiająca modyfikację pauzy (`None` = przywróć oryginał). Zwraca `None`,
/// gdy nic by się nie zmieniło (komenda bez skutku nie powinna trafiać do historii).
///
/// `overrides` – aktualne modyfikacje pozycji (`store.pause_overrides(item)`), w kolejności,
/// w jakiej dostaje je `Schedule::build` (przy kilku kotwicach obowiązuje ostatnia).
pub fn pause_edit_command(
    item: ItemId,
    pause: &Segment,
    overrides: &[PauseOverride],
    action: Option<PauseAction>,
) -> Option<Command> {
    if !pause.is_pause() {
        return None;
    }
    let anchors: Vec<&PauseOverride> = overrides.iter().filter(|o| pause.contains(o.at)).collect();
    let current = anchors.last().map(|o| o.action);
    if current == action && anchors.len() <= 1 {
        return None;
    }
    let kind = match action {
        Some(PauseAction::Length { .. }) => CommandKind::PauseLength,
        Some(PauseAction::Skip) => CommandKind::PauseSkip,
        None => CommandKind::PauseRestore,
    };
    // Kotwica, która zostaje: obowiązująca (ostatnia) albo nowa w środku pauzy.
    let keep = action.map(|a| {
        anchors
            .last()
            .map(|o| o.at)
            .unwrap_or_else(|| PauseOverride::for_segment(pause, a).at)
    });
    let mut edits = Vec::new();
    for o in &anchors {
        if Some(o.at) != keep {
            edits.push(Edit::SetPause {
                item,
                at: o.at,
                action: None,
            });
        }
    }
    if let Some(at) = keep {
        edits.push(Edit::SetPause { item, at, action });
    }
    Some(Command::composite(kind, edits))
}

/// Akcja przycisku „×”: pominięta pauza wraca do oryginału, pozostałe są pomijane.
pub fn toggle_skip_action(current: Option<PauseAction>, skipped: bool) -> Option<PauseAction> {
    if skipped || current == Some(PauseAction::Skip) {
        None
    } else {
        Some(PauseAction::Skip)
    }
}

/// Akcja po wpisaniu długości: równa oryginałowi = przywrócenie oryginału.
pub fn length_action(ms: u32, original_ms: u64) -> Option<PauseAction> {
    if u64::from(ms) == original_ms {
        None
    } else {
        Some(PauseAction::Length { ms })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_core::SegmentKind;

    const ITEM: ItemId = ItemId(7);

    fn pause() -> Segment {
        Segment {
            kind: SegmentKind::Pause,
            start: 1_000,
            end: 2_000,
        }
    }

    fn set(at: u64, action: Option<PauseAction>) -> Edit {
        Edit::SetPause {
            item: ITEM,
            at,
            action,
        }
    }

    #[test]
    fn nowa_modyfikacja_w_srodku_pauzy() {
        let c = pause_edit_command(ITEM, &pause(), &[], Some(PauseAction::Skip)).unwrap();
        assert_eq!(c.kind, CommandKind::PauseSkip);
        assert_eq!(c.edits, vec![set(1_500, Some(PauseAction::Skip))]);
        let c =
            pause_edit_command(ITEM, &pause(), &[], Some(PauseAction::Length { ms: 3 })).unwrap();
        assert_eq!(c.kind, CommandKind::PauseLength);
    }

    #[test]
    fn istniejaca_kotwica_jest_uzywana_ponownie() {
        let o = [
            PauseOverride {
                at: 500,
                action: PauseAction::Skip,
            }, // inna pauza
            PauseOverride {
                at: 1_200,
                action: PauseAction::Skip,
            },
        ];
        let c =
            pause_edit_command(ITEM, &pause(), &o, Some(PauseAction::Length { ms: 900 })).unwrap();
        assert_eq!(
            c.edits,
            vec![set(1_200, Some(PauseAction::Length { ms: 900 }))]
        );
    }

    #[test]
    fn bez_zmian_nie_ma_komendy() {
        let o = [PauseOverride {
            at: 1_200,
            action: PauseAction::Skip,
        }];
        assert!(pause_edit_command(ITEM, &pause(), &o, Some(PauseAction::Skip)).is_none());
        assert!(pause_edit_command(ITEM, &pause(), &[], None).is_none());
        // Fragment z dźwiękiem nie ma modyfikacji.
        let sound = Segment {
            kind: SegmentKind::Sound,
            ..pause()
        };
        assert!(pause_edit_command(ITEM, &sound, &[], Some(PauseAction::Skip)).is_none());
    }

    #[test]
    fn przywrocenie_usuwa_wszystkie_kotwice_jednym_krokiem() {
        let o = [
            PauseOverride {
                at: 1_100,
                action: PauseAction::Length { ms: 10 },
            },
            PauseOverride {
                at: 1_900,
                action: PauseAction::Skip,
            },
        ];
        let c = pause_edit_command(ITEM, &pause(), &o, None).unwrap();
        assert_eq!(c.kind, CommandKind::PauseRestore);
        assert_eq!(c.edits, vec![set(1_100, None), set(1_900, None)]);
    }

    #[test]
    fn kilka_kotwic_zostaje_jedna() {
        let o = [
            PauseOverride {
                at: 1_100,
                action: PauseAction::Length { ms: 10 },
            },
            PauseOverride {
                at: 1_900,
                action: PauseAction::Skip,
            },
        ];
        // Ta sama akcja co obowiązująca, ale są dwie kotwice – sprzątamy.
        let c = pause_edit_command(ITEM, &pause(), &o, Some(PauseAction::Skip)).unwrap();
        assert_eq!(
            c.edits,
            vec![set(1_100, None), set(1_900, Some(PauseAction::Skip))]
        );
    }

    #[test]
    fn przycisk_x_i_wpisana_dlugosc() {
        assert_eq!(toggle_skip_action(None, false), Some(PauseAction::Skip));
        assert_eq!(toggle_skip_action(Some(PauseAction::Skip), true), None);
        // Długość 0 wygląda jak pominięcie – „×” przywraca oryginał.
        assert_eq!(
            toggle_skip_action(Some(PauseAction::Length { ms: 0 }), true),
            None
        );
        assert_eq!(
            toggle_skip_action(Some(PauseAction::Length { ms: 900 }), false),
            Some(PauseAction::Skip)
        );
        assert_eq!(length_action(1_200, 1_200), None);
        assert_eq!(length_action(0, 1_200), Some(PauseAction::Length { ms: 0 }));
    }
}
