//! „Zapisz jako…”: kopia całej playlisty pod nową nazwą w **jednej** transakcji
//! (przegląd po teście 1.1, ustalenie D2).
//!
//! Kopiowane są wiersze, a nie komendy, więc:
//! - przerwanie procesu albo błąd w środku nie zostawia niepełnej playlisty (transakcja jest
//!   wycofywana w całości, źródło jest tylko czytane);
//! - historia cofania nowej playlisty jest pusta (żaden wiersz `undo_log` nie powstaje);
//! - części linii szczegółowej i zapisanych list, których nagrania nie ma już w bibliotece,
//!   są kopiowane bez zmian (hash treści, rozszerzenie i nazwa z chwili dodania – tabela
//!   `detail_item` nie ma klucza obcego do `media`). W kopii pokazują „brak nagrania” tak
//!   samo jak w źródle, a ponowny import pliku przywraca je w obu playlistach.
//!   [`DuplicateReport::missing_recordings`] podaje ich liczbę, żeby UI mogło o tym
//!   powiedzieć.
//! - [`Store::duplicate_playlist_with`] dopisuje w tej samej transakcji pliki spoza
//!   playlisty (np. z lewego panelu): pozycję z innej playlisty z jej modyfikacjami albo
//!   samo nagranie. Plik, którego już nie ma (pozycja albo nagranie usunięte), jest
//!   pomijany i liczony w [`DuplicateReport::files_not_added`].

use rusqlite::{params, OptionalExtension, Transaction};

use crate::db::{now_ms, Store};
use crate::error::{Error, Result};
use crate::model::{ItemId, PlaylistId};
use crate::playlist::insert_playlist;
use crate::session::FileRef;

/// Co trafiło do kopii playlisty ([`Store::duplicate_playlist`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DuplicateReport {
    /// Pozycje playlisty (z pauzami, znacznikami i opisami części).
    pub items: usize,
    /// Części roboczej linii szczegółowej.
    pub line_parts: usize,
    /// Zapisane listy fragmentów.
    pub lists: usize,
    /// Części wszystkich zapisanych list razem.
    pub list_parts: usize,
    /// Skopiowane części (linii i list), których nagrania nie ma w bibliotece – w kopii,
    /// jak w źródle, mają stan „brak nagrania”.
    pub missing_recordings: usize,
    /// Dodatkowe pliki ([`Store::duplicate_playlist_with`]) dopisane na koniec kopii.
    pub files_added: usize,
    /// Dodatkowe pliki pominięte, bo ich pozycji albo nagrania już nie ma.
    pub files_not_added: usize,
}

impl Store {
    /// „Zapisz jako…”: nowa playlista `name` (na końcu listy playlist) z pełną kopią
    /// playlisty `source` – pozycje w tej samej kolejności z własnymi nazwami, zmianami
    /// pauz, znacznikami i opisami części, robocza linia szczegółowa (części, przerwy,
    /// znacznik Start) i zapisane listy fragmentów w tej samej kolejności.
    ///
    /// Wszystko w jednej transakcji: przy błędzie nie zostaje żadna część kopii, a źródło
    /// nie jest zmieniane. Historia cofania nowej playlisty jest pusta. Nazwa jest
    /// sprawdzana jak w [`Store::create_playlist`] (pusta albo za długa →
    /// [`Error::InvalidName`]; powtórzona nazwa jest dozwolona, jak przy tworzeniu).
    /// Brak playlisty `source` → [`Error::NotFound`].
    pub fn duplicate_playlist(
        &mut self,
        source: PlaylistId,
        name: &str,
    ) -> Result<(PlaylistId, DuplicateReport)> {
        self.duplicate_playlist_with(source, name, &[])
    }

    /// Jak [`Store::duplicate_playlist`], a w tej samej transakcji na koniec kopii trafiają
    /// jeszcze `extra` w podanej kolejności: [`FileRef`] z pozycją – kopia pozycji (z
    /// dowolnej playlisty) z nazwą, pauzami, znacznikami i opisami części, jak „Wyślij do
    /// playlisty”; bez pozycji – samo nagranie bez modyfikacji. Pliku, którego pozycji albo
    /// nagrania już nie ma, nie dodaje (nie jest to błąd całej kopii) –
    /// [`DuplicateReport::files_not_added`].
    pub fn duplicate_playlist_with(
        &mut self,
        source: PlaylistId,
        name: &str,
        extra: &[FileRef],
    ) -> Result<(PlaylistId, DuplicateReport)> {
        let tx = self.conn_mut().transaction()?;
        let copied = copy_playlist(&tx, source, name, extra)?;
        tx.commit()?;
        Ok(copied)
    }
}

