//! Operacje paneli na bazie (bez okna, testowane na bazie w katalogu tymczasowym).
//! Każda zmiana zawartości playlisty idzie przez `store.execute` (albo przez metody
//! `Store`, które z niego korzystają); tworzenie i usuwanie playlist oraz jej kolejność
//! nie są krokami cofania (patrz PROGRESS.md, Faza 2).

use std::collections::HashSet;

use tp_core::DetailLine;
use tp_store::{
    Command, CommandKind, DuplicateReport, Edit, Error, FileRef, ItemId, MediaHistory, MediaId,
    Outcome, PlaylistId, Result, Store,
};

use super::files::{playlists_using_media, removal_check, DetailUsage, RemovalCheck};

/// Klucz Fluent komunikatu „historia odwołuje się do nagrania”; niesiony w
/// `Error::HistoryMismatch`, okno tłumaczy go przy wyświetlaniu.
pub const HISTORY_REFERENCES_MEDIA_KEY: &str = "pnl-err-history-refs";

fn not_found(what: &'static str, id: i64) -> Error {
    Error::NotFound { what, id }
}

/// Pozycje otwartej playlisty jako wpisy panelu (w kolejności playlisty).
pub fn panel_of(store: &Store, playlist: PlaylistId) -> Result<Vec<FileRef>> {
    Ok(super::files::refs_from_items(&store.items(playlist)?))
}

/// „Wyślij do playlisty”: pozycja → kopia z modyfikacjami, samo nagranie → nowa pozycja.
pub fn send_file(store: &mut Store, file: FileRef, target: PlaylistId) -> Result<Outcome> {
    match file.item {
        Some(item) => store.send_to_playlist(item, target),
        None => store.add_media_to_playlist(target, file.media),
    }
}

/// Nowa playlista z kopią całej listy plików (modyfikacje pozycji zostają skopiowane).
/// Historia nowej playlisty jest pusta – samo utworzenie nie jest krokiem cofania.
/// Przy błędzie nowa playlista jest usuwana.
pub fn save_as(store: &mut Store, panel: &[FileRef], name: &str) -> Result<PlaylistId> {
    let id = store.create_playlist(name)?;
    let filled = panel
        .iter()
        .try_for_each(|f| send_file(store, *f, id).map(|_| ()))
        .and_then(|()| store.clear_history(id));
    match filled {
        Ok(()) => Ok(id),
        Err(e) => {
            let _ = store.delete_playlist(id);
            Err(e)
        }
    }
}

/// „Zapisz jako…” (uwagi autora 1.1 pkt 1, przegląd po teście D2): nowa playlista `name`
/// z bieżącą playlistą `source` – pozycje z pauzami, znacznikami i opisami części, linia
/// szczegółowa ze znacznikiem Start i zapisane listy fragmentów w tej samej kolejności –
/// w **jednej** transakcji ([`Store::duplicate_playlist_with`]). Pliki z listy, których nie
/// ma wśród pozycji źródła (np. samo nagranie, `FileRef.item = None`), trafiają w tej samej
/// transakcji na koniec kopii w kolejności listy; plik, którego już nie ma, jest pomijany
/// (`files_not_added`). Części bez nagrania w bibliotece są kopiowane jako „brak nagrania”
/// (`missing_recordings`). Historia nowej playlisty jest pusta, źródło bez zmian; przy
/// błędzie nie zostaje nic. Bez otwartej playlisty (`None`) – same pliki z listy.
pub fn save_playlist_as(
    store: &mut Store,
    source: Option<PlaylistId>,
    panel: &[FileRef],
    name: &str,
) -> Result<(PlaylistId, DuplicateReport)> {
    let Some(source) = source else {
        let id = save_as(store, panel, name)?;
        let report = DuplicateReport {
            files_added: panel.len(),
            ..DuplicateReport::default()
        };
        return Ok((id, report));
    };
    let own: HashSet<ItemId> = store.items(source)?.into_iter().map(|i| i.id).collect();
    let extra: Vec<FileRef> = panel
        .iter()
        .filter(|f| f.item.is_none_or(|i| !own.contains(&i)))
        .copied()
        .collect();
    store.duplicate_playlist_with(source, name, &extra)
}

