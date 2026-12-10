//! Znaczniki w linii szczegółowej: komendy (`store.execute`), opisy, kolory,
//! rozmieszczenie etykiet i trafianie kliknięciem. Czysta logika bez okna.
//!
//! Znacznik jest kotwiczony ramką źródła (`Marker::at`), tak jak pauzy – zmiana progu
//! ciszy ani tempa nie przesuwa go w nagraniu.

use eframe::egui::Color32;
use tp_store::{Command, ItemId, Marker, MarkerId, NewMarker};

use crate::waveform::MarkerTick;

/// Najdłuższy opis znacznika (dłuższy jest przycinany).
pub const MAX_MARKER_LABEL_CHARS: usize = 100;

/// Opis po oczyszczeniu: bez znaków sterujących, bez spacji na brzegach, najwyżej
/// [`MAX_MARKER_LABEL_CHARS`] znaków. `None` = pusty (niedozwolony).
pub fn clean_label(input: &str) -> Option<String> {
    let no_ctrl: String = input
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let s: String = no_ctrl
        .trim()
        .chars()
        .take(MAX_MARKER_LABEL_CHARS)
        .collect();
    let s = s.trim_end().to_owned();
    (!s.is_empty()).then_some(s)
}

/// Kolor egui → zapis w bazie (0xRRGGBB).
pub fn color_to_rgb(c: Color32) -> u32 {
    (u32::from(c.r()) << 16) | (u32::from(c.g()) << 8) | u32::from(c.b())
}

/// Zapis w bazie (0xRRGGBB) → kolor egui.
pub fn rgb_to_color(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Numer dla domyślnego opisu nowego znacznika („Znacznik N”).
pub fn next_marker_number(markers: &[Marker]) -> usize {
    markers.len() + 1
}

/// Nowy znacznik w ramce `frame` (jedna komenda = jeden krok cofania).
pub fn add_marker_command(item: ItemId, frame: u64, label: &str, color: Option<u32>) -> Command {
    let label = clean_label(label).unwrap_or_else(|| "?".to_owned());
    Command::add_marker(
        item,
        NewMarker {
            at: frame,
            label,
            color,
        },
    )
}

/// Przesunięcie znacznika; `None`, gdy położenie się nie zmieniło.
pub fn move_marker_command(marker: &Marker, frame: u64) -> Option<Command> {
    (marker.at != frame).then(|| {
        let mut m = NewMarker::from(marker);
        m.at = frame;
        Command::update_marker(marker.id, m)
    })
}

/// Błąd zmiany opisu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelError {
    Empty,
}

/// Nowy opis i kolor; `Ok(None)`, gdy nic się nie zmieniło.
pub fn edit_marker_command(
    marker: &Marker,
    label: &str,
    color: Option<u32>,
) -> Result<Option<Command>, LabelError> {
    let label = clean_label(label).ok_or(LabelError::Empty)?;
    if label == marker.label && color == marker.color {
        return Ok(None);
    }
    let mut m = NewMarker::from(marker);
    m.label = label;
    m.color = color;
    Ok(Some(Command::update_marker(marker.id, m)))
}

pub fn remove_marker_command(marker: &Marker) -> Command {
    Command::remove_marker(marker.id)
}

/// Znaczniki w `[start, end]` posortowane po czasie (linia szczegółowa).
pub fn markers_in(markers: &[Marker], start: u64, end: u64) -> Vec<&Marker> {
    let mut v: Vec<&Marker> = markers
        .iter()
        .filter(|m| m.at >= start && m.at <= end)
        .collect();
    v.sort_by_key(|m| (m.at, m.id.0));
    v
}

/// Kreski znaczników na głównym widmie.
pub fn marker_ticks(markers: &[Marker]) -> Vec<MarkerTick> {
    markers
        .iter()
        .map(|m| MarkerTick {
            frame: m.at,
            color: m.color.map(rgb_to_color),
        })
        .collect()
}

/// Znacznik najbliższy `x` w odległości ≤ `slop` pikseli (`positions`: id + x kreski).
pub fn hit_test_marker(positions: &[(MarkerId, f32)], x: f32, slop: f32) -> Option<MarkerId> {
    positions
        .iter()
        .map(|&(id, mx)| (id, (mx - x).abs()))
        .filter(|&(_, d)| d <= slop)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// Etykieta do rozmieszczenia: znacznik, x kreski, szerokość tekstu (z marginesem).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkerLabelRequest {
    pub id: MarkerId,
    pub x: f32,
    pub width: f32,
}

/// Miejsce etykiety: wiersz (0 = górny) i zakres poziomy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkerLabelSlot {
    pub id: MarkerId,
    pub row: usize,
    pub x0: f32,
    pub x1: f32,
}