fn copy_playlist(
    tx: &Transaction<'_>,
    source: PlaylistId,
    name: &str,
    extra: &[FileRef],
) -> Result<(PlaylistId, DuplicateReport)> {
    let exists: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM playlist WHERE id = ?1)",
        [source.0],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(Error::NotFound {
            what: "playlista",
            id: source.0,
        });
    }
    let target = insert_playlist(tx, name)?;
    let now = now_ms();
    let mut report = DuplicateReport {
        items: copy_items(tx, source, target, now)?,
        ..DuplicateReport::default()
    };
    for file in extra {
        if add_extra(tx, target, *file, now)? {
            report.files_added += 1;
        } else {
            report.files_not_added += 1;
        }
    }

    // Robocza linia szczegółowa (z `start_at`, czyli znacznikiem Start).
    report.line_parts = tx.execute(
        "INSERT INTO detail_item (playlist_id, list_id, position, media_sha256, media_ext,
             media_name, start_frame, end_frame, gap_after_ms, start_at, created_at)
         SELECT ?2, NULL, position, media_sha256, media_ext, media_name, start_frame,
             end_frame, gap_after_ms, start_at, ?3
         FROM detail_item WHERE playlist_id = ?1 AND list_id IS NULL
         ORDER BY position, id",
        params![source.0, target.0, now],
    )?;

    // Zapisane listy w kolejności, każda z własnymi częściami.
    let lists: Vec<(i64, String, i64)> = {
        let mut st = tx.prepare(
            "SELECT id, name, position FROM detail_list WHERE playlist_id = ?1
             ORDER BY position, id",
        )?;
        let rows = st.query_map([source.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (list, list_name, position) in &lists {
        tx.execute(
            "INSERT INTO detail_list (playlist_id, name, position, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![target.0, list_name, position, now],
        )?;
        let new_list = tx.last_insert_rowid();
        report.list_parts += tx.execute(
            "INSERT INTO detail_item (playlist_id, list_id, position, media_sha256, media_ext,
                 media_name, start_frame, end_frame, gap_after_ms, start_at, created_at)
             SELECT ?2, ?3, position, media_sha256, media_ext, media_name, start_frame,
                 end_frame, gap_after_ms, start_at, ?4
             FROM detail_item WHERE list_id = ?1
             ORDER BY position, id",
            params![list, target.0, new_list, now],
        )?;
    }
    report.lists = lists.len();

    let missing: i64 = tx.query_row(
        "SELECT COUNT(*) FROM detail_item d WHERE d.playlist_id = ?1
         AND NOT EXISTS (SELECT 1 FROM media m WHERE m.sha256 = d.media_sha256)",
        [target.0],
        |r| r.get(0),
    )?;
    report.missing_recordings = usize::try_from(missing).unwrap_or(0);
    Ok((target, report))
}

/// Pozycje z modyfikacjami; zwraca liczbę pozycji.
fn copy_items(
    tx: &Transaction<'_>,
    source: PlaylistId,
    target: PlaylistId,
    now: i64,
) -> Result<usize> {
    let items: Vec<(i64, i64, i64, Option<String>)> = {
        let mut st = tx.prepare(
            "SELECT id, media_id, position, title FROM playlist_item WHERE playlist_id = ?1
             ORDER BY position, id",
        )?;
        let rows = st.query_map([source.0], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (old, media, position, title) in &items {
        let new = insert_item(tx, target, *media, *position, title.as_deref(), now)?;
        copy_modifications(tx, ItemId(*old), new)?;
    }
    Ok(items.len())
}

/// Dodatkowy plik na końcu kopii; `false`, gdy jego pozycji albo nagrania już nie ma.
fn add_extra(tx: &Transaction<'_>, target: PlaylistId, file: FileRef, now: i64) -> Result<bool> {
    let position: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_item WHERE playlist_id = ?1",
        [target.0],
        |r| r.get(0),
    )?;
    let media_exists = |id: i64| -> Result<bool> {
        Ok(tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM media WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?)
    };
    match file.item {
        Some(item) => {
            let row: Option<(i64, Option<String>)> = tx
                .query_row(
                    "SELECT media_id, title FROM playlist_item WHERE id = ?1",
                    [item.0],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((media, title)) = row else {
                return Ok(false);
            };
            let new = insert_item(tx, target, media, position, title.as_deref(), now)?;
            copy_modifications(tx, item, new)?;
        }
        None => {
            if !media_exists(file.media.0)? {
                return Ok(false);
            }
            insert_item(tx, target, file.media.0, position, None, now)?;
        }
    }
    Ok(true)
}

fn insert_item(
    tx: &Transaction<'_>,
    target: PlaylistId,
    media: i64,
    position: i64,
    title: Option<&str>,
    now: i64,
) -> Result<ItemId> {
    tx.execute(
        "INSERT INTO playlist_item (playlist_id, media_id, position, title, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![target.0, media, position, title, now],
    )?;
    Ok(ItemId(tx.last_insert_rowid()))
}

/// Zmiany pauz, znaczniki i opisy części pozycji `old` → pozycja `new`.
fn copy_modifications(tx: &Transaction<'_>, old: ItemId, new: ItemId) -> Result<()> {
    let ids = [old.0, new.0];
    tx.execute(
        "INSERT INTO segment_override (item_id, at_frame, action, length_ms)
         SELECT ?2, at_frame, action, length_ms FROM segment_override WHERE item_id = ?1",
        ids,
    )?;
    tx.execute(
        "INSERT INTO marker (item_id, at_frame, label, color)
         SELECT ?2, at_frame, label, color FROM marker WHERE item_id = ?1
         ORDER BY at_frame, id",
        ids,
    )?;
    tx.execute(
        "INSERT INTO part_note (item_id, at_frame, text)
         SELECT ?2, at_frame, text FROM part_note WHERE item_id = ?1",
        ids,
    )?;
    Ok(())
}
