//! Schemat bazy i migracje.
//!
//! Wersja schematu jest trzymana w `PRAGMA user_version`. Migracja `n` (indeks `n - 1` w
//! [`MIGRATIONS`]) przenosi bazę z wersji `n - 1` do `n`. Migracji już wydanych nie wolno
//! zmieniać – każda zmiana schematu to nowy wpis na końcu listy.
//!
//! Konwencje:
//! - tabele `STRICT`, klucze `INTEGER PRIMARY KEY`, klucze obce z `ON DELETE CASCADE`
//!   (oprócz `playlist_item.media_id` – nagrania w użyciu nie da się usunąć),
//! - czasy jako milisekundy uniksowe (`*_at`), położenie w nagraniu jako ramka źródła
//!   (`at_frame`, ta sama oś co `tp_core::Segment`),
//! - kolejność w listach w kolumnie `position` (rosnąco, bez wymogu ciągłości).

use tp_core::{PauseAction, PauseOverride};

use crate::error::{Error, Result};

/// Migracje w kolejności; wersja schematu = liczba zastosowanych migracji.
pub const MIGRATIONS: &[&str] = &[MIGRATION_1, MIGRATION_2, MIGRATION_3, MIGRATION_4];

/// Najnowsza wersja schematu znana tej wersji programu.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

/// Wersja 1: biblioteka, playlisty z kopią modyfikacji, historia, ustawienia, stan sesji.
const MIGRATION_1: &str = r#"
-- Nagrania w bibliotece. Plik: library\<sha256>.<ext>, cache: cache\<sha256>.peaks.
-- duration_ms/sample_rate/channels uzupełnia program po analizie pliku (NULL = jeszcze nie).
CREATE TABLE media (
    id            INTEGER PRIMARY KEY,
    sha256        TEXT    NOT NULL UNIQUE CHECK (length(sha256) = 64),
    ext           TEXT    NOT NULL CHECK (ext IN ('mp3','wav','ogg','flac','m4a','aac','wma')),
    original_name TEXT    NOT NULL,
    size_bytes    INTEGER NOT NULL CHECK (size_bytes >= 0),
    duration_ms   INTEGER CHECK (duration_ms >= 0),
    sample_rate   INTEGER CHECK (sample_rate > 0),
    channels      INTEGER CHECK (channels > 0),
    added_at      INTEGER NOT NULL
) STRICT;