/// Rozmieszcza etykiety (żądania posortowane po `x`) w `rows` wierszach bez nakładania.
/// Etykieta zaczyna się przy kresce, a przy prawej krawędzi kończy się na niej. Etykiety,
/// dla których nie ma miejsca, są pomijane (opis widać w podpowiedzi i menu).
pub fn layout_marker_labels(
    requests: &[MarkerLabelRequest],
    left: f32,
    right: f32,
    rows: usize,
    gap: f32,
) -> Vec<MarkerLabelSlot> {
    let mut row_end = vec![f32::NEG_INFINITY; rows];
    let mut out = Vec::new();
    for r in requests {
        let w = r.width.min(right - left).max(0.0);
        let x0 = r.x.min(right - w).max(left);
        let x1 = x0 + w;
        if let Some(row) = (0..rows).find(|&i| x0 >= row_end[i] + gap) {
            row_end[row] = x1;
            out.push(MarkerLabelSlot {
                id: r.id,
                row,
                x0,
                x1,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_store::Edit;

    fn marker(id: i64, at: u64, label: &str) -> Marker {
        Marker {
            id: MarkerId(id),
            item: ItemId(1),
            at,
            label: label.into(),
            color: None,
        }
    }

    #[test]
    fn opis_oczyszczany() {
        assert_eq!(
            clean_label("  Zadanie 2a \n").as_deref(),
            Some("Zadanie 2a")
        );
        assert_eq!(clean_label("a\tb").as_deref(), Some("a b"));
        assert_eq!(clean_label("   "), None);
        assert_eq!(clean_label("\u{7}"), None);
        let long = "ż".repeat(300);
        assert_eq!(
            clean_label(&long).unwrap().chars().count(),
            MAX_MARKER_LABEL_CHARS
        );
    }

    #[test]
    fn kolory_rgb() {
        let c = Color32::from_rgb(0x12, 0x34, 0x56);
        assert_eq!(color_to_rgb(c), 0x12_34_56);
        assert_eq!(rgb_to_color(0x12_34_56), c);
        let ticks = marker_ticks(&[Marker {
            color: Some(0xFF_00_00),
            ..marker(1, 10, "a")
        }]);
        assert_eq!(ticks[0].frame, 10);
        assert_eq!(ticks[0].color, Some(Color32::from_rgb(255, 0, 0)));
    }

    #[test]
    fn komendy_znacznikow() {
        let cmd = add_marker_command(ItemId(3), 500, " Część 1 ", Some(0xAB));
        assert_eq!(
            cmd.edits,
            vec![Edit::AddMarker {
                item: ItemId(3),
                marker: NewMarker {
                    at: 500,
                    label: "Część 1".into(),
                    color: Some(0xAB)
                }
            }]
        );
        let m = marker(7, 100, "x");
        assert!(move_marker_command(&m, 100).is_none());
        let mv = move_marker_command(&m, 250).unwrap();
        assert_eq!(
            mv.edits,
            vec![Edit::UpdateMarker {
                id: MarkerId(7),
                marker: NewMarker {
                    at: 250,
                    label: "x".into(),
                    color: None
                }
            }]
        );
        assert_eq!(edit_marker_command(&m, " x ", None), Ok(None));
        assert_eq!(edit_marker_command(&m, "  ", None), Err(LabelError::Empty));
        let ed = edit_marker_command(&m, "y", Some(1)).unwrap().unwrap();
        assert_eq!(
            ed.edits,
            vec![Edit::UpdateMarker {
                id: MarkerId(7),
                marker: NewMarker {
                    at: 100,
                    label: "y".into(),
                    color: Some(1)
                }
            }]
        );
        assert_eq!(
            remove_marker_command(&m).edits,
            vec![Edit::RemoveMarker { id: MarkerId(7) }]
        );
    }

    #[test]
    fn znaczniki_we_fragmencie_i_trafianie() {
        let all = [
            marker(1, 300, "c"),
            marker(2, 100, "a"),
            marker(3, 900, "z"),
        ];
        let ids: Vec<i64> = markers_in(&all, 100, 300).iter().map(|m| m.id.0).collect();
        assert_eq!(ids, vec![2, 1]);
        assert_eq!(next_marker_number(&all), 4);

        let pos = [(MarkerId(1), 10.0), (MarkerId(2), 16.0)];
        assert_eq!(hit_test_marker(&pos, 12.0, 5.0), Some(MarkerId(1)));
        assert_eq!(hit_test_marker(&pos, 14.0, 5.0), Some(MarkerId(2)));
        assert_eq!(hit_test_marker(&pos, 40.0, 5.0), None);
    }

    #[test]
    fn etykiety_bez_nakladania() {
        let req = |id, x, width| MarkerLabelRequest {
            id: MarkerId(id),
            x,
            width,
        };
        let slots = layout_marker_labels(
            &[
                req(1, 0.0, 50.0),
                req(2, 20.0, 50.0),
                req(3, 40.0, 50.0),
                req(4, 80.0, 30.0),
                req(5, 195.0, 40.0),
            ],
            0.0,
            200.0,
            2,
            4.0,
        );
        let got: Vec<(i64, usize, f32)> = slots.iter().map(|s| (s.id.0, s.row, s.x0)).collect();
        // 1 → wiersz 0, 2 → wiersz 1, 3 się nie mieści, 4 → wiersz 0 (za 1),
        // 5 przy prawej krawędzi kończy się na 200.
        assert_eq!(
            got,
            vec![(1, 0, 0.0), (2, 1, 20.0), (4, 0, 80.0), (5, 0, 160.0)]
        );
        assert!(slots.iter().all(|s| s.x1 <= 200.0));
    }
}
