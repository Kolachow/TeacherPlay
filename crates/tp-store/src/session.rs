//! Pełne przywracanie stanu sesji (PLAN.md §3.3 „Pełne przywracanie stanu”).
//!
//! Stan widoku ([`SessionState`]) jest zapisywany w tabeli `session_state` jako kilka
//! niezależnych sekcji JSON (klucz → wartość). Uszkodzenie jednej sekcji nie niszczy
//! pozostałych: przy odczycie zła sekcja dostaje wartości domyślne i trafia do
//! [`RestoreIssue`]. Brakujące pola (zapis starszej wersji) dostają wartości domyślne,
//! nieznane pola (zapis nowszej wersji) są pomijane.
//!
//! Zapis: [`SessionAutosave`] zapisuje stan najpóźniej [`AUTOSAVE_DELAY`] po pierwszej
//! niezapisanej zmianie oraz przy zamknięciu ([`SessionAutosave::flush_on_exit`]). Po awarii
//! programu traci się więc najwyżej ok. 1 s zmian, a [`RestoredSession::previous_run_crashed`]
//! mówi, że poprzednie uruchomienie nie zamknęło się poprawnie.
//!
//! Stan nie zmienia playlist – wskazuje tylko na istniejące wiersze. Przy odczycie
//! [`Store::load_session`] sprawdza, czy playlisty, pozycje i nagrania nadal istnieją, oraz
//! poprawia pozycje czasowe wykraczające poza długość nagrania.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rusqlite::{params, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tp_core::{SilenceParams, Threshold};

use crate::db::Store;
use crate::error::Result;
use crate::library::MediaId;
use crate::model::{ItemId, PlaylistId};

/// Wersja formatu zapisu stanu (klucz [`KEY_FORMAT`]). Zwiększać, gdy zmienia się znaczenie
/// istniejących pól; dodanie pola z wartością domyślną nie wymaga zmiany wersji.
pub const SESSION_FORMAT_VERSION: u32 = 1;

/// Opóźnienie zapisu po zmianie (PLAN.md §3.3: „przy każdej zmianie z opóźnieniem 1 s”).
pub const AUTOSAVE_DELAY: Duration = Duration::from_secs(1);

/// Zakres tempa (PLAN.md §2, decyzja 4).
pub const TEMPO_MIN: f32 = 0.25;
pub const TEMPO_MAX: f32 = 2.0;
pub const TEMPO_STEP: f32 = 0.25;

/// Najmniejszy sensowny rozmiar okna; mniejszy zapis jest pomijany (okno domyślne).
pub const MIN_WINDOW_WIDTH: u32 = 320;
pub const MIN_WINDOW_HEIGHT: u32 = 240;

/// Najdłuższy tekst w polach [`UiState`] (dłuższy = uszkodzony zapis).
const MAX_UI_TEXT: usize = 64;

/// Najwięcej akcji i skrótów na akcję w [`UiState::remote_keys`] (więcej = uszkodzony zapis).
const MAX_REMOTE_ACTIONS: usize = 64;
const MAX_REMOTE_KEYS: usize = 8;

const KEY_FORMAT: &str = "format";
const KEY_CLEAN_EXIT: &str = "clean_exit";
const KEY_UI: &str = "ui";
const KEY_WINDOW: &str = "window";
const KEY_PLAYLIST: &str = "playlist";
const KEY_FILES: &str = "files";
const KEY_PLAYBACK: &str = "playback";
const KEY_WAVEFORM: &str = "waveform";
const KEY_DETAIL: &str = "detail";
const KEY_SILENCE: &str = "silence";
const KEY_SELECTION: &str = "selection";

/// Najwięcej zaznaczonych elementów widma w zapisie (więcej = uszkodzony zapis).
const MAX_SELECTION: usize = 100_000;

// ---------------------------------------------------------------------------------------------
// Typy stanu
// ---------------------------------------------------------------------------------------------

