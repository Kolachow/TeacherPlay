//! Lewy panel „Wczytane pliki” – czysta logika (wybór, kolejność, sąsiedzi, stan menu).
//!
//! Panel to lista [`FileRef`] z `session_state.files.panel`. Gdy otwarta jest playlista,
//! panel jest dokładnym odbiciem jej pozycji (kolejność też); bez playlisty to same
//! nagrania ([`FileRef::media`]), dopóki pierwsza zmiana nie utworzy playlisty.

use tp_store::{FileRef, ItemId, ItemRecord, MediaId, MediaRecord, Store};

/// Wiersz panelu do narysowania (budowany przy zmianie listy, nie co klatkę).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub file: FileRef,
    pub name: String,
    pub duration_ms: Option<u64>,
    /// Pozycja playlisty (ma własne modyfikacje).
    pub is_item: bool,
}

/// Nazwa do pokazania: własna nazwa pozycji albo nazwa pliku nagrania.
pub fn display_name(title: Option<&str>, media: &MediaRecord) -> String {
    match title.map(str::trim) {
        Some(t) if !t.is_empty() => t.to_owned(),
        _ => media.original_name.clone(),
    }
}

/// Buduje wiersze panelu z bazy. Wpisy bez nagrania w bazie są pomijane.
pub fn build_rows(store: &Store, panel: &[FileRef]) -> Vec<FileRow> {
    panel
        .iter()
        .filter_map(|f| {
            let media = store.media(f.media).ok().flatten()?;
            let title = f
                .item
                .and_then(|i| store.item(i).ok().flatten())
                .and_then(|i| i.title);
            Some(FileRow {
                file: *f,
                name: display_name(title.as_deref(), &media),
                duration_ms: media.info.map(|i| i.duration_ms),
                is_item: f.item.is_some(),
            })
        })
        .collect()
}

/// Panel odbijający pozycje playlisty (w jej kolejności).
pub fn refs_from_items(items: &[ItemRecord]) -> Vec<FileRef> {
    items.iter().map(|i| FileRef::item(i.media, i.id)).collect()
}

/// „3:05” albo „1:02:03”; `None` → „–”.
pub fn format_clock(ms: Option<u64>) -> String {
    let Some(ms) = ms else {
        return "–".into();
    };
    let secs = (ms + 500) / 1000;
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Nazwa wpisana przez użytkownika: bez znaków sterujących, przycięta, ≤ 200 znaków.
/// Pusta = `None` (wraca nazwa pliku).
pub fn clean_title(text: &str) -> Option<String> {
    let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(
        trimmed
            .chars()
            .take(tp_store::MAX_PLAYLIST_NAME_CHARS)
            .collect(),
    )
}

pub fn index_of(panel: &[FileRef], file: FileRef) -> Option<usize> {
    panel.iter().position(|f| *f == file)
}

/// Pierwszy wpis dotyczący tego nagrania.
pub fn index_of_media(panel: &[FileRef], media: MediaId) -> Option<usize> {
    panel.iter().position(|f| f.media == media)
}

/// `(jest poprzedni, jest następny)` względem zaznaczonego pliku (włącza ⏮ ⏭ na pasku).
pub fn neighbors(panel: &[FileRef], selected: Option<FileRef>) -> (bool, bool) {
    match selected.and_then(|s| index_of(panel, s)) {
        Some(i) => (i > 0, i + 1 < panel.len()),
        None => (false, false),
    }
}

/// Sąsiedni plik (`dir` < 0 poprzedni, > 0 następny); na krańcu `None` (bez zawijania).
pub fn step(panel: &[FileRef], selected: Option<FileRef>, dir: i32) -> Option<FileRef> {
    let i = index_of(panel, selected?)?;
    let j = if dir < 0 { i.checked_sub(1)? } else { i + 1 };
    panel.get(j).copied()
}

/// Dodaje nagranie do panelu bez playlisty. Zwraca `(indeks, czy dodano)`; nagranie, które
/// już jest na liście (jako plik albo pozycja), nie jest dodawane drugi raz.
pub fn add_media(panel: &mut Vec<FileRef>, media: MediaId) -> (usize, bool) {
    if let Some(i) = index_of_media(panel, media) {
        return (i, false);
    }
    panel.push(FileRef::media(media));
    (panel.len() - 1, true)
}

/// Zamienia wpis (np. nagranie → pozycja po utworzeniu pozycji).
pub fn replace(panel: &mut [FileRef], old: FileRef, new: FileRef) {
    for f in panel.iter_mut().filter(|f| **f == old) {
        *f = new;
    }
}

/// Wynik przesunięcia wpisu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reorder {
    pub new_index: usize,
    /// Gdy panel odbija playlistę: pozycja i jej nowe miejsce w playliście
    /// (do `Edit::MoveItem`, liczone w liście po wyjęciu pozycji).
    pub playlist_move: Option<(ItemId, usize)>,
}

