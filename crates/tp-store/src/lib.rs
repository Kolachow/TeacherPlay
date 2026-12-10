//! tp-store: dane programu (PLAN.md §3.3 „Biblioteka i dane”).
//!
//! - [`paths`]: układ katalogu danych (`%APPDATA%\TeacherPlay` albo katalog testowy).
//! - [`db`]: otwieranie bazy SQLite (WAL), migracje schematu, kopie przed migracją.
//! - [`schema`]: migracje SQL i konwersje typów z tp-core na kolumny.
//! - [`library`]: biblioteka plików audio kopiowanych pod nazwą `<sha256>.<ext>`.
//! - [`model`]: identyfikatory playlist, pozycji i znaczników; odczyt pauz i znaczników.
//! - [`command`]: komendy zmieniające playlistę (pojedyncze i złożone).
//! - [`detail`]: linia szczegółowa (sekwencja części z różnych nagrań) i zapisane listy
//!   fragmentów playlisty.
//! - [`duplicate`]: „Zapisz jako…” – kopia playlisty w jednej transakcji.
//! - [`history`]: cofanie/ponawianie per playlista, zapisane w bazie.
//! - [`playlist`]: playlisty, pozycje, „Wyślij do playlisty”.
//! - [`exchange`]: import i eksport plików `.tpplaylist`.
//! - [`session`]: zapamiętany stan widoku (przywracanie po restarcie i po awarii).
//! - [`settings`]: ustawienia programu (klucz → tekst).
//! - [`snapshot`]: kopie bazy przed aktualizacją i migracją, przywracanie po powrocie
//!   do poprzedniej wersji.

pub mod command;
pub mod db;
pub mod detail;
pub mod duplicate;
pub mod error;
pub mod exchange;
pub mod history;
pub mod library;
pub mod model;
pub mod paths;
pub mod playlist;
pub mod schema;
pub mod session;
pub mod settings;
pub mod snapshot;

pub use command::{Affected, Command, CommandKind, Edit, NewDetailPart};
pub use exchange::{
    ExportMode, ExportReport, ImportLimits, ImportReport, ImportWarning, MissingRecording,
    FILE_EXTENSION as PLAYLIST_FILE_EXTENSION, FORMAT_VERSION as PLAYLIST_FORMAT_VERSION,
};
pub use history::{HistoryStatus, Outcome, HISTORY_LIMIT};
pub use model::{ItemId, Marker, MarkerId, NewMarker, PlaylistId};

pub use db::{AppOpenOptions, MigrationOutcome, Opened, Store};
pub use detail::{
    next_detail_list_number, normalize_detail_list_name, DetailEntry, DetailListId,
    DetailListRecord, LegacyDetail, RecordingState, MAX_DETAIL_LISTS, MAX_DETAIL_LIST_NAME_CHARS,
};
pub use duplicate::DuplicateReport;
pub use error::{Error, Result};
pub use library::{
    hash_file, AudioKind, ImportOutcome, MediaHistory, MediaId, MediaInfo, MediaRecord,
};
pub use paths::DataDir;
pub use playlist::{ItemRecord, PlaylistRecord, MAX_PLAYLIST_NAME_CHARS};
pub use schema::SCHEMA_VERSION;
pub use session::{
    DetailFragment, FileRef, FilesState, PlaybackState, RestoreIssue, RestoredSession,
    SessionAutosave, SessionState, SilenceState, ThresholdState, UiState, WaveformView,
    WindowGeometry, AUTOSAVE_DELAY, SESSION_FORMAT_VERSION,
};
pub use snapshot::{RestoreReport, SnapshotInfo, SnapshotReason};