/// Zapewnia pozycję dla nagrania: otwarta playlista albo – gdy jej nie ma – nowa
/// (`default_name`) z całą listą plików. Zwraca `(playlista, pozycja, czy utworzono playlistę)`.
pub fn ensure_item(
    store: &mut Store,
    open: Option<PlaylistId>,
    default_name: &str,
    panel: &[FileRef],
    media: MediaId,
    current: Option<ItemId>,
) -> Result<(PlaylistId, ItemId, bool)> {
    let (pl, created) = match open {
        Some(p) => (p, false),
        None => (save_as(store, panel, default_name)?, true),
    };
    if let Some(item) = current {
        if store.item(item)?.is_some_and(|r| r.playlist == pl) {
            return Ok((pl, item, created));
        }
    }
    if let Some(rec) = store.items(pl)?.into_iter().find(|i| i.media == media) {
        return Ok((pl, rec.id, created));
    }
    let outcome = store.add_media_to_playlist(pl, media)?;
    let item = outcome
        .created_items
        .first()
        .copied()
        .ok_or_else(|| not_found("pozycja", 0))?;
    Ok((pl, item, created))
}

fn playlist_of(store: &Store, item: ItemId) -> Result<PlaylistId> {
    Ok(store
        .item(item)?
        .ok_or_else(|| not_found("pozycja", item.0))?
        .playlist)
}

/// Własna nazwa pozycji (`None` = nazwa pliku).
pub fn rename_item(store: &mut Store, item: ItemId, title: Option<String>) -> Result<Outcome> {
    let pl = playlist_of(store, item)?;
    store.execute(
        pl,
        Command::new(CommandKind::ItemRename, Edit::RenameItem { item, title }),
    )
}

/// Usunięcie pozycji z playlisty (cofane).
pub fn remove_item(store: &mut Store, item: ItemId) -> Result<Outcome> {
    let pl = playlist_of(store, item)?;
    store.execute(
        pl,
        Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item }),
    )
}

/// Przeniesienie pozycji na miejsce `index` (liczone po wyjęciu pozycji; cofane).
pub fn move_item(store: &mut Store, item: ItemId, index: usize) -> Result<Outcome> {
    let pl = playlist_of(store, item)?;
    store.execute(
        pl,
        Command::new(CommandKind::ItemMove, Edit::MoveItem { item, index }),
    )
}

/// Sprawdza, czy nagranie można usunąć z biblioteki (patrz [`RemovalCheck`]): playlisty,
/// historia cofania oraz linie szczegółowe i zapisane listy fragmentów (W1 z przeglądu
/// Fazy 9 – ich części po usunięciu pokazują „brak nagrania”, więc okno o tym uprzedza).
pub fn check_removal(store: &Store, media: MediaId) -> Result<RemovalCheck> {
    Ok(removal_check(
        playlists_using_media(store, media),
        store.history_references_media(media)?,
        detail_usage(store, media)?,
    ))
}

/// Ile linii szczegółowych (playlist) i zapisanych list fragmentów ma części nagrania.
pub fn detail_usage(store: &Store, media: MediaId) -> Result<DetailUsage> {
    let mut usage = DetailUsage::default();
    // Szybka odpowiedź z indeksu bazy – zwykle nagranie nie jest w żadnej linii.
    if !store.detail_references_media(media)? {
        return Ok(usage);
    }
    let Some(rec) = store.media(media)? else {
        return Ok(usage);
    };
    let uses = |line: &DetailLine| {
        line.items
            .iter()
            .any(|i| i.recording.as_str() == rec.sha256)
    };
    for pl in store.playlists()? {
        if uses(&store.detail_line(pl.id)?) {
            usage.lines += 1;
        }
        usage.lists += store
            .detail_lists(pl.id)?
            .iter()
            .filter(|l| uses(&l.line))
            .count();
    }
    Ok(usage)
}

/// Usuwa nagranie z biblioteki. `clear_history` – czyści też historię cofania wszystkich
/// playlist (potrzebne, gdy `history_references_media`), w tej samej transakcji co wpis
/// nagrania: błąd (np. plik zablokowany) nie zmienia ani historii, ani biblioteki.
/// Nagranie użyte w playliście kończy się `Error::MediaInUse` i nic się nie zmienia.
pub fn delete_media(store: &mut Store, media: MediaId, clear_history: bool) -> Result<()> {
    if !playlists_using_media(store, media).is_empty() {
        return Err(Error::MediaInUse);
    }
    let history = if clear_history {
        MediaHistory::ClearAll
    } else if store.history_references_media(media)? {
        // Bez zgody na czyszczenie nie psujemy cofania.
        return Err(Error::HistoryMismatch(HISTORY_REFERENCES_MEDIA_KEY.into()));
    } else {
        MediaHistory::Keep
    };
    store.remove_media_with(media, history)
}
