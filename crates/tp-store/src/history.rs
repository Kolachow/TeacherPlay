//! Historia cofania i ponawiania per playlista (PLAN.md §3.3 „Undo/Redo”).
//!
//! Historia jest w tabeli `undo_log`, więc przetrwa restart programu. Każda playlista ma
//! własny stos: wpisy z `undone = 0` to kroki do cofnięcia (wierzchołek = największe `seq`),
//! wpisy z `undone = 1` – kroki do ponowienia (najbliższy = najmniejsze `seq`).
//!
//! Gwarancje:
//! - komenda, jej zapis w historii, wyczyszczenie stosu ponawiania i przycięcie do limitu
//!   dzieją się w jednej transakcji – błąd w dowolnej edycji (także w środku komendy
//!   złożonej) nie zmienia niczego, ani danych, ani historii;
//! - komenda bez skutku (np. ustawienie tej samej długości pauzy) nie trafia do historii
//!   i nie czyści stosu ponawiania;
//! - cofnięcie/ponowienie sprawdza, że dane są w stanie zapisanym w historii; gdy nie są,
//!   zwraca [`Error::HistoryMismatch`] i niczego nie zmienia.
//!
//! Wszystkie zmiany zawartości playlisty (pauzy, znaczniki, pozycje, nazwy, linia
//! szczegółowa i zapisane listy fragmentów) muszą iść przez
//! [`Store::execute`] – zapis z pominięciem komend rozspójnia historię tej playlisty.
//! Usunięcie playlisty usuwa (kaskadowo) jej historię i samo nie jest cofane.

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use tp_core::DetailItemId;

use crate::command::{decode_changes, encode_changes, Affected, Command, CommandKind, Run};
use crate::db::{now_ms, Store};
use crate::detail::DetailListId;
use crate::error::{Error, Result};
use crate::library::MediaId;
use crate::model::{ItemId, MarkerId, PlaylistId};

/// Domyślny limit kroków cofania na playlistę.
pub const HISTORY_LIMIT: usize = 200;

/// Wynik wykonania, cofnięcia albo ponowienia komendy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub kind: CommandKind,
    /// `false`, gdy komenda nic nie zmieniła i nie została zapisana w historii.
    pub recorded: bool,
    /// Co trzeba przeładować w UI (harmonogram pozycji, lista pozycji, nazwa playlisty).
    pub affected: Affected,
    /// Znaczniki utworzone przez komendę (w kolejności edycji); puste przy undo/redo.
    pub created_markers: Vec<MarkerId>,
    /// Pozycje utworzone przez komendę (w kolejności edycji); puste przy undo/redo.
    pub created_items: Vec<ItemId>,
    /// Nowe części roboczej linii szczegółowej (w kolejności edycji); puste przy undo/redo.
    pub created_detail_items: Vec<DetailItemId>,
    /// Nowe zapisane listy fragmentów; puste przy undo/redo.
    pub created_detail_lists: Vec<DetailListId>,
}

/// Stan przycisków ↶ ↷ dla playlisty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistoryStatus {
    /// Rodzaj komendy, którą cofnie Ctrl+Z (podpowiedź przycisku ↶).
    pub undo: Option<CommandKind>,
    /// Rodzaj komendy, którą ponowi Ctrl+Y (podpowiedź przycisku ↷).
    pub redo: Option<CommandKind>,
    pub undo_steps: usize,
    pub redo_steps: usize,
}

impl HistoryStatus {
    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    pub fn can_redo(&self) -> bool {
        self.redo.is_some()
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Undo,
    Redo,
}

impl Store {
    /// Wykonuje komendę w playliście i zapisuje ją jako jeden krok historii.
    ///
    /// Czyści stos ponawiania i przycina historię do [`Store::history_limit`]. Gdy którakolwiek
    /// edycja się nie uda, cała komenda jest wycofana, a historia pozostaje bez zmian.
    pub fn execute(&mut self, playlist: PlaylistId, command: Command) -> Result<Outcome> {
        let limit = self.history_limit;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_playlist(&tx, playlist)?;

        let mut run = Run::default();
        for edit in &command.edits {
            edit.run(&tx, playlist, &mut run)?;
        }
        let mut affected = Affected::default();
        for c in &run.changes {
            c.record(&mut affected);
        }
        let recorded = !run.changes.is_empty();
        if recorded {
            let payload = encode_changes(&run.changes)?;
            tx.execute(
                "DELETE FROM undo_log WHERE playlist_id = ?1 AND undone = 1",
                [playlist.0],
            )?;
            tx.execute(
                "INSERT INTO undo_log (playlist_id, seq, undone, label, payload, created_at)
                 VALUES (?1,
                         (SELECT COALESCE(MAX(seq), 0) + 1 FROM undo_log WHERE playlist_id = ?1),
                         0, ?2, ?3, ?4)",
                params![playlist.0, command.kind.as_str(), payload, now_ms()],
            )?;
            trim(&tx, playlist, limit)?;
            touch_playlist(&tx, playlist)?;
        }
        tx.commit()?;
        Ok(Outcome {
            kind: command.kind,
            recorded,
            affected,
            created_markers: run.created_markers,
            created_items: run.created_items,
            created_detail_items: run.created_detail_items,
            created_detail_lists: run.created_detail_lists,
        })
    }

    /// Cofa ostatnią komendę playlisty. `None`, gdy nie ma czego cofać.
    pub fn undo(&mut self, playlist: PlaylistId) -> Result<Option<Outcome>> {
        self.step(playlist, Direction::Undo)
    }

    /// Ponawia ostatnio cofniętą komendę playlisty. `None`, gdy nie ma czego ponawiać.
    pub fn redo(&mut self, playlist: PlaylistId) -> Result<Option<Outcome>> {
        self.step(playlist, Direction::Redo)
    }