/// Cały zapamiętany stan widoku.
///
/// Czasy są w milisekundach **czasu źródła** (oryginalnego nagrania), nie harmonogramu –
/// dzięki temu przetrwają zmianę pauz i progu ciszy. Odtwarzacz: `Player::source_position`
/// przy zapisie, `Player::seek_source` przy przywracaniu (odtwarzanie wstrzymane).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    pub ui: UiState,
    /// `None` = rozmiar i położenie domyślne.
    pub window: Option<WindowGeometry>,
    /// Playlista otwarta w panelu playlisty.
    pub open_playlist: Option<PlaylistId>,
    pub files: FilesState,
    pub playback: PlaybackState,
    pub waveform: WaveformView,
    /// Fragment w linii szczegółowej w modelu 1.0 (`None` = linia pusta). Od 1.1 zawartość
    /// linii jest w bazie per playlista ([`Store::detail_line`]); migracja 3 przenosi zapis
    /// 1.0 do [`Store::legacy_detail`]. Pole zostaje dla zgodności UI do jego przebudowy.
    pub detail: Option<DetailFragment>,
    pub silence: SilenceState,
    /// Zaznaczenie na widmie zaznaczonego pliku (od 1.1): ms czasu źródła wewnątrz każdego
    /// zaznaczonego odcinka (część albo pauza), rosnąco. Jak [`DetailFragment`] – kotwica
    /// czasu, a nie numer odcinka, więc przetrwa zmianę progu ciszy i pauz. Puste = brak.
    /// Zapis w osobnym kluczu `"selection"` (brak klucza, np. w bazie z 1.0 = puste).
    pub selection: Vec<u64>,
}

/// Ustawienia wyglądu. Wartości są identyfikatorami ustalanymi przez UI (np. `"classic"`,
/// `"dark"`, `"pl"`); `None` = wartość domyślna UI. Nieznaną wartość UI ma zastąpić domyślną.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    pub layout: Option<String>,
    pub theme: Option<String>,
    pub mode: Option<String>,
    pub language: Option<String>,
    /// Czas przewijania ±N s (PLAN.md §3.3): `"schedule"` albo `"original"`.
    pub jump_base: Option<String>,
    /// Klawisze pilota zmienione w ustawieniach: identyfikator akcji → skróty (np.
    /// `"Shift+F5"`). Pusta mapa = przypisania domyślne. Znaczenie nadaje UI.
    pub remote_keys: BTreeMap<String, Vec<String>>,
}

/// Rozmiar i położenie okna w stanie niezmaksymalizowanym (piksele ekranu Windows, jak
/// w `GetWindowPlacement`). Sprawdzenie, czy okno mieści się na którymś z monitorów,
/// należy do UI (tp-store nie zna monitorów).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

/// Plik w lewym panelu albo zaznaczony plik: nagranie i (opcjonalnie) pozycja playlisty,
/// której modyfikacje są pokazywane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileRef {
    pub media: MediaId,
    #[serde(default)]
    pub item: Option<ItemId>,
}

impl FileRef {
    pub fn media(media: MediaId) -> Self {
        Self { media, item: None }
    }

    pub fn item(media: MediaId, item: ItemId) -> Self {
        Self {
            media,
            item: Some(item),
        }
    }
}

/// Lewy panel: lista plików i zaznaczony plik (może pochodzić też z otwartej playlisty).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesState {
    pub panel: Vec<FileRef>,
    pub selected: Option<FileRef>,
}

/// Odtwarzanie zaznaczonego pliku. Po starcie odtwarzanie jest zawsze wstrzymane.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackState {
    /// Pozycja w czasie źródła, ms.
    pub position_ms: u64,
    /// Tempo 0,25–2,0, krok 0,25.
    pub tempo: f32,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            position_ms: 0,
            tempo: 1.0,
        }
    }
}

/// Przybliżenie i przewinięcie widma.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaveformView {
    /// Początek widocznego zakresu, ms czasu źródła.
    pub start_ms: u64,
    /// Szerokość widocznego zakresu w ms; 0 = całe nagranie (bez przybliżenia).
    pub visible_ms: u64,
}

/// Fragment w linii szczegółowej, zakotwiczony w czasie (ms czasu źródła wewnątrz
/// fragmentu, np. środek), a nie numerem odcinka – numer zmienia się po zmianie progu.
/// UI znajduje fragment przez `Segmentation::segment_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetailFragment {
    pub at_ms: u64,
}