CREATE TABLE playlist (
    id         INTEGER PRIMARY KEY,
    name       TEXT    NOT NULL,
    position   INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

-- Pozycja playlisty. Każda pozycja ma własną kopię modyfikacji (segment_override, marker),
-- więc to samo nagranie w dwóch playlistach może mieć różne pauzy i znaczniki.
CREATE TABLE playlist_item (
    id          INTEGER PRIMARY KEY,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    media_id    INTEGER NOT NULL REFERENCES media(id) ON DELETE RESTRICT,
    position    INTEGER NOT NULL DEFAULT 0,
    title       TEXT,                       -- własna nazwa; NULL = media.original_name
    created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX playlist_item_by_playlist ON playlist_item(playlist_id, position);
CREATE INDEX playlist_item_by_media ON playlist_item(media_id);

-- Zmiana pauzy (tp_core::PauseOverride). Kotwica to ramka źródła wewnątrz pauzy, a nie numer
-- odcinka, bo numery zmieniają się po zmianie progu ciszy.
-- action = 'skip' (length_ms NULL) albo 'length' (length_ms = nowa długość pauzy).
CREATE TABLE segment_override (
    id        INTEGER PRIMARY KEY,
    item_id   INTEGER NOT NULL REFERENCES playlist_item(id) ON DELETE CASCADE,
    at_frame  INTEGER NOT NULL CHECK (at_frame >= 0),
    action    TEXT    NOT NULL CHECK (action IN ('skip','length')),
    length_ms INTEGER,
    CHECK ((action = 'skip' AND length_ms IS NULL)
        OR (action = 'length' AND length_ms IS NOT NULL AND length_ms BETWEEN 0 AND 4294967295)),
    UNIQUE (item_id, at_frame)
) STRICT;

-- Znacznik: punkt w nagraniu + krótki opis, opcjonalny kolor 0xRRGGBB.
CREATE TABLE marker (
    id       INTEGER PRIMARY KEY,
    item_id  INTEGER NOT NULL REFERENCES playlist_item(id) ON DELETE CASCADE,
    at_frame INTEGER NOT NULL CHECK (at_frame >= 0),
    label    TEXT    NOT NULL DEFAULT '',
    color    INTEGER CHECK (color BETWEEN 0 AND 16777215)
) STRICT;
CREATE INDEX marker_by_item ON marker(item_id, at_frame);

-- Historia undo/redo per playlista (limit 200 kroków pilnuje kod komend).
-- seq rośnie w obrębie playlisty; undone = 1 dla kroków cofniętych (stos redo).
-- payload: zserializowana komenda (format ustala moduł komend, np. JSON).
CREATE TABLE undo_log (
    id          INTEGER PRIMARY KEY,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    seq         INTEGER NOT NULL,
    undone      INTEGER NOT NULL DEFAULT 0 CHECK (undone IN (0, 1)),
    label       TEXT    NOT NULL,
    payload     TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    UNIQUE (playlist_id, seq)
) STRICT;

-- Ustawienia programu: klucz -> wartość (tekst, np. JSON).
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- Stan sesji do pełnego przywrócenia po starcie: klucz -> wartość (tekst, np. JSON).
CREATE TABLE session_state (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
"#;

/// Wersja 2: `playlist_item` i `marker` z `AUTOINCREMENT`.
///
/// Cofanie usunięcia pozycji lub znacznika wstawia wiersz z powrotem pod tym samym `id`
/// (kolejne kroki historii odwołują się do niego). Bez `AUTOINCREMENT` SQLite nadaje nowym
/// wierszom `max(id) + 1`, więc identyfikator usuniętego wiersza mógłby zostać zajęty przez
/// zmianę w innej playliście (historie są niezależne) i cofnięcie by się nie udało.
///
/// Przebudowa tabel według procedury SQLite („12 kroków”): [`crate::db::migrate`] wyłącza na
/// czas migracji klucze obce i przed zatwierdzeniem sprawdza `PRAGMA foreign_key_check`.
/// Kolejność ma znaczenie: najpierw `playlist_item` (rodzic), potem `marker`.
const MIGRATION_2: &str = r#"
CREATE TABLE playlist_item_v2 (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    media_id    INTEGER NOT NULL REFERENCES media(id) ON DELETE RESTRICT,
    position    INTEGER NOT NULL DEFAULT 0,
    title       TEXT,                       -- własna nazwa; NULL = media.original_name
    created_at  INTEGER NOT NULL
) STRICT;
INSERT INTO playlist_item_v2 (id, playlist_id, media_id, position, title, created_at)
    SELECT id, playlist_id, media_id, position, title, created_at FROM playlist_item;
DROP TABLE playlist_item;
ALTER TABLE playlist_item_v2 RENAME TO playlist_item;
CREATE INDEX playlist_item_by_playlist ON playlist_item(playlist_id, position);
CREATE INDEX playlist_item_by_media ON playlist_item(media_id);

CREATE TABLE marker_v2 (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id  INTEGER NOT NULL REFERENCES playlist_item(id) ON DELETE CASCADE,
    at_frame INTEGER NOT NULL CHECK (at_frame >= 0),
    label    TEXT    NOT NULL DEFAULT '',
    color    INTEGER CHECK (color BETWEEN 0 AND 16777215)
) STRICT;
INSERT INTO marker_v2 (id, item_id, at_frame, label, color)
    SELECT id, item_id, at_frame, label, color FROM marker;
DROP TABLE marker;
ALTER TABLE marker_v2 RENAME TO marker;
CREATE INDEX marker_by_item ON marker(item_id, at_frame);

-- Historia: szybkie wyszukiwanie wierzchołka stosu cofania/ponawiania.
CREATE INDEX undo_log_by_state ON undo_log(playlist_id, undone, seq);
"#;

/// Wersja 3 (program 1.1): linia szczegółowa jako sekwencja części z różnych nagrań
/// i zapisane listy fragmentów.
///
/// - `detail_list` – zapisana (nazwana) lista fragmentów playlisty; kolejność w `position`.
/// - `detail_item` – część linii: `list_id IS NULL` = robocza linia szczegółowa playlisty,
///   inaczej część zapisanej listy (kopia, niezależna od roboczej linii). Nagranie wskazane
///   hashem treści (bez klucza obcego do `media`), więc usunięcie nagrania z biblioteki nie
///   usuwa części – UI pokazuje „brak nagrania”, a ponowny import pliku o tej treści ją
///   przywraca. `media_ext` i `media_name` to kopia opisu nagrania z chwili dodania (eksport
///   i nazwa przy braku nagrania). Zakres `[start_frame, end_frame)` w ramkach źródła (jak
///   `at_frame`). `start_at` – znacznik startu PLAY (ramka w zakresie części), najwyżej
///   jeden na linię (indeks częściowy; `list_id` ≥ 1, więc 0 oznacza roboczą linię).
///   `AUTOINCREMENT` z tego samego powodu co w migracji 2.
/// - Stan sesji 1.0 „fragment w linii szczegółowej” (`session_state.detail`, jeden fragment
///   zakotwiczony w ms zaznaczonego pliku) jest przenoszony do klucza `legacy_detail` razem
///   z kopią sekcji `files` i `playlist`. Granic fragmentu nie da się wyznaczyć bez detekcji
///   ciszy, więc pozycję tworzy program po wczytaniu nagrania
///   ([`crate::Store::adopt_legacy_detail`]). Teksty są tylko sklejane (bez funkcji JSON),
///   więc uszkodzony zapis sesji nie zatrzyma migracji.
const MIGRATION_3: &str = r#"
CREATE TABLE detail_list (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    name        TEXT    NOT NULL CHECK (length(name) > 0),
    position    INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX detail_list_by_playlist ON detail_list(playlist_id, position);

CREATE TABLE detail_item (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id  INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    list_id      INTEGER REFERENCES detail_list(id) ON DELETE CASCADE,
    position     INTEGER NOT NULL DEFAULT 0,
    media_sha256 TEXT    NOT NULL CHECK (length(media_sha256) = 64),
    media_ext    TEXT    NOT NULL CHECK (media_ext IN ('mp3','wav','ogg','flac','m4a','aac','wma')),
    media_name   TEXT    NOT NULL DEFAULT '',
    start_frame  INTEGER NOT NULL CHECK (start_frame >= 0),
    end_frame    INTEGER NOT NULL CHECK (end_frame > start_frame),
    gap_after_ms INTEGER NOT NULL CHECK (gap_after_ms BETWEEN 0 AND 600000),
    start_at     INTEGER CHECK (start_at IS NULL OR (start_at >= start_frame AND start_at < end_frame)),
    created_at   INTEGER NOT NULL
) STRICT;
CREATE INDEX detail_item_by_line ON detail_item(playlist_id, list_id, position);
CREATE INDEX detail_item_by_list ON detail_item(list_id);
CREATE INDEX detail_item_by_media ON detail_item(media_sha256);
CREATE UNIQUE INDEX detail_item_start ON detail_item(playlist_id, COALESCE(list_id, 0))
    WHERE start_at IS NOT NULL;

INSERT OR REPLACE INTO session_state (key, value)
    SELECT 'legacy_detail',
           '{"detail":' || d.value
           || ',"files":' || COALESCE((SELECT value FROM session_state WHERE key = 'files'), 'null')
           || ',"playlist":' || COALESCE((SELECT value FROM session_state WHERE key = 'playlist'), 'null')
           || '}'
    FROM session_state d
    WHERE d.key = 'detail' AND trim(d.value) <> 'null';
DELETE FROM session_state WHERE key = 'detail';
"#;

/// Wersja 4 (program 1.1): opisy części nagrania (`tp_core::PartNote`, PLAN.md §13 uwaga 5).
///
/// - `part_note` – opis części pozycji playlisty, jak `segment_override`: kotwica to ramka
///   źródła (środek części w chwili opisania), a nie numer części, bo numery zmieniają się po
///   zmianie progu ciszy. Należy do pozycji (playlista + nagranie), więc znika kaskadowo razem
///   z pozycją i playlistą, a cofnięcie usunięcia pozycji przywraca opisy (kopia w historii).
/// - Tekst po `tp_core::normalize_part_note` (1–200 znaków, bez znaków sterujących).
/// - Tylko nowa tabela: dane schematu 3 i 1.0 (schemat 2) zostają bez zmian.
const MIGRATION_4: &str = r#"
CREATE TABLE part_note (
    id       INTEGER PRIMARY KEY,
    item_id  INTEGER NOT NULL REFERENCES playlist_item(id) ON DELETE CASCADE,
    at_frame INTEGER NOT NULL CHECK (at_frame >= 0),
    text     TEXT    NOT NULL CHECK (length(text) BETWEEN 1 AND 200),
    UNIQUE (item_id, at_frame)
) STRICT;
"#;

/// Wartość kolumny `segment_override.action` dla pominięcia pauzy.
pub const ACTION_SKIP: &str = "skip";
/// Wartość kolumny `segment_override.action` dla zmienionej długości pauzy.
pub const ACTION_LENGTH: &str = "length";

/// Zamienia [`PauseAction`] na kolumny `(action, length_ms)` tabeli `segment_override`.
pub fn pause_action_to_columns(action: PauseAction) -> (&'static str, Option<i64>) {
    match action {
        PauseAction::Skip => (ACTION_SKIP, None),
        PauseAction::Length { ms } => (ACTION_LENGTH, Some(i64::from(ms))),
    }
}

/// Odczytuje [`PauseAction`] z kolumn `(action, length_ms)` tabeli `segment_override`.
pub fn pause_action_from_columns(action: &str, length_ms: Option<i64>) -> Result<PauseAction> {
    match (action, length_ms) {
        (ACTION_SKIP, None) => Ok(PauseAction::Skip),
        (ACTION_LENGTH, Some(ms)) => u32::try_from(ms)
            .map(|ms| PauseAction::Length { ms })
            .map_err(|_| Error::InvalidData(format!("length_ms poza zakresem: {ms}"))),
        _ => Err(Error::InvalidData(format!(
            "segment_override: action={action:?}, length_ms={length_ms:?}"
        ))),
    }
}

/// Kolumny `(at_frame, action, length_ms)` wiersza `segment_override` dla [`PauseOverride`].
pub fn pause_override_to_columns(o: &PauseOverride) -> Result<(i64, &'static str, Option<i64>)> {
    let at = i64::try_from(o.at).map_err(|_| Error::InvalidData("at_frame > i64::MAX".into()))?;
    let (action, len) = pause_action_to_columns(o.action);
    Ok((at, action, len))
}

/// [`PauseOverride`] z kolumn `(at_frame, action, length_ms)`.
pub fn pause_override_from_columns(
    at_frame: i64,
    action: &str,
    length_ms: Option<i64>,
) -> Result<PauseOverride> {
    let at = u64::try_from(at_frame)
        .map_err(|_| Error::InvalidData(format!("ujemne at_frame: {at_frame}")))?;
    Ok(PauseOverride {
        at,
        action: pause_action_from_columns(action, length_ms)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn konwersja_akcji_w_obie_strony() {
        for a in [
            PauseAction::Skip,
            PauseAction::Length { ms: 0 },
            PauseAction::Length { ms: 2500 },
            PauseAction::Length { ms: u32::MAX },
        ] {
            let (act, len) = pause_action_to_columns(a);
            assert_eq!(pause_action_from_columns(act, len).unwrap(), a);
        }
    }

    #[test]
    fn bledne_kolumny_akcji() {
        assert!(pause_action_from_columns("skip", Some(1)).is_err());
        assert!(pause_action_from_columns("length", None).is_err());
        assert!(pause_action_from_columns("length", Some(-1)).is_err());
        assert!(pause_action_from_columns("inne", None).is_err());
        assert!(pause_override_from_columns(-5, "skip", None).is_err());
    }
}
