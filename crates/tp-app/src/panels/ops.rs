//! Operacje paneli na bazie (bez okna, testowane na bazie w katalogu tymczasowym).
//! Każda zmiana zawartości playlisty idzie przez `store.execute` (albo przez metody
//! `Store`, które z niego korzystają); tworzenie i usuwanie playlist oraz jej kolejność
//! nie są krokami cofania (patrz PROGRESS.md, Faza 2).

use tp_core::{DetailLine, StartMarker};
use tp_store::{
    Command, CommandKind, Edit, Error, FileRef, ItemId, MediaHistory, MediaId, NewDetailPart,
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

/// „Zapisz jako…” (uwagi autora 1.1 pkt 1): nowa playlista `name` z bieżącą playlistą
/// `source` – pliki z listy (z pauzami, znacznikami i opisami części, jak „Wyślij do
/// playlisty”), linia szczegółowa ze znacznikiem Start i zapisane listy fragmentów w tej
/// samej kolejności. Bez otwartej playlisty (`None`) – same pliki z listy. Historia nowej
/// playlisty jest pusta; przy błędzie nowa playlista jest usuwana. Części, których nagrania
/// nie ma już w bibliotece, nie da się skopiować (komenda dodania wymaga nagrania) – zwraca
/// ich liczbę.
pub fn save_playlist_as(
    store: &mut Store,
    source: Option<PlaylistId>,
    panel: &[FileRef],
    name: &str,
) -> Result<(PlaylistId, usize)> {
    let id = save_as(store, panel, name)?;
    let Some(source) = source else {
        return Ok((id, 0));
    };
    let copied = copy_detail(store, source, id).and_then(|skipped| {
        store.clear_history(id)?;
        Ok(skipped)
    });
    match copied {
        Ok(skipped) => Ok((id, skipped)),
        Err(e) => {
            let _ = store.delete_playlist(id);
            Err(e)
        }
    }
}

/// Zapisane listy (po kolei: linia z listy → „Zapisz”) i na końcu linia szczegółowa.
fn copy_detail(store: &mut Store, source: PlaylistId, target: PlaylistId) -> Result<usize> {
    let mut skipped = 0;
    for list in store.detail_lists(source)? {
        skipped += fill_line(store, target, &list.line)?;
        store.execute(target, Command::detail_list_save(list.name.as_str()))?;
    }
    let line = store.detail_line(source)?;
    skipped += fill_line(store, target, &line)?;
    Ok(skipped)
}

/// Linia playlisty `target` := `line` (części z nagraniami z biblioteki, przerwy, Start).
fn fill_line(store: &mut Store, target: PlaylistId, line: &DetailLine) -> Result<usize> {
    store.execute(target, Command::detail_clear())?;
    let mut parts = Vec::new();
    let mut sources = Vec::new();
    for item in &line.items {
        if let Some(media) = store.media_by_hash(item.recording.as_str())? {
            parts.push(NewDetailPart::new(media.id, item.range).with_gap(item.gap_after_ms));
            sources.push(item.id);
        }
    }
    let skipped = line.items.len() - parts.len();
    if parts.is_empty() {
        return Ok(skipped);
    }
    let outcome = store.execute(target, Command::detail_add_parts(parts, None))?;
    let start = line.start.and_then(|s| {
        let i = sources.iter().position(|id| *id == s.item)?;
        let item = *outcome.created_detail_items.get(i)?;
        Some(StartMarker { item, at: s.at })
    });
    if start.is_some() {
        store.execute(target, Command::detail_set_start(start))?;
    }
    Ok(skipped)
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