/// Próg ciszy (globalny suwak + minimalna długość ciszy, PLAN.md §2 decyzja 2).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SilenceState {
    pub threshold: ThresholdState,
    pub min_silence_ms: u32,
}

/// Kopia [`tp_core::Threshold`] z serializacją.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ThresholdState {
    Absolute { db: f32 },
    Relative { offset_db: f32, floor_db: f32 },
}

impl Default for SilenceState {
    fn default() -> Self {
        Self::from_params(&SilenceParams::default())
    }
}

impl Default for ThresholdState {
    fn default() -> Self {
        Threshold::default().into()
    }
}

impl From<Threshold> for ThresholdState {
    fn from(t: Threshold) -> Self {
        match t {
            Threshold::Absolute { db } => Self::Absolute { db },
            Threshold::Relative {
                offset_db,
                floor_db,
            } => Self::Relative {
                offset_db,
                floor_db,
            },
        }
    }
}

impl From<ThresholdState> for Threshold {
    fn from(t: ThresholdState) -> Self {
        match t {
            ThresholdState::Absolute { db } => Self::Absolute { db },
            ThresholdState::Relative {
                offset_db,
                floor_db,
            } => Self::Relative {
                offset_db,
                floor_db,
            },
        }
    }
}

impl SilenceState {
    pub fn from_params(p: &SilenceParams) -> Self {
        Self {
            threshold: p.threshold.into(),
            min_silence_ms: secs_to_ms(p.min_silence_secs),
        }
    }

    /// Parametry detekcji: zapamiętany próg i minimalna długość ciszy, reszta z `base`.
    pub fn apply_to(&self, base: SilenceParams) -> SilenceParams {
        SilenceParams {
            threshold: self.threshold.into(),
            min_silence_secs: f64::from(self.min_silence_ms) / 1000.0,
            ..base
        }
    }
}

