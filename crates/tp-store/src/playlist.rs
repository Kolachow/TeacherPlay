//! Playlisty: tworzenie, lista, usuwanie, kolejność oraz „Wyślij do playlisty”.
//!
//! Zawartość playlisty (pozycje, pauzy, znaczniki, nazwa) zmienia się wyłącznie przez
//! [`Store::execute`] – metody stąd, które to robią ([`Store::send_to_playlist`],
//! [`Store::add_media_to_playlist`], [`Store::rename_playlist`]), tylko budują komendę.
//! Tworzenie, usuwanie i kolejność playlist nie są cofane (usunięcie kasuje też historię
//! playlisty – UI prosi o potwierdzenie).
//!
//! Model lewego panelu (`session::FileRef { media, item }`): plik z modyfikacjami to pozycja
//! playlisty (`item = Some`), plik bez modyfikacji to samo nagranie (`item = None`). Pierwsza
//! zmiana pauzy lub znacznika na pliku bez pozycji wymaga najpierw dodania go do playlisty
//! ([`Store::add_media_to_playlist`]); wtedy UI podmienia `FileRef` na pozycję.

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::command::{Command, CommandKind, Edit};
use crate::db::{now_ms, Store};
use crate::error::{Error, Result};
use crate::history::Outcome;
use crate::library::MediaId;
use crate::model::{ItemId, PlaylistId};

/// Najdłuższa nazwa playlisty (w znakach).
pub const MAX_PLAYLIST_NAME_CHARS: usize = 200;

/// Wiersz tabeli `playlist` z liczbą pozycji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaylistRecord {
    pub id: PlaylistId,
    pub name: String,
    /// Miejsce na liście playlist (rosnąco).
    pub position: i64,
    pub item_count: usize,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Wiersz tabeli `playlist_item`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemRecord {
    pub id: ItemId,
    pub playlist: PlaylistId,
    pub media: MediaId,
    pub position: i64,
    /// Własna nazwa pozycji; `None` = nazwa pliku nagrania.
    pub title: Option<String>,
    pub created_at: i64,
}

/// Przycina i sprawdza nazwę playlisty: niepusta, do [`MAX_PLAYLIST_NAME_CHARS`] znaków,
/// bez znaków sterujących.
pub fn normalize_playlist_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_PLAYLIST_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(Error::InvalidName);
    }
    Ok(name.to_owned())
}

const PLAYLIST_SELECT: &str = "SELECT p.id, p.name, p.position, p.created_at, p.updated_at,
        (SELECT COUNT(*) FROM playlist_item i WHERE i.playlist_id = p.id) FROM playlist p";

fn playlist_from_row(r: &Row<'_>) -> rusqlite::Result<PlaylistRecord> {
    let count: i64 = r.get(5)?;
    Ok(PlaylistRecord {
        id: PlaylistId(r.get(0)?),
        name: r.get(1)?,
        position: r.get(2)?,
        item_count: usize::try_from(count).unwrap_or(0),
        created_at: r.get(3)?,
        updated_at: r.get(4)?,
    })
}

fn item_from_row(r: &Row<'_>) -> rusqlite::Result<ItemRecord> {
    Ok(ItemRecord {
        id: ItemId(r.get(0)?),
        playlist: PlaylistId(r.get(1)?),
        media: MediaId(r.get(2)?),
        position: r.get(3)?,
        title: r.get(4)?,
        created_at: r.get(5)?,
    })
}

const ITEM_SELECT: &str =
    "SELECT id, playlist_id, media_id, position, title, created_at FROM playlist_item";

/// Wstawia pustą playlistę na końcu listy (też w transakcji importu `.tpplaylist`).
pub(crate) fn insert_playlist(conn: &Connection, name: &str) -> Result<PlaylistId> {
    let name = normalize_playlist_name(name)?;
    let now = now_ms();
    conn.execute(
        "INSERT INTO playlist (name, position, created_at, updated_at)
         VALUES (?1, (SELECT COALESCE(MAX(position) + 1, 0) FROM playlist), ?2, ?2)",
        params![name, now],
    )?;
    Ok(PlaylistId(conn.last_insert_rowid()))
}

impl Store {
    /// Tworzy pustą playlistę na końcu listy playlist.
    pub fn create_playlist(&self, name: &str) -> Result<PlaylistId> {
        insert_playlist(self.conn(), name)
    }

