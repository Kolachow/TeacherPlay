//! Prawy panel „Playlisty” – czysta logika (kolejność, stan menu, nazwy plików eksportu,
//! co otworzyć po usunięciu).

use tp_store::{PlaylistId, PlaylistRecord, PLAYLIST_FILE_EXTENSION};

/// Stan pozycji menu kontekstowego playlisty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaylistMenuState {
    pub can_open: bool,
    pub can_rename: bool,
    pub can_export: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    pub can_delete: bool,
}

/// `busy` = trwa wczytywanie albo zadanie w tle.
pub fn playlist_menu_state(rows: &[PlaylistRecord], index: usize, busy: bool) -> PlaylistMenuState {
    let Some(row) = rows.get(index) else {
        return PlaylistMenuState {
            can_open: false,
            can_rename: false,
            can_export: false,
            can_move_up: false,
            can_move_down: false,
            can_delete: false,
        };
    };
    PlaylistMenuState {
        can_open: !busy,
        can_rename: !busy,
        // Pusta playlista nie ma czego eksportować.
        can_export: !busy && row.item_count > 0,
        can_move_up: !busy && index > 0,
        can_move_down: !busy && index + 1 < rows.len(),
        can_delete: !busy,
    }
}

/// Nowe miejsce playlisty po przesunięciu o jedno (`dir` < 0 w górę); `None` na krańcu.
pub fn move_target(len: usize, index: usize, dir: i32) -> Option<usize> {
    let t = if dir < 0 {
        index.checked_sub(1)?
    } else {
        index + 1
    };
    (index < len && t < len).then_some(t)
}

/// Którą playlistę otworzyć po usunięciu: jeśli usunięto otwartą – sąsiednią
/// (następna, a gdy to ostatnia, poprzednia), inaczej bez zmian.
pub fn open_after_delete(
    rows_before: &[PlaylistRecord],
    deleted: PlaylistId,
    open: Option<PlaylistId>,
) -> Option<PlaylistId> {
    if open != Some(deleted) {
        return open;
    }
    let i = rows_before.iter().position(|p| p.id == deleted)?;
    rows_before
        .get(i + 1)
        .or_else(|| i.checked_sub(1).and_then(|j| rows_before.get(j)))
        .map(|p| p.id)
}

/// Proponowana nazwa pliku eksportu: znaki niedozwolone w Windows → `_`, rozszerzenie
/// `.tpplaylist`.
pub fn default_export_name(playlist_name: &str) -> String {
    let cleaned: String = playlist_name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    let base = if trimmed.is_empty() {
        "playlist"
    } else {
        trimmed
    };
    // Nazwy zastrzeżone Windows (CON, NUL, …) dostają przedrostek.
    let stem = base.split('.').next().unwrap_or(base).to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    let base = if reserved {
        format!("_{base}")
    } else {
        base.to_owned()
    };
    format!("{base}.{PLAYLIST_FILE_EXTENSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(n: i64) -> Vec<PlaylistRecord> {
        (1..=n)
            .map(|i| PlaylistRecord {
                id: PlaylistId(i),
                name: format!("P{i}"),
                position: i,
                item_count: i as usize,
                created_at: 0,
                updated_at: 0,
            })
            .collect()
    }

    #[test]
    fn menu_playlisty() {
        let r = rows(3);
        let s = playlist_menu_state(&r, 0, false);
        assert!(s.can_open && s.can_export && !s.can_move_up && s.can_move_down);
        let s = playlist_menu_state(&r, 2, false);
        assert!(s.can_move_up && !s.can_move_down);
        let s = playlist_menu_state(&r, 1, true);
        assert!(!s.can_open && !s.can_delete && !s.can_export);
        assert!(!playlist_menu_state(&r, 9, false).can_open);
        let mut empty = rows(1);
        empty[0].item_count = 0;
        assert!(!playlist_menu_state(&empty, 0, false).can_export);
    }

    #[test]
    fn przesuwanie_bez_zawijania() {
        assert_eq!(move_target(3, 1, -1), Some(0));
        assert_eq!(move_target(3, 1, 1), Some(2));
        assert_eq!(move_target(3, 0, -1), None);
        assert_eq!(move_target(3, 2, 1), None);
        assert_eq!(move_target(0, 0, 1), None);
    }

    #[test]
    fn po_usunieciu_otwiera_sasiada() {
        let r = rows(3);
        assert_eq!(
            open_after_delete(&r, PlaylistId(1), Some(PlaylistId(1))),
            Some(PlaylistId(2))
        );
        assert_eq!(
            open_after_delete(&r, PlaylistId(3), Some(PlaylistId(3))),
            Some(PlaylistId(2))
        );
        // Usunięto inną niż otwarta – bez zmian.
        assert_eq!(
            open_after_delete(&r, PlaylistId(2), Some(PlaylistId(3))),
            Some(PlaylistId(3))
        );
        assert_eq!(open_after_delete(&r, PlaylistId(2), None), None);
        // Jedyna playlista.
        let one = rows(1);
        assert_eq!(
            open_after_delete(&one, PlaylistId(1), Some(PlaylistId(1))),
            None
        );
    }

    #[test]
    fn nazwa_pliku_eksportu() {
        assert_eq!(
            default_export_name("Kurs: tydzień 1/2"),
            "Kurs_ tydzień 1_2.tpplaylist"
        );
        assert_eq!(default_export_name("  "), "playlist.tpplaylist");
        assert_eq!(default_export_name("..."), "playlist.tpplaylist");
        assert_eq!(default_export_name("CON"), "_CON.tpplaylist");
        assert_eq!(default_export_name("com1"), "_com1.tpplaylist");
        assert_eq!(default_export_name("Moja"), "Moja.tpplaylist");
    }
}