fn secs_to_ms(secs: f64) -> u32 {
    if secs.is_finite() && secs > 0.0 {
        (secs * 1000.0).round().min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

// ---------------------------------------------------------------------------------------------
// Problemy przy odczycie
// ---------------------------------------------------------------------------------------------

/// Co zostało poprawione przy odczycie stanu. Stan po poprawkach jest zawsze poprawny;
/// lista służy do logu i ewentualnego komunikatu w UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreIssue {
    /// Sekcja nie dała się odczytać (uszkodzony JSON) – użyto wartości domyślnych.
    CorruptSection { key: String },
    /// Zapis pochodzi z nowszej wersji programu – odczytano tylko znane pola.
    NewerFormat { found: u32 },
    /// Wersja formatu nieczytelna – stan odczytano jak bieżący format.
    UnknownFormat { value: String },
    /// Otwarta playlista już nie istnieje.
    PlaylistMissing(PlaylistId),
    /// Plik z lewego panelu wskazuje usunięte nagranie lub pozycję – usunięty z listy.
    FileMissing(FileRef),
    /// Pozycja playlisty wskazuje inne nagranie niż zapis – przyjęto nagranie pozycji.
    FileMediaMismatch { stored: FileRef, actual: MediaId },
    /// Zaznaczony plik nie istnieje – brak zaznaczenia, pozycja i widok od początku.
    SelectionMissing(FileRef),
    /// Pozycja odtwarzania poza nagraniem – od początku.
    PositionOutOfRange { position_ms: u64, duration_ms: u64 },
    /// Przewinięcie widma poza nagraniem – widok od początku.
    WaveformOutOfRange,
    /// Fragment linii szczegółowej poza nagraniem – linia pusta.
    DetailOutOfRange,
    /// Wartość spoza dozwolonego zakresu (np. tempo, próg) – poprawiona.
    InvalidValue { field: &'static str },
}

/// Wynik [`Store::load_session`].
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredSession {
    pub state: SessionState,
    /// Brak jakiegokolwiek zapisu – pierwsze uruchomienie (stan domyślny).
    pub first_run: bool,
    /// Poprzednie uruchomienie nie zakończyło się [`Store::save_session_on_exit`]
    /// (awaria, zabicie procesu, wyłączenie prądu). Stan pochodzi z ostatniego autozapisu.
    pub previous_run_crashed: bool,
    pub issues: Vec<RestoreIssue>,
}

// ---------------------------------------------------------------------------------------------
// Poprawianie wartości (bez bazy)
// ---------------------------------------------------------------------------------------------

impl SessionState {
    /// Poprawia wartości spoza zakresów (bez sprawdzania bazy). Zwraca listę poprawek.
    pub fn normalize(&mut self) -> Vec<RestoreIssue> {
        let mut issues = Vec::new();
        let mut bad = |field| issues.push(RestoreIssue::InvalidValue { field });

        for (field, value) in [
            ("ui.layout", &mut self.ui.layout),
            ("ui.theme", &mut self.ui.theme),
            ("ui.mode", &mut self.ui.mode),
            ("ui.language", &mut self.ui.language),
            ("ui.jump_base", &mut self.ui.jump_base),
        ] {
            if let Some(text) = value {
                let trimmed = text.trim();
                if trimmed.is_empty() || trimmed.len() > MAX_UI_TEXT {
                    *value = None;
                    bad(field);
                } else if trimmed.len() != text.len() {
                    *text = trimmed.to_owned();
                }
            }
        }

        let keys = &self.ui.remote_keys;
        let keys_ok = keys.len() <= MAX_REMOTE_ACTIONS
            && keys.iter().all(|(action, list)| {
                !action.is_empty()
                    && action.len() <= MAX_UI_TEXT
                    && list.len() <= MAX_REMOTE_KEYS
                    && list.iter().all(|k| !k.is_empty() && k.len() <= MAX_UI_TEXT)
            });
        if !keys_ok {
            self.ui.remote_keys.clear();
            bad("ui.remote_keys");
        }

        if let Some(w) = self.window {
            if w.width < MIN_WINDOW_WIDTH || w.height < MIN_WINDOW_HEIGHT {
                self.window = None;
                bad("window");
            }
        }

        let tempo = normalize_tempo(self.playback.tempo);
        if tempo != self.playback.tempo {
            self.playback.tempo = tempo;
            bad("playback.tempo");
        }

        let default = SilenceState::default();
        let threshold_ok = match &mut self.silence.threshold {
            ThresholdState::Absolute { db } => clamp_db(db, -120.0, 0.0),
            ThresholdState::Relative {
                offset_db,
                floor_db,
            } => clamp_db(offset_db, -90.0, 0.0) & clamp_db(floor_db, -120.0, 0.0),
        };
        if !threshold_ok {
            // Liczba nieskończona/NaN nie ma sensownej wartości – próg domyślny.
            self.silence.threshold = default.threshold;
            bad("silence.threshold");
        }
        if self.silence.min_silence_ms > 60_000 {
            self.silence.min_silence_ms = default.min_silence_ms;
            bad("silence.min_silence_ms");
        }

        // Ta sama pozycja dwa razy na liście = jedna.
        let mut seen = std::collections::HashSet::new();
        let before = self.files.panel.len();
        self.files.panel.retain(|f| seen.insert(*f));
        if self.files.panel.len() != before {
            bad("files.panel");
        }

        // Zaznaczenie: rosnąco, bez powtórzeń, w rozsądnym rozmiarze.
        let sorted = self.selection.windows(2).all(|w| w[0] < w[1]);
        if !sorted || self.selection.len() > MAX_SELECTION {
            self.selection.sort_unstable();
            self.selection.dedup();
            self.selection.truncate(MAX_SELECTION);
            bad("selection");
        }

        issues
    }

    /// Zerowanie stanu związanego z zaznaczonym plikiem (tempo zostaje – jest globalne).
    fn reset_file_view(&mut self) {
        self.playback.position_ms = 0;
        self.waveform = WaveformView::default();
        self.detail = None;
        self.selection.clear();
    }
}

/// Tempo w zakresie 0,25–2,0 zaokrąglone do kroku 0,25; NaN/nieskończoność → 1,0.
pub fn normalize_tempo(tempo: f32) -> f32 {
    if !tempo.is_finite() {
        return 1.0;
    }
    let stepped = (tempo / TEMPO_STEP).round() * TEMPO_STEP;
    stepped.clamp(TEMPO_MIN, TEMPO_MAX)
}

/// Przycina wartość do zakresu; `false`, gdy liczba nie jest skończona.
fn clamp_db(value: &mut f32, min: f32, max: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    *value = value.clamp(min, max);
    true
}

// ---------------------------------------------------------------------------------------------
// Zapis i odczyt
// ---------------------------------------------------------------------------------------------

impl Store {
    /// Odczytuje zapamiętany stan i dopasowuje go do bazy: usuwa odwołania do usuniętych
    /// playlist, pozycji i nagrań, poprawia czasy poza długością nagrania i wartości spoza
    /// zakresów. Nigdy nie zwraca błędu z powodu treści zapisu (tylko błąd SQLite).
    pub fn load_session(&self) -> Result<RestoredSession> {
        let rows: Vec<(String, String)> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT key, value FROM session_state")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            rows
        };
        let get = |key: &str| rows.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());

        let mut issues = Vec::new();
        let first_run = rows.is_empty();
        let previous_run_crashed = !first_run && get(KEY_CLEAN_EXIT) != Some("1");

        if let Some(format) = get(KEY_FORMAT) {
            match format.trim().parse::<u32>() {
                Ok(v) if v > SESSION_FORMAT_VERSION => {
                    issues.push(RestoreIssue::NewerFormat { found: v })
                }
                // Starsze wersje: tu w przyszłości przekształcenia sekcji (`upgrade`).
                Ok(_) => {}
                Err(_) => issues.push(RestoreIssue::UnknownFormat {
                    value: format.to_owned(),
                }),
            }
        }

        let mut state = SessionState {
            ui: section(get(KEY_UI), KEY_UI, &mut issues),
            window: section(get(KEY_WINDOW), KEY_WINDOW, &mut issues),
            open_playlist: section(get(KEY_PLAYLIST), KEY_PLAYLIST, &mut issues),
            files: section(get(KEY_FILES), KEY_FILES, &mut issues),
            playback: section(get(KEY_PLAYBACK), KEY_PLAYBACK, &mut issues),
            waveform: section(get(KEY_WAVEFORM), KEY_WAVEFORM, &mut issues),
            detail: section(get(KEY_DETAIL), KEY_DETAIL, &mut issues),
            silence: section(get(KEY_SILENCE), KEY_SILENCE, &mut issues),
            selection: section(get(KEY_SELECTION), KEY_SELECTION, &mut issues),
        };
        issues.extend(state.normalize());
        issues.extend(self.reconcile_session(&mut state)?);

        Ok(RestoredSession {
            state,
            first_run,
            previous_run_crashed,
            issues,
        })
    }

    /// Dopasowuje stan do zawartości bazy (patrz [`Store::load_session`]). Przydatne także
    /// w trakcie pracy, np. po usunięciu playlisty.
    pub fn reconcile_session(&self, state: &mut SessionState) -> Result<Vec<RestoreIssue>> {
        let mut issues = Vec::new();

        if let Some(pl) = state.open_playlist {
            if !self.playlist_exists(pl)? {
                state.open_playlist = None;
                issues.push(RestoreIssue::PlaylistMissing(pl));
            }
        }

        let mut panel = Vec::with_capacity(state.files.panel.len());
        for file in std::mem::take(&mut state.files.panel) {
            match self.resolve_file(file, &mut issues)? {
                Some(f) if !panel.contains(&f) => panel.push(f),
                Some(_) => {}
                None => issues.push(RestoreIssue::FileMissing(file)),
            }
        }
        state.files.panel = panel;

        let Some(selected) = state.files.selected else {
            state.reset_file_view();
            return Ok(issues);
        };
        let Some(selected) = self.resolve_file(selected, &mut issues)? else {
            state.files.selected = None;
            state.reset_file_view();
            issues.push(RestoreIssue::SelectionMissing(selected));
            return Ok(issues);
        };
        state.files.selected = Some(selected);

        // Długość nagrania jest znana dopiero po analizie (`set_media_info`); bez niej
        // pozycji nie da się sprawdzić – UI przytnie ją po wczytaniu pliku.
        let duration_ms = self
            .media(selected.media)?
            .and_then(|m| m.info)
            .map(|i| i.duration_ms);
        if let Some(duration_ms) = duration_ms {
            if state.playback.position_ms >= duration_ms && state.playback.position_ms > 0 {
                issues.push(RestoreIssue::PositionOutOfRange {
                    position_ms: state.playback.position_ms,
                    duration_ms,
                });
                state.playback.position_ms = 0;
            }
            let w = &mut state.waveform;
            if w.start_ms >= duration_ms && w.start_ms > 0 {
                *w = WaveformView::default();
                issues.push(RestoreIssue::WaveformOutOfRange);
            } else if w.visible_ms > duration_ms {
                // Szerszy widok niż nagranie = całe nagranie.
                *w = WaveformView::default();
            }
            if state.detail.is_some_and(|d| d.at_ms >= duration_ms) {
                state.detail = None;
                issues.push(RestoreIssue::DetailOutOfRange);
            }
            // Zaznaczenie poza nagraniem – pomijane (reszta zostaje).
            state.selection.retain(|&ms| ms < duration_ms);
        }
        Ok(issues)
    }

    /// Zapisuje stan (wszystkie sekcje w jednej transakcji – zapis jest cały albo wcale).
    /// Nie zmienia znacznika poprawnego zamknięcia.
    pub fn save_session(&mut self, state: &SessionState) -> Result<()> {
        self.write_session(state, None)
    }

    /// Zapis przy zamknięciu programu: stan + znacznik poprawnego zamknięcia.
    pub fn save_session_on_exit(&mut self, state: &SessionState) -> Result<()> {
        self.write_session(state, Some(true))
    }

    /// Oznacza początek pracy programu (znacznik poprawnego zamknięcia = nie). Wołać po
    /// [`Store::load_session`]; do najbliższego [`Store::save_session_on_exit`] każde
    /// kolejne uruchomienie zobaczy `previous_run_crashed`.
    pub fn mark_session_running(&mut self) -> Result<()> {
        set_key(self.conn(), KEY_CLEAN_EXIT, "0")?;
        Ok(())
    }

    /// Usuwa zapamiętany stan (następne uruchomienie jak pierwsze).
    pub fn clear_session(&mut self) -> Result<()> {
        self.conn().execute("DELETE FROM session_state", [])?;
        Ok(())
    }

    fn write_session(&mut self, state: &SessionState, clean_exit: Option<bool>) -> Result<()> {
        let mut state = state.clone();
        // NaN zapisany jako JSON `null` uszkodziłby całą sekcję przy odczycie.
        state.normalize();
        let sections = [
            (KEY_UI, to_json(&state.ui)?),
            (KEY_WINDOW, to_json(&state.window)?),
            (KEY_PLAYLIST, to_json(&state.open_playlist)?),
            (KEY_FILES, to_json(&state.files)?),
            (KEY_PLAYBACK, to_json(&state.playback)?),
            (KEY_WAVEFORM, to_json(&state.waveform)?),
            (KEY_DETAIL, to_json(&state.detail)?),
            (KEY_SILENCE, to_json(&state.silence)?),
            (KEY_SELECTION, to_json(&state.selection)?),
        ];
        let tx = self.conn_mut().transaction()?;
        set_key(&tx, KEY_FORMAT, &SESSION_FORMAT_VERSION.to_string())?;
        for (key, value) in &sections {
            set_key(&tx, key, value)?;
        }
        match clean_exit {
            Some(clean) => set_key(&tx, KEY_CLEAN_EXIT, if clean { "1" } else { "0" })?,
            // Zapis bez znacznika (np. starsza baza) = program pracuje.
            None => {
                tx.execute(
                    "INSERT OR IGNORE INTO session_state (key, value) VALUES (?1, '0')",
                    [KEY_CLEAN_EXIT],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn playlist_exists(&self, pl: PlaylistId) -> Result<bool> {
        Ok(self
            .conn()
            .query_row("SELECT 1 FROM playlist WHERE id = ?1", [pl.0], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Sprawdza odwołanie do pliku: `None`, gdy nagranie lub pozycja nie istnieje.
    fn resolve_file(
        &self,
        file: FileRef,
        issues: &mut Vec<RestoreIssue>,
    ) -> Result<Option<FileRef>> {
        if let Some(item) = file.item {
            let media: Option<i64> = self
                .conn()
                .query_row(
                    "SELECT media_id FROM playlist_item WHERE id = ?1",
                    [item.0],
                    |r| r.get(0),
                )
                .optional()?;
            return Ok(media.map(|m| {
                let actual = MediaId(m);
                if actual != file.media {
                    issues.push(RestoreIssue::FileMediaMismatch {
                        stored: file,
                        actual,
                    });
                }
                FileRef::item(actual, item)
            }));
        }
        Ok(self.media(file.media)?.map(|_| file))
    }
}

/// Odczyt sekcji: brak = domyślna, uszkodzona = domyślna + problem.
fn section<T: DeserializeOwned + Default>(
    raw: Option<&str>,
    key: &str,
    issues: &mut Vec<RestoreIssue>,
) -> T {
    let Some(raw) = raw else {
        return T::default();
    };
    serde_json::from_str(raw).unwrap_or_else(|_| {
        issues.push(RestoreIssue::CorruptSection {
            key: key.to_owned(),
        });
        T::default()
    })
}

fn to_json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| crate::Error::InvalidData(e.to_string()))
}

fn set_key(conn: &rusqlite::Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO session_state (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Autozapis
// ---------------------------------------------------------------------------------------------

/// Autozapis stanu: UI woła [`SessionAutosave::tick`] co klatkę z bieżącym stanem.
/// Zapis następuje [`AUTOSAVE_DELAY`] po **pierwszej** niezapisanej zmianie (a nie po
/// ostatniej), więc przy ciągłych zmianach (np. pozycja w trakcie odtwarzania) stan trafia
/// do bazy co ok. 1 s. Przy zamknięciu – [`SessionAutosave::flush_on_exit`].
#[derive(Clone, Debug)]
pub struct SessionAutosave {
    delay: Duration,
    saved: SessionState,
    dirty_since: Option<Instant>,
}

impl SessionAutosave {
    /// `saved` = stan zgodny z bazą (zwykle `RestoredSession::state`).
    pub fn new(saved: SessionState) -> Self {
        Self::with_delay(saved, AUTOSAVE_DELAY)
    }

    pub fn with_delay(saved: SessionState, delay: Duration) -> Self {
        Self {
            delay,
            saved,
            dirty_since: None,
        }
    }

    /// Czy są niezapisane zmiany.
    pub fn is_dirty(&self) -> bool {
        self.dirty_since.is_some()
    }

    /// Kiedy nastąpi zapis (dla `request_repaint_after` w UI); `None` = nic do zapisania.
    pub fn deadline(&self) -> Option<Instant> {
        self.dirty_since.map(|t| t + self.delay)
    }

    /// Zgłasza bieżący stan; uruchamia odliczanie przy pierwszej różnicy.
    pub fn observe(&mut self, state: &SessionState, now: Instant) {
        if *state == self.saved {
            self.dirty_since = None;
        } else if self.dirty_since.is_none() {
            self.dirty_since = Some(now);
        }
    }

    /// [`observe`](Self::observe) + zapis, jeśli minęło opóźnienie. `Ok(true)` = zapisano.
    /// Po błędzie zapisu zmiany zostają niezapisane i następne wywołanie próbuje ponownie.
    pub fn tick(&mut self, store: &mut Store, state: &SessionState, now: Instant) -> Result<bool> {
        self.observe(state, now);
        match self.deadline() {
            Some(deadline) if now >= deadline => {
                store.save_session(state)?;
                self.mark_saved(state);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Zapis przy zamknięciu programu (zawsze, z znacznikiem poprawnego zamknięcia).
    pub fn flush_on_exit(&mut self, store: &mut Store, state: &SessionState) -> Result<()> {
        store.save_session_on_exit(state)?;
        self.mark_saved(state);
        Ok(())
    }

    fn mark_saved(&mut self, state: &SessionState) {
        self.saved.clone_from(state);
        self.dirty_since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempo_przycinane_i_zaokraglane() {
        assert_eq!(normalize_tempo(1.0), 1.0);
        assert_eq!(normalize_tempo(0.8), 0.75);
        assert_eq!(normalize_tempo(0.1), 0.25);
        assert_eq!(normalize_tempo(5.0), 2.0);
        assert_eq!(normalize_tempo(f32::NAN), 1.0);
        assert_eq!(normalize_tempo(f32::NEG_INFINITY), 1.0);
    }

    #[test]
    fn normalize_klawisze_pilota() {
        let mut s = SessionState::default();
        s.ui.remote_keys
            .insert("skip_pause".into(), vec!["PageDown".into(), "B".into()]);
        s.ui.jump_base = Some(" original ".into());
        assert!(s.normalize().is_empty());
        assert_eq!(s.ui.jump_base.as_deref(), Some("original"));
        assert_eq!(s.ui.remote_keys.len(), 1);
        // Uszkodzony zapis (za długi skrót) – przypisania domyślne.
        s.ui.remote_keys
            .insert("undo".into(), vec!["x".repeat(MAX_UI_TEXT + 1)]);
        assert_eq!(
            s.normalize(),
            vec![RestoreIssue::InvalidValue {
                field: "ui.remote_keys"
            }]
        );
        assert!(s.ui.remote_keys.is_empty());
    }

    #[test]
    fn normalize_poprawia_wartosci() {
        let mut s = SessionState {
            ui: UiState {
                theme: Some("  dark ".into()),
                language: Some("   ".into()),
                ..Default::default()
            },
            window: Some(WindowGeometry {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
                maximized: false,
            }),
            playback: PlaybackState {
                position_ms: 5,
                tempo: 9.0,
            },
            silence: SilenceState {
                threshold: ThresholdState::Relative {
                    offset_db: f32::NAN,
                    floor_db: -60.0,
                },
                min_silence_ms: 1_000_000,
            },
            ..Default::default()
        };
        let issues = s.normalize();
        assert_eq!(s.ui.theme.as_deref(), Some("dark"));
        assert_eq!(s.ui.language, None);
        assert_eq!(s.window, None);
        assert_eq!(s.playback.tempo, 2.0);
        assert_eq!(s.silence, SilenceState::default());
        assert_eq!(issues.len(), 5, "{issues:?}");
        // Poprawny stan nie zgłasza niczego.
        assert!(s.normalize().is_empty());
    }

    #[test]
    fn silence_state_zgodny_z_tp_core() {
        let p = SilenceParams::default();
        let s = SilenceState::from_params(&p);
        assert_eq!(s.min_silence_ms, 500);
        assert_eq!(s.apply_to(SilenceParams::default()), p);
        let abs = SilenceState {
            threshold: ThresholdState::Absolute { db: -42.0 },
            min_silence_ms: 300,
        };
        let applied = abs.apply_to(p);
        assert_eq!(applied.threshold, Threshold::Absolute { db: -42.0 });
        assert!((applied.min_silence_secs - 0.3).abs() < 1e-9);
    }

    #[test]
    fn format_json_sekcji_jest_stabilny() {
        // Format zapisany w bazie – zmiana nazw pól wymaga podniesienia wersji formatu.
        let t = ThresholdState::Relative {
            offset_db: -30.0,
            floor_db: -60.0,
        };
        assert_eq!(
            serde_json::to_string(&t).unwrap(),
            r#"{"kind":"relative","offset_db":-30.0,"floor_db":-60.0}"#
        );
        let f = FileRef::item(MediaId(3), ItemId(7));
        assert_eq!(
            serde_json::to_string(&f).unwrap(),
            r#"{"media":3,"item":7}"#
        );
    }

    #[test]
    fn autozapis_po_opoznieniu_od_pierwszej_zmiany() {
        let t0 = Instant::now();
        let mut a = SessionAutosave::new(SessionState::default());
        let mut s = SessionState::default();
        a.observe(&s, t0);
        assert!(!a.is_dirty());
        s.playback.position_ms = 100;
        a.observe(&s, t0);
        assert_eq!(a.deadline(), Some(t0 + AUTOSAVE_DELAY));
        // Kolejne zmiany nie przesuwają terminu.
        s.playback.position_ms = 200;
        a.observe(&s, t0 + Duration::from_millis(900));
        assert_eq!(a.deadline(), Some(t0 + AUTOSAVE_DELAY));
        // Powrót do zapisanego stanu = nic do zapisania.
        a.observe(&SessionState::default(), t0 + Duration::from_millis(950));
        assert!(!a.is_dirty());
    }
}