    /// Wszystkie playlisty w kolejności z panelu.
    pub fn playlists(&self) -> Result<Vec<PlaylistRecord>> {
        let mut st = self
            .conn()
            .prepare(&format!("{PLAYLIST_SELECT} ORDER BY p.position, p.id"))?;
        let rows = st.query_map([], playlist_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn playlist(&self, id: PlaylistId) -> Result<Option<PlaylistRecord>> {
        Ok(self
            .conn()
            .query_row(
                &format!("{PLAYLIST_SELECT} WHERE p.id = ?1"),
                [id.0],
                playlist_from_row,
            )
            .optional()?)
    }

    /// Usuwa playlistę razem z pozycjami, ich modyfikacjami i historią (nie jest cofane).
    /// Nagrania zostają w bibliotece. Zwraca `false`, gdy playlisty nie było.
    pub fn delete_playlist(&self, id: PlaylistId) -> Result<bool> {
        let n = self
            .conn()
            .execute("DELETE FROM playlist WHERE id = ?1", [id.0])?;
        Ok(n > 0)
    }

    /// Przenosi playlistę na miejsce `index` na liście playlist (numeracja od 0 od nowa).
    pub fn move_playlist(&mut self, id: PlaylistId, index: usize) -> Result<()> {
        let tx = self.conn_mut().transaction()?;
        let mut order: Vec<i64> = {
            let mut st = tx.prepare("SELECT id FROM playlist ORDER BY position, id")?;
            let rows = st.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let from = order
            .iter()
            .position(|p| *p == id.0)
            .ok_or(Error::NotFound {
                what: "playlista",
                id: id.0,
            })?;
        order.remove(from);
        order.insert(index.min(order.len()), id.0);
        for (pos, pid) in order.iter().enumerate() {
            tx.execute(
                "UPDATE playlist SET position = ?2 WHERE id = ?1 AND position <> ?2",
                params![pid, pos as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Pozycje playlisty w kolejności odtwarzania.
    pub fn items(&self, playlist: PlaylistId) -> Result<Vec<ItemRecord>> {
        let mut st = self.conn().prepare(&format!(
            "{ITEM_SELECT} WHERE playlist_id = ?1 ORDER BY position, id"
        ))?;
        let rows = st.query_map([playlist.0], item_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn item(&self, id: ItemId) -> Result<Option<ItemRecord>> {
        Ok(self
            .conn()
            .query_row(
                &format!("{ITEM_SELECT} WHERE id = ?1"),
                [id.0],
                item_from_row,
            )
            .optional()?)
    }

    /// Zmienia nazwę playlisty jako komendę z historii (cofnięcie przywraca starą nazwę).
    pub fn rename_playlist(&mut self, playlist: PlaylistId, name: &str) -> Result<Outcome> {
        let name = normalize_playlist_name(name)?;
        self.execute(
            playlist,
            Command::new(CommandKind::PlaylistRename, Edit::RenamePlaylist { name }),
        )
    }

    /// „Wyślij do playlisty…”: kopiuje pozycję (z dowolnej playlisty) z jej pauzami i
    /// znacznikami na koniec playlisty docelowej. Kopia ma własne modyfikacje – późniejsze
    /// zmiany w jednej z playlist nie wpływają na drugą. Krok trafia do historii playlisty
    /// docelowej; `Outcome::created_items[0]` to nowa pozycja.
    pub fn send_to_playlist(&mut self, source: ItemId, target: PlaylistId) -> Result<Outcome> {
        self.execute(target, Command::send_to_playlist(source))
    }

    /// Dodaje nagranie bez modyfikacji na koniec playlisty (np. plik z lewego panelu).
    pub fn add_media_to_playlist(&mut self, target: PlaylistId, media: MediaId) -> Result<Outcome> {
        if self.media(media)?.is_none() {
            return Err(Error::MediaNotFound);
        }
        self.execute(
            target,
            Command::new(
                CommandKind::ItemAdd,
                Edit::AddItem {
                    media,
                    title: None,
                    index: None,
                    overrides: Vec::new(),
                    markers: Vec::new(),
                },
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nazwy_playlist() {
        assert_eq!(
            normalize_playlist_name("  Tydzień 1 ").unwrap(),
            "Tydzień 1"
        );
        assert!(normalize_playlist_name("   ").is_err());
        assert!(normalize_playlist_name("a\nb").is_err());
        assert!(normalize_playlist_name(&"x".repeat(MAX_PLAYLIST_NAME_CHARS)).is_ok());
        assert!(normalize_playlist_name(&"x".repeat(MAX_PLAYLIST_NAME_CHARS + 1)).is_err());
        // Limit liczony w znakach, nie bajtach.
        assert!(normalize_playlist_name(&"ą".repeat(MAX_PLAYLIST_NAME_CHARS)).is_ok());
    }
}