/// Planuje przesunięcie wpisu o jedno miejsce (`dir` < 0 w górę). `items` – pozycje otwartej
/// playlisty w jej kolejności (puste, gdy brak playlisty).
pub fn plan_move(
    panel: &[FileRef],
    index: usize,
    dir: i32,
    items: &[ItemRecord],
) -> Option<Reorder> {
    let target = if dir < 0 {
        index.checked_sub(1)?
    } else {
        index + 1
    };
    if index >= panel.len() || target >= panel.len() {
        return None;
    }
    let playlist_move = match (panel[index].item, panel[target].item) {
        (Some(moved), Some(neighbor)) => {
            let to = items.iter().position(|i| i.id == neighbor)?;
            Some((moved, to))
        }
        _ => None,
    };
    Some(Reorder {
        new_index: target,
        playlist_move,
    })
}

/// Stan pozycji menu kontekstowego pliku.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileMenuState {
    pub can_open: bool,
    pub can_send: bool,
    pub can_rename: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    pub can_remove_from_list: bool,
    pub can_remove_from_library: bool,
}

/// `busy` = trwa wczytywanie albo zadanie w tle (otwieranie i operacje na bazie wstrzymane).
pub fn file_menu_state(panel_len: usize, index: usize, busy: bool) -> FileMenuState {
    let valid = index < panel_len;
    FileMenuState {
        can_open: valid && !busy,
        can_send: valid && !busy,
        can_rename: valid && !busy,
        can_move_up: valid && !busy && index > 0,
        can_move_down: valid && !busy && index + 1 < panel_len,
        can_remove_from_list: valid && !busy,
        can_remove_from_library: valid && !busy,
    }
}

/// Co zrobić z prośbą o usunięcie nagrania z biblioteki.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemovalCheck {
    /// Nagranie jest w playlistach (podane nazwy) – nie wolno usuwać.
    InPlaylists(Vec<String>),
    /// Można usunąć po potwierdzeniu w oknie; okno mówi o podanych skutkach.
    Confirm(RemovalWarnings),
}

/// Skutki usunięcia nagrania z biblioteki, o których okno potwierdzenia uprzedza.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemovalWarnings {
    /// Historia cofania odwołuje się do nagrania – zostanie wyczyszczona.
    pub clears_history: bool,
    /// Linie szczegółowe i zapisane listy z częściami tego nagrania (pokażą „brak
    /// nagrania”).
    pub detail: DetailUsage,
}

/// Gdzie części linii szczegółowej używają nagrania (przegląd Fazy 9, W1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DetailUsage {
    /// Playlisty, których bieżąca linia szczegółowa ma części tego nagrania.
    pub lines: usize,
    /// Zapisane listy fragmentów (wszystkich playlist) z częściami tego nagrania.
    pub lists: usize,
}

impl DetailUsage {
    pub fn is_empty(&self) -> bool {
        self.lines == 0 && self.lists == 0
    }
}

pub fn removal_check(
    playlists_using: Vec<String>,
    history_references: bool,
    detail: DetailUsage,
) -> RemovalCheck {
    if !playlists_using.is_empty() {
        RemovalCheck::InPlaylists(playlists_using)
    } else {
        RemovalCheck::Confirm(RemovalWarnings {
            clears_history: history_references,
            detail,
        })
    }
}