    fn step(&mut self, playlist: PlaylistId, dir: Direction) -> Result<Option<Outcome>> {
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sql = match dir {
            Direction::Undo => {
                "SELECT id, label, payload FROM undo_log
                 WHERE playlist_id = ?1 AND undone = 0 ORDER BY seq DESC LIMIT 1"
            }
            Direction::Redo => {
                "SELECT id, label, payload FROM undo_log
                 WHERE playlist_id = ?1 AND undone = 1 ORDER BY seq ASC LIMIT 1"
            }
        };
        let row: Option<(i64, String, String)> = tx
            .query_row(sql, [playlist.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((id, label, payload)) = row else {
            return Ok(None);
        };
        let kind = parse_kind(&label)?;
        let changes = decode_changes(&payload)?;
        let mut affected = Affected::default();
        match dir {
            Direction::Undo => {
                for c in changes.iter().rev() {
                    c.inverse().apply(&tx)?;
                    c.record(&mut affected);
                }
            }
            Direction::Redo => {
                for c in &changes {
                    c.apply(&tx)?;
                    c.record(&mut affected);
                }
            }
        }
        let undone = matches!(dir, Direction::Undo);
        tx.execute(
            "UPDATE undo_log SET undone = ?2 WHERE id = ?1",
            params![id, undone],
        )?;
        touch_playlist(&tx, playlist)?;
        tx.commit()?;
        Ok(Some(Outcome {
            kind,
            recorded: true,
            affected,
            created_markers: Vec::new(),
            created_items: Vec::new(),
            created_detail_items: Vec::new(),
            created_detail_lists: Vec::new(),
        }))
    }

    /// Stan historii playlisty (podpowiedzi i aktywność przycisków ↶ ↷).
    pub fn history_status(&self, playlist: PlaylistId) -> Result<HistoryStatus> {
        let conn = self.conn();
        let top = |sql: &str| -> Result<Option<CommandKind>> {
            conn.query_row(sql, [playlist.0], |r| r.get::<_, String>(0))
                .optional()?
                .map(|l| parse_kind(&l))
                .transpose()
        };
        let count = |undone: bool| -> Result<usize> {
            let n: i64 = conn.query_row(
                "SELECT COUNT(*) FROM undo_log WHERE playlist_id = ?1 AND undone = ?2",
                params![playlist.0, undone],
                |r| r.get(0),
            )?;
            Ok(usize::try_from(n).unwrap_or(0))
        };
        Ok(HistoryStatus {
            undo: top(
                "SELECT label FROM undo_log WHERE playlist_id = ?1 AND undone = 0
                 ORDER BY seq DESC LIMIT 1",
            )?,
            redo: top(
                "SELECT label FROM undo_log WHERE playlist_id = ?1 AND undone = 1
                 ORDER BY seq ASC LIMIT 1",
            )?,
            undo_steps: count(false)?,
            redo_steps: count(true)?,
        })
    }

    /// Usuwa całą historię playlisty (dane bez zmian).
    pub fn clear_history(&mut self, playlist: PlaylistId) -> Result<()> {
        self.conn()
            .execute("DELETE FROM undo_log WHERE playlist_id = ?1", [playlist.0])?;
        Ok(())
    }

    /// Limit kroków cofania na playlistę (domyślnie [`HISTORY_LIMIT`]).
    pub fn history_limit(&self) -> usize {
        self.history_limit
    }

    /// Zmienia limit; nadmiarowe najstarsze kroki są usuwane przy następnej komendzie
    /// danej playlisty. `0` wyłącza zapisywanie historii.
    pub fn set_history_limit(&mut self, limit: usize) {
        self.history_limit = limit;
    }

    /// Czy któryś krok historii (dowolnej playlisty) może wstawić z powrotem pozycję
    /// z tym nagraniem. Usunięcie takiego nagrania z biblioteki sprawi, że cofnięcie tego
    /// kroku się nie uda ([`Error::Sqlite`] – klucz obcy), więc UI powinno wtedy ostrzec
    /// albo wyczyścić historię.
    pub fn history_references_media(&self, media: MediaId) -> Result<bool> {
        let mut st = self.conn().prepare("SELECT payload FROM undo_log")?;
        let mut rows = st.query([])?;
        while let Some(row) = rows.next()? {
            let payload: String = row.get(0)?;
            if decode_changes(&payload)?
                .iter()
                .any(|c| c.media() == Some(media))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn parse_kind(label: &str) -> Result<CommandKind> {
    CommandKind::parse(label)
        .ok_or_else(|| Error::InvalidData(format!("nieznany rodzaj komendy: {label:?}")))
}

fn ensure_playlist(conn: &Connection, playlist: PlaylistId) -> Result<()> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM playlist WHERE id = ?1)",
        [playlist.0],
        |r| r.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(Error::NotFound {
            what: "playlista",
            id: playlist.0,
        })
    }
}

/// Zostawia `limit` najnowszych kroków cofania.
fn trim(conn: &Connection, playlist: PlaylistId, limit: usize) -> Result<()> {
    let offset = i64::try_from(limit).unwrap_or(i64::MAX);
    conn.execute(
        "DELETE FROM undo_log WHERE playlist_id = ?1 AND seq <= (
             SELECT seq FROM undo_log WHERE playlist_id = ?1
             ORDER BY seq DESC LIMIT 1 OFFSET ?2)",
        params![playlist.0, offset],
    )?;
    Ok(())
}

fn touch_playlist(conn: &Connection, playlist: PlaylistId) -> Result<()> {
    conn.execute(
        "UPDATE playlist SET updated_at = ?2 WHERE id = ?1",
        params![playlist.0, now_ms()],
    )?;
    Ok(())
}