/// Nazwy playlist zawierających nagranie.
pub fn playlists_using_media(store: &Store, media: MediaId) -> Vec<String> {
    let Ok(playlists) = store.playlists() else {
        return Vec::new();
    };
    playlists
        .into_iter()
        .filter(|p| {
            store
                .items(p.id)
                .map(|items| items.iter().any(|i| i.media == media))
                .unwrap_or(false)
        })
        .map(|p| p.name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_store::PlaylistId;

    fn m(n: i64) -> FileRef {
        FileRef::media(MediaId(n))
    }

    fn it(media: i64, item: i64) -> FileRef {
        FileRef::item(MediaId(media), ItemId(item))
    }

    fn rec(id: i64, media: i64) -> ItemRecord {
        ItemRecord {
            id: ItemId(id),
            playlist: PlaylistId(1),
            media: MediaId(media),
            position: id,
            title: None,
            created_at: 0,
        }
    }

    #[test]
    fn sasiedzi_i_krok_bez_zawijania() {
        let p = [m(1), m(2), m(3)];
        assert_eq!(neighbors(&p, Some(m(1))), (false, true));
        assert_eq!(neighbors(&p, Some(m(2))), (true, true));
        assert_eq!(neighbors(&p, Some(m(3))), (true, false));
        assert_eq!(neighbors(&p, None), (false, false));
        assert_eq!(neighbors(&p, Some(m(9))), (false, false));
        assert_eq!(step(&p, Some(m(2)), 1), Some(m(3)));
        assert_eq!(step(&p, Some(m(2)), -1), Some(m(1)));
        assert_eq!(step(&p, Some(m(1)), -1), None);
        assert_eq!(step(&p, Some(m(3)), 1), None);
        assert_eq!(step(&[], None, 1), None);
    }

    #[test]
    fn dodawanie_bez_duplikatow() {
        let mut p = vec![it(1, 10)];
        assert_eq!(add_media(&mut p, MediaId(1)), (0, false));
        assert_eq!(add_media(&mut p, MediaId(2)), (1, true));
        assert_eq!(p, vec![it(1, 10), m(2)]);
    }

    #[test]
    fn zamiana_nagrania_na_pozycje() {
        let mut p = vec![m(1), m(2)];
        replace(&mut p, m(2), it(2, 7));
        assert_eq!(p, vec![m(1), it(2, 7)]);
    }

    #[test]
    fn przesuniecie_pozycji_planuje_move_item() {
        let items = [rec(10, 1), rec(11, 2), rec(12, 3)];
        let panel = refs_from_items(&items);
        let r = plan_move(&panel, 2, -1, &items).unwrap();
        assert_eq!(r.new_index, 1);
        assert_eq!(r.playlist_move, Some((ItemId(12), 1)));
        let r = plan_move(&panel, 0, 1, &items).unwrap();
        assert_eq!(r.playlist_move, Some((ItemId(10), 1)));
        assert_eq!(plan_move(&panel, 0, -1, &items), None);
        assert_eq!(plan_move(&panel, 2, 1, &items), None);
        assert_eq!(plan_move(&panel, 7, -1, &items), None);
    }

    #[test]
    fn przesuniecie_samych_nagran_nie_rusza_playlisty() {
        let panel = [m(1), m(2)];
        let r = plan_move(&panel, 1, -1, &[]).unwrap();
        assert_eq!(r.new_index, 0);
        assert_eq!(r.playlist_move, None);
    }

    #[test]
    fn menu_pliku_zalezy_od_miejsca_i_zajetosci() {
        let s = file_menu_state(3, 0, false);
        assert!(s.can_open && s.can_send && !s.can_move_up && s.can_move_down);
        let s = file_menu_state(3, 2, false);
        assert!(s.can_move_up && !s.can_move_down);
        let s = file_menu_state(1, 0, false);
        assert!(!s.can_move_up && !s.can_move_down);
        let s = file_menu_state(3, 1, true);
        assert!(!s.can_open && !s.can_rename && !s.can_remove_from_library);
        assert!(!file_menu_state(3, 5, false).can_open);
    }

    #[test]
    fn usuwanie_z_biblioteki() {
        let detail = DetailUsage { lines: 1, lists: 2 };
        assert_eq!(
            removal_check(vec!["A".into()], true, detail),
            RemovalCheck::InPlaylists(vec!["A".into()])
        );
        assert_eq!(
            removal_check(vec![], true, DetailUsage::default()),
            RemovalCheck::Confirm(RemovalWarnings {
                clears_history: true,
                detail: DetailUsage::default()
            })
        );
        assert_eq!(
            removal_check(vec![], false, detail),
            RemovalCheck::Confirm(RemovalWarnings {
                clears_history: false,
                detail
            })
        );
        assert!(DetailUsage::default().is_empty() && !detail.is_empty());
    }

    #[test]
    fn czas_i_nazwy() {
        assert_eq!(format_clock(Some(161_000)), "2:41");
        assert_eq!(format_clock(Some(3_723_000)), "1:02:03");
        assert_eq!(format_clock(None), "–");
        assert_eq!(clean_title("  Dialog \u{7}1 "), Some("Dialog 1".into()));
        assert_eq!(clean_title("   "), None);
        assert_eq!(clean_title(&"x".repeat(500)).unwrap().chars().count(), 200);
    }
}
