//! Główne okno: widmo z pauzami, odtwarzanie z kursorem, edycja pauz przez `store.execute`.
//!
//! Pasek sterowania, skróty i pilot: moduł `controls` (jedna tabela akcji). Linia
//! szczegółowa (widgety): moduł `detail`; zaznaczenie, odtwarzanie linii i „Zapisane
//! fragmenty” w oknie: `app::detail_ops`. Panele plików i playlist oraz menu: `panels`.
//! Auto-podział na części (podgląd i jedna komenda): moduł `autosplit`. Trzy układy
//! (Klasyczny, Studio, Lekcja): plan w `layouts`, rysowanie w `app::views` – przełączenie
//! zmienia tylko widok, stan okna zostaje.
//!
//! Model paneli: lewy panel to `session.files.panel`. Gdy otwarta jest playlista
//! (`session.open_playlist`), panel odbija jej pozycje (kolejność też) i każda zmiana
//! idzie przez `store.execute`; bez playlisty panel ma same nagrania, a pierwsza zmiana
//! (pauza, znacznik, nazwa) tworzy playlistę „Moja playlista” z całą listą.

mod detail_ops;
#[cfg(test)]
mod notice_tests;
mod views;

use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::Instant;

use eframe::egui;
use tp_audio::{DecodeError, PeakCache, PlaybackState, Player};
use tp_core::{
    LevelEnvelope, PartParams, PauseOverride, Schedule, Segmentation, SilenceParams, Threshold,
};
use tp_i18n::{I18n, Language};
use tp_store::{
    Command, DataDir, DetailListId, ExportMode, ExportReport, FileRef, HistoryStatus, ImportReport,
    ItemId, Marker, MediaInfo, MediaRecord, PlaylistId, PlaylistRecord, SessionAutosave,
    SessionState, Store, ThresholdState, WaveformView,
};

use crate::autosplit::{self, ApplyDecision, PartLabels, SplitEvent, SplitPreview};
use crate::controls::{
    self, match_events, snap_tempo, step_tempo, Action, BarEvent, ControlInput, Keymap,
    SilenceControls,
};
use crate::detail::play::Focus;
use crate::detail::{markers, LineState, MarkerEvent, MarkerStripState};
use crate::file_dialog;
use crate::initial_language;
use crate::intake::{self, PathQueue, Rejected};
use crate::layouts::{LayoutKind, SideTab};
use crate::panels::{
    files, ops, playlists, show_dialog, Dialog, DialogResult, FileRow, FilesEvent, PlaylistsEvent,
    PromptKind, RemovalCheck, SendTarget,
};
use crate::settings::{ControlSettings, JumpBase, SettingsEvent, SettingsWindow};
use crate::theme::{Accent, Mode, Theme};
use crate::toast::{ToastKind, ToastPlace, Toasts};
use crate::update::{BannerEvent, StateChangeError, UpdateUi};
use crate::waveform::view::TimeView;
use crate::waveform::{edit, Selection, WaveformData, WaveformEvent, WaveformState};
use crate::window_state;
use detail_ops::{DetailData, SeqInfo};

/// Zmienna środowiskowa z innym katalogiem danych (testy ręczne bez `%APPDATA%`).
pub const DATA_DIR_ENV: &str = "TEACHERPLAY_DATA_DIR";

/// „Cofnij fragment”: jeśli bieżący fragment gra dłużej niż tyle, wraca na jego początek,
/// w przeciwnym razie do poprzedniego fragmentu z dźwiękiem.
const PREV_PART_GRACE_SECS: f64 = 1.5;
/// Po zmianie rozmiaru okna odświeżanie w trakcie odtwarzania zwolnione na tyle…
const RESIZE_CALM: std::time::Duration = std::time::Duration::from_millis(400);
/// …do jednej klatki na tyle.
const RESIZE_REPAINT: std::time::Duration = std::time::Duration::from_millis(50);

/// Rozszerzenia w oknie „Dodaj” (tylko dźwięk, PLAN.md §2 p. 1).
const AUDIO_EXTENSIONS: [&str; 8] = ["mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "wma"];

enum LoadError {
    Video,
    Unsupported(String),
    /// Inny błąd: nazwa pliku (gdy znana) do komunikatu, szczegóły techniczne tylko do
    /// `logs\app.log` (nie są tłumaczone, więc nie trafiają do interfejsu).
    Other {
        name: Option<String>,
        detail: String,
    },
}

impl LoadError {
    fn other(detail: impl std::fmt::Display) -> Self {
        LoadError::Other {
            name: None,
            detail: detail.to_string(),
        }
    }
}

/// Komunikat błędu dla użytkownika: `$error` = nazwa pliku albo „szczegóły w dzienniku
/// programu” – nigdy tekst `Display` błędu (angielski, techniczny).
fn load_error_text(i18n: &I18n, e: &LoadError) -> String {
    match e {
        LoadError::Video => i18n.tr("err-video-not-supported"),
        LoadError::Unsupported(ext) => {
            i18n.tr_args("err-unsupported-format", &[("ext", ext.as_str().into())])
        }
        LoadError::Other { name, .. } => user_error(i18n, "err-open-file", name.as_deref()),
    }
}

/// Operacja, przy której wystąpił błąd `tp-store` (dobór komunikatu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StoreOp {
    Other,
    /// Eksport `.tpplaylist`.
    Export,
    /// Import `.tpplaylist`.
    Import,
}

/// Czytelny komunikat dla znanych błędów `tp-store` (bez tekstu technicznego);
/// `None` – błąd ogólny (komunikat „Błąd playlisty”, szczegóły w dzienniku).
fn known_store_error(i18n: &I18n, e: &tp_store::Error, op: StoreOp) -> Option<String> {
    use tp_store::Error as E;
    Some(match e {
        E::VideoNotSupported => i18n.tr("err-video-not-supported"),
        E::UnsupportedFormat(ext) => {
            i18n.tr_args("err-unsupported-format", &[("ext", ext.as_str().into())])
        }
        E::MediaInUse => i18n.tr("pnl-err-in-use-short"),
        E::InvalidName => i18n.tr("pnl-err-name"),
        E::PlaylistFileTooNew { .. } => i18n.tr("pnl-err-too-new"),
        // Eksport sprawdza dokument limitami importu (D1) – pliku, którego nie dałoby się
        // wczytać, nie zapisuje.
        E::PlaylistFileTooLarge(_) if op == StoreOp::Export => i18n.tr("pnl-err-export-too-large"),
        E::PlaylistFileTooLarge(_) if op == StoreOp::Import => i18n.tr("pnl-err-import-too-large"),
        _ => return None,
    })
}

pub(crate) fn user_error(i18n: &I18n, key: &str, subject: Option<&str>) -> String {
    let subject = match subject {
        Some(s) if !s.trim().is_empty() => s.to_owned(),
        _ => i18n.tr("err-see-log"),
    };
    i18n.tr_args(key, &[("error", subject.into())])
}

struct Loaded {
    media: MediaRecord,
    path: PathBuf,
    peaks: PeakCache,
}

/// Trwa wczytywanie (analiza) pliku w tle.
struct Loading {
    name: String,
    file: FileRef,
    /// Po wczytaniu od razu graj (przejście do następnego pliku podczas odtwarzania).
    autoplay: bool,
    /// Start programu: wróć do zapisanej pozycji, widoku widma i linii szczegółowej.
    restore: bool,
    rx: mpsc::Receiver<Result<Loaded, LoadError>>,
}

/// Wynik zadania w tle (import plików, eksport i import playlisty).
enum JobResult {
    Added {
        media: Vec<MediaRecord>,
        error: Option<LoadError>,
        /// Liczba plików odrzuconych przed kopiowaniem (wideo, nieczytelne – P3-W4).
        skipped: usize,
        open: bool,
    },
    Exported(Result<(String, ExportReport), tp_store::Error>),
    Imported(Result<ImportReport, tp_store::Error>),
    /// Import `.tpplaylist` cofnięty: nagranie w środku nie jest plikiem dźwiękowym.
    ImportRejected(Rejected),
}

struct Job {
    rx: mpsc::Receiver<JobResult>,
}

/// Otwarte nagranie.
struct OpenFile {
    media: MediaRecord,
    /// Plik nagrania w bibliotece (ponowne wczytanie po sekwencji linii szczegółowej).
    path: PathBuf,
    /// Pozycja playlisty z modyfikacjami (`None` dla samego nagrania).
    item: Option<ItemId>,
    /// Poziomy nagrania – zmiana progu to tylko `detect`, bez dekodowania.
    envelope: LevelEnvelope,
    segmentation: Segmentation,
    overrides: Vec<PauseOverride>,
    /// Znaczniki pozycji (puste bez pozycji).
    markers: Vec<Marker>,
    /// Opisy części pozycji (puste bez pozycji) i ich miejsca nad częściami widma
    /// (liczone przy zmianie opisów albo części, nie co klatkę).
    notes: Vec<tp_core::PartNote>,
    note_labels: Vec<crate::waveform::NoteLabel>,
    data: WaveformData,
    view: WaveformState,
}

fn file_ref(file: &OpenFile) -> FileRef {
    match file.item {
        Some(item) => FileRef::item(file.media.id, item),
        None => FileRef::media(file.media.id),
    }
}

pub struct TeacherPlayApp {
    ctx: egui::Context,
    i18n: I18n,
    theme: Theme,
    dirs: Option<DataDir>,
    store: Option<Store>,
    player: Player,
    file: Option<OpenFile>,
    loading: Option<Loading>,
    job: Option<Job>,
    /// Błąd (czerwony) na pasku. Informacje i krótkie błędy-zdarzenia idą do dymków
    /// ([`Self::info`], [`Self::toast_error`], uwaga 15).
    message: Option<String>,
    /// Linia szczegółowa i zapisane fragmenty otwartej playlisty (odświeżane przy zmianach).
    detail: DetailData,
    /// Stan widgetu linii (zaznaczona część, przeciąganie, pole przerwy).
    line: LineState,
    /// Pasek znaczników nad widmem (przeciąganie, pole opisu).
    marker_strip: MarkerStripState,
    /// Co gra PLAY i czego dotyczą Delete i F2.
    focus: Focus,
    /// Zaznaczona lista w panelu „Zapisane fragmenty”.
    list_selected: Option<DetailListId>,
    /// Gra (albo stoi w pauzie) sekwencja linii szczegółowej zamiast nagrania.
    seq: Option<SeqInfo>,
    /// Linia szczegółowa zwinięta („Zamknij”) – zostaje pasek z przyciskiem „Pokaż”.
    detail_closed: bool,
    /// Stan sesji: panel plików, otwarta playlista, zaznaczony plik, widok widma, pozycja…
    session: SessionState,
    autosave: Option<SessionAutosave>,
    keymap: Keymap,
    /// Stan ↶ ↷ otwartej playlisty (odświeżany po zmianach, nie co klatkę).
    history: HistoryStatus,
    /// „Dodaj pliki” poproszone skrótem lub przyciskiem – okno dialogowe po klatce.
    open_requested: bool,
    /// Wiersze lewego panelu i lista playlist (odświeżane przy zmianach, nie co klatkę).
    rows: Vec<FileRow>,
    playlist_rows: Vec<PlaylistRecord>,
    dialog: Option<Dialog>,
    /// Otwarty podgląd auto-podziału (nic nie jest zapisane, dopóki nie „Zastosuj”).
    split: Option<SplitPreview>,
    /// Ostatnie parametry auto-podziału (na czas działania programu).
    split_params: PartParams,
    /// Wzorce opisów „Część N” we wszystkich językach (rozpoznawanie starych części).
    part_labels: PartLabels,
    /// Bieżący układ okna (zapisywany w `session.ui.layout`).
    layout: LayoutKind,
    settings: SettingsWindow,
    /// Zakładka panelu bocznego (Studio, szuflada „Lekcji”).
    side_tab: SideTab,
    /// Otwarta szuflada „☰” w „Lekcji”.
    drawer_open: bool,
    /// Aktualizacje: baner, powrót do poprzedniej wersji, tryb „pinned”.
    update: UpdateUi,
    /// Uchwyt okna programu (HWND) – właściciel okien plików, żeby były modalne.
    owner_hwnd: file_dialog::Owner,
    /// Dymki z krótkimi komunikatami (uwagi 13 i 15) i ich miejsce z ostatniej klatki –
    /// na wysokości listy „Wczytane pliki” (uwaga 17).
    toasts: Toasts,
    toast_place: Option<ToastPlace>,
    /// Zapamiętany rozmiar i położenie okna już zastosowane (pierwsza klatka).
    window_restored: bool,
    /// Pliki upuszczone albo wybrane w trakcie innego zadania (P3-D3).
    queue: PathQueue,
    /// Czas przewijania ±N s (ustawienia, PLAN.md §3.3).
    jump_base: JumpBase,
    /// Płynny kursor: interpolacja położenia między odczytami z silnika.
    playhead: crate::playhead::Playhead,
    /// Rozmiar okna z poprzedniej klatki i chwila ostatniej zmiany (zwolnione odświeżanie
    /// podczas zmiany rozmiaru, [`RESIZE_CALM`]).
    last_size: egui::Vec2,
    resized_at: Option<Instant>,
}

impl TeacherPlayApp {
    pub fn new(ctx: &egui::Context, initial_file: Option<PathBuf>) -> Self {
        controls::icons::install(ctx);
        // Segoe UI z systemu (program nie zawiera czcionek, D8); odstępstwa do logu niżej.
        let font_log = crate::fonts::install(ctx);
        // Język ustalany przed otwarciem bazy (HKCU → HKLM → Windows → angielski), żeby
        // komunikaty błędów startu (baza zajęta, nowszy schemat…) były w nim, nie w
        // języku na sztywno. Rejestr tylko do odczytu (PLAN.md §4.4).
        let before_db = initial_language::resolve_without_session(&initial_language::SystemSource);
        let i18n = I18n::new(before_db.language);
        let dirs = std::env::var_os(DATA_DIR_ENV)
            .map(DataDir::new)
            .or_else(DataDir::default_location);
        crate::fonts::write_log(dirs.as_ref().map(DataDir::logs_dir).as_deref(), &font_log);
        let mut message = None;
        let mut update = UpdateUi::detect();
        // Kopia przed migracją; po powrocie do poprzedniej wersji – przywrócenie kopii
        // bazy, której ta wersja nie umie otworzyć (PLAN.md §4.3).
        let mut store =
            dirs.clone()
                .and_then(|d| match Store::open_for_app(d, &update.open_options()) {
                    Ok(opened) => {
                        update.set_restored(opened.restored.as_ref());
                        Some(opened.store)
                    }
                    Err(e) => {
                        message = Some(match e {
                            tp_store::Error::SchemaTooNew { .. } => {
                                i18n.tr("upd-err-schema-too-new")
                            }
                            tp_store::Error::DatabaseInUse => i18n.tr("upd-err-db-in-use"),
                            e => {
                                crate::fonts::write_log(
                                    dirs.as_ref().map(DataDir::logs_dir).as_deref(),
                                    &[format!("err-data: {e}")],
                                );
                                user_error(&i18n, "err-data", None)
                            }
                        });
                        None
                    }
                });
        update.load_seen(store.as_ref());
        let repaint_ctx = ctx.clone();
        update.start(
            dirs.clone(),
            std::sync::Arc::new(move || repaint_ctx.request_repaint()),
        );
        let mut session = SessionState::default();
        let mut autosave = None;
        if let Some(store) = &store {
            if let Ok(restored) = store.load_session() {
                session = restored.state;
                autosave = Some(SessionAutosave::new(session.clone()));
            }
        }
        if let (Some(store), Some(_)) = (store.as_mut(), autosave.as_ref()) {
            let _ = store.mark_session_running();
        }
        let mut player = Player::new();
        player.set_tempo(f64::from(session.playback.tempo));
        let layout = LayoutKind::from_session(session.ui.layout.as_deref());
        let keymap = Keymap::with_remote_overrides(&session.ui.remote_keys);
        let jump_base = JumpBase::from_session(session.ui.jump_base.as_deref());
        let theme = Theme::resolve(
            Mode::from_session(session.ui.mode.as_deref()),
            Accent::from_session(session.ui.theme.as_deref()),
            ctx.system_theme(),
        );
        theme.apply(ctx);
        let mut i18n = i18n;
        // Sesja → język z instalatora → język systemu → angielski (PLAN.md §4.4); bez
        // sesji zostaje wynik sprzed otwarcia bazy. Po `SessionAutosave::new`, więc
        // zapisany kod trafi do bazy jak zwykła zmiana.
        let initial = before_db.with_session(session.ui.language.as_deref());
        i18n.set_language(initial.language);
        if let Some(code) = initial.code_to_store() {
            session.ui.language = Some(code.to_owned());
        }
        let mut app = Self {
            ctx: ctx.clone(),
            i18n,
            theme,
            dirs,
            store,
            player,
            file: None,
            loading: None,
            job: None,
            message,
            detail: DetailData::default(),
            line: LineState::new(),
            marker_strip: MarkerStripState::new(),
            focus: Focus::default(),
            list_selected: None,
            seq: None,
            detail_closed: false,
            session,
            autosave,
            keymap,
            jump_base,
            history: HistoryStatus::default(),
            open_requested: false,
            rows: Vec::new(),
            playlist_rows: Vec::new(),
            dialog: None,
            split: None,
            split_params: PartParams::default(),
            part_labels: PartLabels::all_languages(),
            layout,
            settings: SettingsWindow::default(),
            side_tab: SideTab::default(),
            drawer_open: false,
            update,
            owner_hwnd: None,
            toasts: Toasts::default(),
            toast_place: None,
            window_restored: false,
            queue: PathQueue::default(),
            playhead: crate::playhead::Playhead::new(),
            last_size: egui::Vec2::ZERO,
            resized_at: None,
        };
        app.refresh_playlists();
        app.refresh_panel();
        app.refresh_history();
        if let Some(path) = initial_file {
            app.add_paths(vec![path], true);
        } else if let Some(selected) = app.session.files.selected {
            // Wróć do pliku z poprzedniej sesji (pozycja, widmo i linia szczegółowa – po wczytaniu).
            if files::index_of(&app.session.files.panel, selected).is_some() {
                app.open_ref(selected, false, true);
            }
        }
        app
    }

    /// Status z położeniem interpolowanym ([`crate::playhead`]) w tej klatce.
    fn smooth_status(&mut self, status: &tp_audio::PlayerStatus) -> tp_audio::PlayerStatus {
        let reading = crate::playhead::Reading::from_status(status);
        let position = self.playhead.update(&reading, Instant::now());
        crate::playhead::smoothed_status(
            status,
            position,
            self.player.schedule().map(|s| s.as_ref()),
            self.player.sequence().map(|l| l.as_ref()),
        )
    }

    /// Pomiar klatek bez okna (`tests/frame_budget.rs`): nagranie wczytane, odtwarzanie trwa.
    #[doc(hidden)]
    pub fn probe(&mut self) -> (bool, bool) {
        let playing = self.player.status().state == PlaybackState::Playing;
        (self.file.is_some() && self.loading.is_none(), playing)
    }

    /// Błąd na pasku: przetłumaczony `key` z `subject` (nazwa pliku) albo odesłaniem do
    /// dziennika; techniczne `detail` tylko w `logs\app.log`.
    fn error(&mut self, key: &str, subject: Option<&str>, detail: impl std::fmt::Display) {
        self.log(&format!("{key}: {}: {detail}", subject.unwrap_or("-")));
        self.message = Some(user_error(&self.i18n, key, subject));
    }

    fn log(&self, line: &str) {
        crate::fonts::write_log(
            self.dirs.as_ref().map(DataDir::logs_dir).as_deref(),
            &[line.to_owned()],
        );
    }

    /// Informacja bez decyzji: dymek (uwaga 15); stary błąd z paska znika jak dotąd.
    fn info(&mut self, text: String) {
        self.message = None;
        self.toasts.show(text, ToastKind::Info, Instant::now());
    }

    /// Błąd-zdarzenie, który wymaga uwagi, ale nie decyzji: dymek z wyglądem błędu.
    fn toast_error(&mut self, text: String) {
        self.message = None;
        self.toasts.show(text, ToastKind::Error, Instant::now());
    }

    /// Dymki po „Zapisz jako…” (D2): części czekające na brakujące nagrania (informacja)
    /// i pliki z listy, których nie udało się dodać (błąd).
    fn report_save_as(&mut self, report: &tp_store::DuplicateReport) {
        let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        if report.missing_recordings > 0 {
            self.info(self.i18n.tr_args(
                "pl-copy-missing-recordings",
                &[("count", count(report.missing_recordings).into())],
            ));
        }
        if report.files_not_added > 0 {
            self.toast_error(self.i18n.tr_args(
                "pl-copy-files-not-added",
                &[("count", count(report.files_not_added).into())],
            ));
        }
    }

    /// Błąd z `tp-store` jako komunikat w bieżącym języku.
    fn store_error(&mut self, e: &tp_store::Error) {
        self.store_error_in(e, StoreOp::Other);
    }

    /// Jak [`Self::store_error`], z rodzajem operacji (eksport i import playlisty mają
    /// własne komunikaty, np. „plik za duży”).
    fn store_error_in(&mut self, e: &tp_store::Error, op: StoreOp) {
        self.message = Some(match known_store_error(&self.i18n, e, op) {
            Some(text) => text,
            None => {
                self.log(&format!("pnl-err-playlist: {e}"));
                user_error(&self.i18n, "pnl-err-playlist", None)
            }
        });
    }

    fn load_error(&mut self, e: LoadError) {
        if let LoadError::Other { name, detail } = &e {
            self.log(&format!(
                "err-open-file: {}: {detail}",
                name.as_deref().unwrap_or("-")
            ));
        }
        self.message = Some(load_error_text(&self.i18n, &e));
    }

    fn playlist(&self) -> Option<PlaylistId> {
        self.session.open_playlist
    }

    fn busy(&self) -> bool {
        self.loading.is_some() || self.job.is_some()
    }

    /// Plik otwarty albo właśnie wczytywany.
    fn current_ref(&self) -> Option<FileRef> {
        match &self.file {
            Some(f) => Some(file_ref(f)),
            None => self.loading.as_ref().map(|l| l.file),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Panele: lista plików i playlist
    // -----------------------------------------------------------------------------------------

    fn refresh_playlists(&mut self) {
        self.playlist_rows = self
            .store
            .as_ref()
            .and_then(|s| s.playlists().ok())
            .unwrap_or_default();
    }

    fn rebuild_rows(&mut self) {
        self.rows = match self.store.as_ref() {
            Some(s) => files::build_rows(s, &self.session.files.panel),
            None => Vec::new(),
        };
    }

    /// Po zmianie playlisty (komenda, cofnięcie, otwarcie): panel = pozycje otwartej playlisty,
    /// wiersze, lista playlist, a otwarty plik wraca do swojego wpisu (albo zostaje zamknięty).
    fn refresh_panel(&mut self) {
        if let (Some(store), Some(pl)) = (self.store.as_ref(), self.playlist()) {
            match ops::panel_of(store, pl) {
                Ok(panel) => self.session.files.panel = panel,
                Err(e) => self.store_error(&e),
            }
        }
        self.rebuild_rows();
        self.refresh_playlists();
        self.rebind_open_file();
        self.refresh_detail_data();
    }

    /// Otwarty plik musi mieć wpis w panelu: ten sam wpis, inna pozycja tego nagrania
    /// (po przejściu na inną playlistę, utworzeniu pozycji) albo plik zostaje zamknięty.
    fn rebind_open_file(&mut self) {
        let Some(file) = &self.file else {
            return;
        };
        let cur = file_ref(file);
        let panel = &self.session.files.panel;
        if panel.contains(&cur) {
            return;
        }
        match files::index_of_media(panel, file.media.id) {
            Some(i) => {
                let item = panel[i].item;
                if let Some(f) = self.file.as_mut() {
                    f.item = item;
                }
                self.reload_schedule();
            }
            None => self.close_file(),
        }
    }

    fn close_file(&mut self) {
        self.player.unload();
        self.seq = None;
        self.file = None;
        self.split = None;
        self.marker_strip.cancel();
        self.refresh_history();
    }

    /// Otwiera playlistę (jej pozycje stają się listą plików) albo zamyka ją (`None`).
    fn open_playlist(&mut self, id: Option<PlaylistId>) {
        if id != self.session.open_playlist {
            // Linia i listy należą do playlisty: sekwencja poprzedniej się kończy.
            self.ensure_file_loaded();
            self.line.cancel();
            self.line.selected = None;
            self.list_selected = None;
        }
        self.session.open_playlist = id;
        if id.is_none() {
            self.session.files.panel.clear();
        }
        self.refresh_panel();
        self.refresh_history();
    }

    /// Wpis dla nagrania na liście plików (bez playlisty – samo nagranie, z playlistą –
    /// nowa pozycja, cofana). Zwraca istniejący wpis, gdy nagranie już jest na liście.
    fn add_to_panel(&mut self, media: tp_store::MediaId) -> Option<FileRef> {
        if let Some(i) = files::index_of_media(&self.session.files.panel, media) {
            return Some(self.session.files.panel[i]);
        }
        match (self.store.as_mut(), self.session.open_playlist) {
            (Some(store), Some(pl)) => match store.add_media_to_playlist(pl, media) {
                Ok(o) => o.created_items.first().map(|&i| FileRef::item(media, i)),
                Err(e) => {
                    self.store_error(&e);
                    None
                }
            },
            _ => {
                let file = FileRef::media(media);
                self.session.files.panel.push(file);
                Some(file)
            }
        }
    }

    fn spawn_job(&mut self, work: impl FnOnce(DataDir) -> JobResult + Send + 'static) {
        let Some(dirs) = self.dirs.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("tp-job".into())
            .spawn(move || {
                let _ = tx.send(work(dirs));
                ctx.request_repaint();
            })
            .ok();
        self.job = Some(Job { rx });
    }

    /// Import plików do biblioteki w tle, potem dodanie ich do listy (i otwarcie pierwszego).
    fn add_paths(&mut self, paths: Vec<PathBuf>, open: bool) {
        if paths.is_empty() {
            return;
        }
        if self.job.is_some() {
            // Trwa inne zadanie: pliki czekają w kolejce (P3-D3), nie przepadają.
            self.queue.push(paths, open);
            self.info(self.i18n.tr("pnl-queued"));
            return;
        }
        self.message = None;
        self.spawn_job(move |dirs| import_paths(dirs, &paths, open));
    }

    fn poll_job(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.job = None;
                return;
            }
        };
        self.job = None;
        self.apply_job_result(result);
        // Pliki z kolejki – po zakończeniu poprzedniego zadania.
        if let Some((paths, open)) = self.queue.take() {
            let open = open && self.file.is_none() && self.loading.is_none();
            self.add_paths(paths, open);
        }
    }

    fn apply_job_result(&mut self, result: JobResult) {
        match result {
            JobResult::Added {
                media,
                error,
                skipped,
                open,
            } => {
                let mut first = None;
                for m in &media {
                    if let Some(f) = self.add_to_panel(m.id) {
                        first.get_or_insert(f);
                    }
                }
                self.refresh_panel();
                self.refresh_history();
                if skipped > 1 {
                    self.toast_error(
                        self.i18n
                            .tr_args("err-files-skipped", &[("count", (skipped as i64).into())]),
                    );
                } else if let Some(e) = error {
                    self.load_error(e);
                }
                if let (true, Some(f)) = (open, first) {
                    self.open_ref(f, false, false);
                }
            }
            JobResult::Exported(Ok((name, report))) => {
                let text = if report.recordings_missing.is_empty() {
                    self.i18n.tr_args(
                        "pnl-exported",
                        &[
                            ("name", name.into()),
                            ("count", (report.items as i64).into()),
                        ],
                    )
                } else {
                    self.i18n.tr_args(
                        "pnl-exported-missing",
                        &[
                            ("name", name.into()),
                            ("count", (report.items as i64).into()),
                            ("missing", (report.recordings_missing.len() as i64).into()),
                        ],
                    )
                };
                self.info(text);
            }
            JobResult::Imported(Ok(report)) => {
                let text = if report.missing.is_empty() {
                    self.i18n.tr_args(
                        "pnl-imported",
                        &[
                            ("name", report.name.as_str().into()),
                            ("count", (report.items as i64).into()),
                        ],
                    )
                } else {
                    self.i18n.tr_args(
                        "pnl-imported-missing",
                        &[
                            ("name", report.name.as_str().into()),
                            ("count", (report.items as i64).into()),
                            ("missing", (report.missing.len() as i64).into()),
                        ],
                    )
                };
                self.open_playlist(Some(report.playlist));
                self.info(text);
            }
            JobResult::Exported(Err(e)) => self.store_error_in(&e, StoreOp::Export),
            JobResult::Imported(Err(e)) => self.store_error_in(&e, StoreOp::Import),
            JobResult::ImportRejected(r) => {
                self.message = Some(match r {
                    Rejected::Video => self.i18n.tr("err-import-video"),
                    Rejected::Unsupported(_) | Rejected::Unreadable(_) => {
                        self.i18n.tr("err-import-not-audio")
                    }
                });
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Otwieranie pliku
    // -----------------------------------------------------------------------------------------

    /// Otwiera wpis z listy: analiza nagrania z biblioteki w wątku w tle.
    fn open_ref(&mut self, file: FileRef, autoplay: bool, restore: bool) {
        let Some(dirs) = self.dirs.clone() else {
            return;
        };
        let media = self
            .store
            .as_ref()
            .and_then(|s| s.media(file.media).ok().flatten());
        let Some(media) = media else {
            self.error(
                "err-open-file",
                None,
                format!("brak nagrania w bazie: {file:?}"),
            );
            return;
        };
        let present = self
            .store
            .as_ref()
            .is_some_and(|s| s.media_path(&media).is_file());
        if !present {
            self.toast_error(self.i18n.tr_args(
                "pnl-err-missing-file",
                &[("name", media.original_name.as_str().into())],
            ));
            return;
        }
        self.message = None;
        self.player.unload();
        self.seq = None;
        self.file = None;
        self.session.files.selected = Some(file);
        if !restore {
            self.session.playback.position_ms = 0;
            self.session.waveform = WaveformView::default();
            self.session.detail = None;
            self.session.selection.clear();
        }
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        let name = media.original_name.clone();
        std::thread::Builder::new()
            .name("tp-open".into())
            .spawn(move || {
                let _ = tx.send(load_in_background(dirs, media));
                ctx.request_repaint();
            })
            .ok();
        self.loading = Some(Loading {
            name,
            file,
            autoplay,
            restore,
            rx,
        });
    }

    fn poll_loading(&mut self) {
        let Some(loading) = &self.loading else {
            return;
        };
        let result = match loading.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(LoadError::Other {
                name: Some(loading.name.clone()),
                detail: "wątek wczytywania zakończył się bez wyniku".into(),
            }),
        };
        let Some(loading) = self.loading.take() else {
            return;
        };
        match result {
            Ok(loaded) => self.finish_open(loaded, &loading),
            Err(LoadError::Other { name: None, detail }) => self.load_error(LoadError::Other {
                name: Some(loading.name),
                detail,
            }),
            Err(e) => self.load_error(e),
        }
    }

    fn finish_open(&mut self, loaded: Loaded, loading: &Loading) {
        let peaks = loaded.peaks;
        let envelope = LevelEnvelope::new(
            peaks.rms_db(),
            peaks.window_frames(),
            peaks.sample_rate(),
            peaks.total_frames(),
        );
        let segmentation = envelope.detect(&self.silence_params());
        let item = loading.file.item.filter(|&i| {
            self.store
                .as_ref()
                .is_some_and(|s| matches!(s.item(i), Ok(Some(_))))
        });
        let overrides = self.load_overrides(item);
        let markers = self.load_markers(item);
        let notes = self.load_notes(item);
        let schedule = Schedule::build(&segmentation, &overrides);
        self.seq = None;
        match self.player.load(&loaded.path, schedule.clone(), 0) {
            Ok(_) => {}
            Err(DecodeError::VideoNotSupported) => {
                self.message = Some(self.i18n.tr("err-video-not-supported"));
                return;
            }
            Err(e) => {
                self.error("err-open-file", Some(&loading.name), e);
                return;
            }
        }
        let data = WaveformData::new(Arc::new(peaks), &schedule);
        let note_labels = crate::waveform::notes::note_labels(data.segments(), &notes);
        let mut view = WaveformState::new(&data);
        self.marker_strip.cancel();
        self.split = None;
        if loading.restore {
            let w = self.session.waveform;
            view.view = TimeView::from_ms(
                data.total_frames(),
                data.sample_rate(),
                w.start_ms,
                w.visible_ms,
            );
            view.selection = Selection::from_session(
                &self.session.selection,
                data.sample_rate(),
                data.total_frames(),
            );
            let frame = self.session.playback.position_ms * u64::from(data.sample_rate()) / 1000;
            if frame > 0 && frame < data.total_frames() {
                self.player.seek_source(frame);
            }
        }
        if loading.autoplay {
            self.player.play();
        }
        self.file = Some(OpenFile {
            media: loaded.media,
            path: loaded.path,
            item,
            envelope,
            segmentation,
            overrides,
            markers,
            notes,
            note_labels,
            data,
            view,
        });
        // Czas trwania nagrania mógł zostać właśnie zapisany w bazie.
        self.rebuild_rows();
        // Fragment linii szczegółowej z 1.0 staje się częścią linii (jeśli to jego nagranie).
        self.adopt_legacy_detail();
        self.refresh_detail_data();
        self.sync_session();
        self.refresh_history();
    }

    /// Parametry detekcji: próg i minimalna cisza z sesji, reszta domyślna.
    fn silence_params(&self) -> SilenceParams {
        self.session.silence.apply_to(SilenceParams::default())
    }

    fn silence_controls(&self) -> SilenceControls {
        let offset_db = match self.session.silence.threshold {
            ThresholdState::Relative { offset_db, .. } => offset_db,
            // Próg bezwzględny z sesji nie ma suwaka – pokazujemy domyślny względny.
            ThresholdState::Absolute { .. } => match Threshold::default() {
                Threshold::Relative { offset_db, .. } => offset_db,
                Threshold::Absolute { db } => db,
            },
        };
        SilenceControls {
            offset_db,
            min_silence_ms: self.session.silence.min_silence_ms,
        }
    }

    /// Zmiana suwaka progu / minimalnej ciszy: nowa segmentacja z poziomów (bez dekodowania),
    /// nowy harmonogram dla widma i odtwarzacza.
    fn set_silence(&mut self, c: SilenceControls) {
        let floor_db = match self.session.silence.threshold {
            ThresholdState::Relative { floor_db, .. } => floor_db,
            ThresholdState::Absolute { .. } => match Threshold::default() {
                Threshold::Relative { floor_db, .. } => floor_db,
                Threshold::Absolute { db } => db,
            },
        };
        self.session.silence.threshold = ThresholdState::Relative {
            offset_db: c.offset_db,
            floor_db,
        };
        self.session.silence.min_silence_ms = c.min_silence_ms;
        let params = self.silence_params();
        if let Some(file) = self.file.as_mut() {
            file.segmentation = file.envelope.detect(&params);
            file.view.cancel_edit();
        }
        self.reload_schedule();
        // Inne granice części – zakresy zaznaczenia dla silnika od nowa.
        self.selection_changed();
        // Podpisy „część N” na linii według nowego progu (D4; bez zapytań do bazy).
        self.rebuild_line_rows();
    }

    fn set_tempo(&mut self, tempo: f64) {
        let t = self.player.set_tempo(snap_tempo(tempo));
        self.session.playback.tempo = t as f32;
    }

    /// Stan ↶ ↷ z bazy (po zmianie playlisty, komendzie, cofnięciu).
    fn refresh_history(&mut self) {
        self.history = match (self.store.as_ref(), self.playlist()) {
            (Some(store), Some(pl)) => store.history_status(pl).unwrap_or_default(),
            _ => HistoryStatus::default(),
        };
    }

    fn control_input(&self, status: &tp_audio::PlayerStatus) -> ControlInput {
        let in_pause = self
            .player
            .schedule()
            .is_some_and(|s| s.skip_pause_target(status.position).is_some());
        let (has_prev_file, has_next_file) = if self.loading.is_some() {
            (false, false)
        } else {
            files::neighbors(&self.session.files.panel, self.current_ref())
        };
        ControlInput {
            has_file: self.file.is_some(),
            loading: self.loading.is_some(),
            playing: status.state == PlaybackState::Playing,
            tempo: status.tempo,
            in_pause,
            has_prev_file,
            has_next_file,
            history: self.history,
        }
    }

    /// Wykonuje akcję z paska, klawiatury lub pilota (jeśli jest teraz dostępna).
    fn perform(&mut self, action: Action, input: &ControlInput) {
        // PLAY z fokusem na linii działa też bez otwartego nagrania.
        let line_play = action == Action::PlayPause
            && self.focus != Focus::Waveform
            && (self.detail.playable || self.seq.is_some());
        if !(input.enabled(action) || line_play) || !self.layout.allows(action) {
            return;
        }
        // PLAY i każde przewinięcie odtwarzania: widok widma znów podąża za kursorem.
        if action.seek_secs().is_some()
            || matches!(
                action,
                Action::PlayPause
                    | Action::ToStart
                    | Action::SkipPause
                    | Action::SkipTrack
                    | Action::PrevPart
            )
        {
            if let Some(file) = self.file.as_mut() {
                file.view.resume_follow();
            }
        }
        if let Some(secs) = action.seek_secs() {
            self.player.jump(secs, self.jump_base.time_base());
            return;
        }
        match action {
            Action::OpenFile => self.open_requested = true,
            Action::PlayPause => self.play_pause(input.playing),
            Action::ClearSelection => self.clear_selection(),
            Action::DeleteSelected => self.delete_selected(),
            Action::Rename => self.rename_selected(),
            Action::ToStart => self.player.seek(0),
            Action::SkipPause => {
                self.player.skip_pause();
            }
            Action::SkipTrack => self.player.skip_sound(),
            Action::PrevPart => self.player.prev_sound(PREV_PART_GRACE_SECS),
            Action::TempoDown => self.set_tempo(step_tempo(input.tempo, -1)),
            Action::TempoUp => self.set_tempo(step_tempo(input.tempo, 1)),
            Action::Undo => self.undo_redo(false),
            Action::Redo => self.undo_redo(true),
            Action::ZoomIn => {
                if let Some(file) = self.file.as_mut() {
                    file.view.zoom_in();
                }
            }
            Action::ZoomOut => {
                if let Some(file) = self.file.as_mut() {
                    file.view.zoom_out();
                }
            }
            Action::DetectParts => self.open_split_preview(),
            Action::PrevFile | Action::NextFile => {
                let dir = if action == Action::PrevFile { -1 } else { 1 };
                let next = files::step(&self.session.files.panel, self.current_ref(), dir);
                if let Some(next) = next {
                    // Gra – gra dalej od początku następnego pliku.
                    self.open_ref(next, input.playing, false);
                }
            }
            // Odtwarzanie w ramkach przeskoków jest już załatwione wyżej.
            Action::SeekBack30
            | Action::SeekBack10
            | Action::SeekBack5
            | Action::SeekFwd5
            | Action::SeekFwd10
            | Action::SeekFwd30 => {}
        }
    }

    fn load_notes(&self, item: Option<ItemId>) -> Vec<tp_core::PartNote> {
        match (self.store.as_ref(), item) {
            (Some(store), Some(item)) => store.part_notes(item).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn load_markers(&self, item: Option<ItemId>) -> Vec<Marker> {
        match (self.store.as_ref(), item) {
            (Some(store), Some(item)) => store.markers(item).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Przenosi stan okna do `session` (autozapis porównuje z ostatnim zapisem).
    fn sync_session(&mut self) {
        // Rozmiar i położenie okna (P3-W5); ukryte okno (przed pierwszą klatką) – bez zmian.
        let previous = self.session.window;
        if let Some(g) = self
            .owner_hwnd
            .and_then(|h| window_state::read(h, previous))
        {
            self.session.window = Some(g);
        }
        if self.loading.is_some() {
            return;
        }
        let Some(file) = &self.file else {
            self.session.files.selected = None;
            return;
        };
        self.session.files.selected = Some(file_ref(file));
        // Fragment z 1.0 przechodzi na linię szczegółową playlisty (`adopt_legacy_detail`).
        self.session.detail = None;
        self.session.selection = file.view.selection.to_session(file.data.sample_rate());
        let sr = u64::from(file.data.sample_rate().max(1));
        // Gdy gra linia szczegółowa – miejsce, do którego wróci nagranie.
        let frame = match &self.seq {
            Some(seq) => seq.resume,
            None => self.player.source_position(),
        };
        self.session.playback.position_ms = frame * 1000 / sr;
    }

    fn save_session(&mut self, ctx: &egui::Context) {
        self.sync_session();
        let (Some(store), Some(autosave)) = (self.store.as_mut(), self.autosave.as_mut()) else {
            return;
        };
        let now = Instant::now();
        // Błąd zapisu sesji nie przerywa pracy – następna próba przy kolejnej klatce.
        let _ = autosave.tick(store, &self.session, now);
        if let Some(deadline) = autosave.deadline() {
            ctx.request_repaint_after(deadline.saturating_duration_since(now));
        }
    }

    fn load_overrides(&self, item: Option<ItemId>) -> Vec<PauseOverride> {
        match (self.store.as_ref(), item) {
            (Some(store), Some(item)) => store.pause_overrides(item).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Po zmianie modyfikacji (komenda, cofnięcie): nowy harmonogram dla widma i odtwarzacza.
    fn reload_schedule(&mut self) {
        let Some(file) = self.file.as_ref() else {
            return;
        };
        let item = file.item.filter(|&id| {
            self.store
                .as_ref()
                .is_some_and(|s| matches!(s.item(id), Ok(Some(_))))
        });
        let overrides = self.load_overrides(item);
        let markers = self.load_markers(item);
        let notes = self.load_notes(item);
        let file = self.file.as_mut().expect("sprawdzone wyżej");
        file.item = item;
        file.overrides = overrides;
        file.markers = markers;
        let schedule = Schedule::build(&file.segmentation, &file.overrides);
        file.data.set_schedule(&schedule);
        // Opisy nad częściami: nowe opisy (komenda, cofnięcie) albo nowe części (próg ciszy).
        file.note_labels = crate::waveform::notes::note_labels(file.data.segments(), &notes);
        file.notes = notes;
        self.player.set_schedule(schedule);
        self.refresh_history();
        // Segmentacja (próg ciszy) albo znaczniki mogły się zmienić – podgląd na bieżąco.
        self.refresh_split();
    }

    // -----------------------------------------------------------------------------------------
    // Auto-podział na części
    // -----------------------------------------------------------------------------------------

    /// Plan dla otwartego pliku przy danych parametrach (bez zapisu).
    fn split_plan(&self, params: &PartParams) -> Option<autosplit::SplitPlan> {
        let file = self.file.as_ref()?;
        Some(autosplit::plan_for(
            &file.segmentation,
            params,
            &file.markers,
            &self.part_labels,
            &self.i18n,
        ))
    }

    /// „Wykryj części”: otwiera (albo odświeża) podgląd na widmie.
    fn open_split_preview(&mut self) {
        let params = self.split_params;
        self.split = self
            .split_plan(&params)
            .map(|plan| SplitPreview { params, plan });
    }

    /// Przelicza otwarty podgląd (zmiana progu ciszy, cofnięcie, inne znaczniki).
    fn refresh_split(&mut self) {
        let Some(params) = self.split.as_ref().map(|s| s.params) else {
            return;
        };
        self.split = self
            .split_plan(&params)
            .map(|plan| SplitPreview { params, plan });
    }

    fn apply_split_event(&mut self, event: SplitEvent) {
        match event {
            SplitEvent::SetParams(p) => {
                self.split_params = p.sanitized();
                if self.split.is_some() {
                    self.open_split_preview();
                }
            }
            SplitEvent::Cancel => self.split = None,
            SplitEvent::Apply => self.apply_split(),
        }
    }

    /// „Zastosuj”: plan liczony od nowa na bieżącej segmentacji i znacznikach; zgodny z
    /// podglądem – jedna komenda `AutoSplit`; inny – odświeżony podgląd bez zapisu.
    fn apply_split(&mut self) {
        let Some(shown) = self.split.clone() else {
            return;
        };
        let Some((pl, item)) = self.ensure_item() else {
            return;
        };
        // Pozycja mogła właśnie powstać – znaczniki czytane z bazy.
        let markers = self.load_markers(Some(item));
        if let Some(file) = self.file.as_mut() {
            file.markers = markers;
        }
        let Some(fresh) = self.split_plan(&shown.params) else {
            self.split = None;
            return;
        };
        let groups: Vec<(u64, u64)> = shown.plan.parts.iter().map(|p| (p.start, p.end)).collect();
        match autosplit::decide(&shown.plan, fresh, item) {
            ApplyDecision::Execute(cmd) => {
                let parts = shown.plan.parts.len() as i64;
                if self.run_command(pl, cmd).is_some() {
                    self.split = None;
                    self.select_detected_parts(&groups);
                    self.info(
                        self.i18n
                            .tr_args("split-applied", &[("parts", parts.into())]),
                    );
                }
            }
            ApplyDecision::NothingToDo => {
                self.split = None;
                self.select_detected_parts(&groups);
                self.info(self.i18n.tr("split-up-to-date"));
            }
            ApplyDecision::Stale(plan) => {
                self.split = Some(SplitPreview {
                    params: shown.params,
                    plan,
                });
                self.info(self.i18n.tr("split-stale"));
            }
        }
    }

    /// Po „Wykryj części”: każda wykryta część zaznaczona osobno jako grupa, gotowa do
    /// przeciągnięcia na linię szczegółową (PLAY gra zaznaczone, Esc czyści).
    fn select_detected_parts(&mut self, groups: &[(u64, u64)]) {
        if let Some(file) = self.file.as_mut() {
            file.view
                .selection
                .select_groups(file.data.segments(), groups);
        }
        self.selection_changed();
    }

    /// Pozycja playlisty dla nagrania – tworzona przy pierwszej zmianie (a gdy nie ma
    /// otwartej playlisty, powstaje „Moja playlista” z całą listą plików).
    fn ensure_item_for(
        &mut self,
        media: tp_store::MediaId,
        current: Option<ItemId>,
    ) -> Option<(PlaylistId, ItemId)> {
        let name = self.i18n.tr("app-default-playlist");
        let panel = self.session.files.panel.clone();
        let open = self.session.open_playlist;
        let result = ops::ensure_item(self.store.as_mut()?, open, &name, &panel, media, current);
        match result {
            Ok((pl, item, created)) => {
                if created {
                    self.session.open_playlist = Some(pl);
                }
                if let Some(f) = self.file.as_mut().filter(|f| f.media.id == media) {
                    f.item = Some(item);
                }
                self.refresh_panel();
                self.refresh_history();
                Some((pl, item))
            }
            Err(e) => {
                self.error("err-edit", None, e);
                None
            }
        }
    }

    /// Pozycja dla otwartego nagrania.
    fn ensure_item(&mut self) -> Option<(PlaylistId, ItemId)> {
        let (media, item) = self.file.as_ref().map(|f| (f.media.id, f.item))?;
        self.ensure_item_for(media, item)
    }

    fn apply_event(&mut self, event: WaveformEvent) {
        match event {
            WaveformEvent::Seek { frame } => {
                self.focus = Focus::Waveform;
                self.ensure_file_loaded();
                self.player.seek_source(frame);
            }
            WaveformEvent::SetPause { segment, action } => {
                let Some((pl, item)) = self.ensure_item() else {
                    return;
                };
                let overrides = self.load_overrides(Some(item));
                let Some(cmd) = edit::pause_edit_command(item, &segment, &overrides, action) else {
                    return;
                };
                self.run_command(pl, cmd);
                self.selection_changed();
            }
            WaveformEvent::SelectionChanged => self.selection_changed(),
            WaveformEvent::PlayPart { segment } => {
                if let Some(file) = self.file.as_mut() {
                    file.view.resume_follow();
                }
                self.play_part(segment.start, segment.end)
            }
            WaveformEvent::PlaySelection => {
                if let Some(file) = self.file.as_mut() {
                    file.view.resume_follow();
                }
                self.focus = Focus::Waveform;
                self.play_selection(true);
            }
            WaveformEvent::AddToDetail => self.add_selection_to_line(None, None),
            WaveformEvent::DescribePart { start } => self.open_note_editor(start),
            WaveformEvent::NoteSubmitted => {
                if let Some((start, text)) = self.file.as_mut().and_then(|f| f.view.take_note()) {
                    self.set_part_note(start, &text);
                }
            }
            WaveformEvent::ViewChanged => {
                if let Some(file) = &self.file {
                    let (start_ms, visible_ms) = file.view.view.to_ms();
                    self.session.waveform = WaveformView {
                        start_ms,
                        visible_ms,
                    };
                }
            }
        }
    }

    /// Pole opisu nad częścią zaczynającą się w `start` (F2, menu „Opisz część…”).
    fn open_note_editor(&mut self, start: u64) {
        self.focus = Focus::Waveform;
        if let Some(file) = self.file.as_mut() {
            let text =
                crate::waveform::notes::note_of_part(file.data.segments(), &file.notes, start);
            file.view.open_note_editor(start, text);
        }
    }

    /// Zapis opisu części (pusty tekst usuwa opis) – jeden krok Ctrl+Z. Pozycja playlisty
    /// powstaje przy pierwszym opisie nagrania (jak przy pauzach).
    fn set_part_note(&mut self, start: u64, text: &str) {
        let Some(file) = self.file.as_ref() else {
            return;
        };
        let has_note =
            !crate::waveform::notes::note_of_part(file.data.segments(), &file.notes, start)
                .is_empty();
        if file.item.is_none() && (text.trim().is_empty() || has_note) {
            return;
        }
        let Some((pl, item)) = self.ensure_item() else {
            return;
        };
        let notes = self.load_notes(Some(item));
        let Some(file) = self.file.as_ref() else {
            return;
        };
        if let Some(cmd) =
            crate::waveform::notes::note_command(item, file.data.segments(), &notes, start, text)
        {
            self.run_command(pl, cmd);
        }
    }

    /// Wykonuje komendę w playliście i przeładowuje pauzy oraz znaczniki.
    fn run_command(&mut self, pl: PlaylistId, cmd: Command) -> Option<tp_store::Outcome> {
        let result = self.store.as_mut().map(|s| s.execute(pl, cmd));
        let outcome = match result {
            Some(Ok(o)) => Some(o),
            Some(Err(e)) => {
                self.error("err-edit", None, e);
                None
            }
            None => None,
        };
        self.reload_schedule();
        self.refresh_detail_data();
        outcome
    }

    fn apply_marker_event(&mut self, event: MarkerEvent) {
        let find = |file: &Option<OpenFile>, id| {
            file.as_ref()
                .and_then(|f| f.markers.iter().find(|m| m.id == id).cloned())
        };
        match event {
            MarkerEvent::Seek { frame } => {
                self.focus = Focus::Waveform;
                self.ensure_file_loaded();
                self.player.seek_source(frame);
                if let Some(file) = self.file.as_mut() {
                    file.view.resume_follow();
                }
            }
            MarkerEvent::AddMarker { frame } => {
                let Some((pl, item)) = self.ensure_item() else {
                    return;
                };
                let existing = self.load_markers(Some(item));
                let label = self.i18n.tr_args(
                    "detail-marker-default",
                    &[(
                        "number",
                        (markers::next_marker_number(&existing) as i64).into(),
                    )],
                );
                let cmd = markers::add_marker_command(item, frame, &label, None);
                if let Some(o) = self.run_command(pl, cmd) {
                    if let Some(&id) = o.created_markers.first() {
                        self.marker_strip.edit_label(id, &label);
                    }
                }
            }
            MarkerEvent::MoveMarker { id, frame } => {
                let (Some(m), Some(pl)) = (find(&self.file, id), self.playlist()) else {
                    return;
                };
                if let Some(cmd) = markers::move_marker_command(&m, frame) {
                    self.run_command(pl, cmd);
                }
            }
            MarkerEvent::EditMarker { id, label, color } => {
                let (Some(m), Some(pl)) = (find(&self.file, id), self.playlist()) else {
                    return;
                };
                if let Ok(Some(cmd)) = markers::edit_marker_command(&m, &label, color) {
                    self.run_command(pl, cmd);
                }
            }
            MarkerEvent::RemoveMarker { id } => {
                let (Some(m), Some(pl)) = (find(&self.file, id), self.playlist()) else {
                    return;
                };
                self.run_command(pl, markers::remove_marker_command(&m));
            }
        }
    }

    fn undo_redo(&mut self, redo: bool) {
        let (Some(store), Some(pl)) = (self.store.as_mut(), self.session.open_playlist) else {
            return;
        };
        let result = if redo { store.redo(pl) } else { store.undo(pl) };
        match result {
            // Cofnięcie mogło dodać/usunąć pozycję albo zmienić kolejność i nazwę.
            Ok(Some(_)) => {
                self.refresh_panel();
                self.reload_schedule();
                self.selection_changed();
            }
            Ok(None) => {}
            Err(e) => self.error("err-edit", None, e),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Zdarzenia paneli i okien dialogowych
    // -----------------------------------------------------------------------------------------

    fn apply_files_event(&mut self, event: FilesEvent) {
        match event {
            FilesEvent::Add => self.open_requested = true,
            FilesEvent::Open { file, play } => {
                if self.current_ref() == Some(file) {
                    if play {
                        self.player.play();
                    }
                } else {
                    self.open_ref(file, play, false);
                }
            }
            FilesEvent::SendTo { file, target } => match target {
                SendTarget::Playlist(id) => self.send_to(file, id),
                SendTarget::New => {
                    self.dialog = Some(Dialog::prompt(PromptKind::NewPlaylistFor(file), ""));
                }
            },
            FilesEvent::Rename(file) => {
                let text = self
                    .rows
                    .iter()
                    .find(|r| r.file == file)
                    .map(|r| r.name.clone())
                    .unwrap_or_default();
                self.dialog = Some(Dialog::prompt(PromptKind::RenameFile(file), text));
            }
            FilesEvent::Move { index, dir } => self.move_file(index, dir),
            FilesEvent::RemoveFromList(file) => self.remove_from_list(file),
            FilesEvent::RemoveFromLibrary(file) => self.ask_remove_from_library(file),
        }
    }

    fn send_to(&mut self, file: FileRef, target: PlaylistId) {
        let Some(store) = self.store.as_mut() else {
            return;
        };
        match ops::send_file(store, file, target) {
            Ok(_) => {
                let name = self
                    .playlist_rows
                    .iter()
                    .find(|p| p.id == target)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                if self.session.open_playlist == Some(target) {
                    self.refresh_panel();
                    self.refresh_history();
                }
                self.refresh_playlists();
                let text = self.i18n.tr_args("pnl-sent", &[("name", name.into())]);
                self.info(text);
            }
            Err(e) => self.store_error(&e),
        }
    }

    fn move_file(&mut self, index: usize, dir: i32) {
        let items = match (self.store.as_ref(), self.playlist()) {
            (Some(s), Some(pl)) => s.items(pl).unwrap_or_default(),
            _ => Vec::new(),
        };
        let Some(plan) = files::plan_move(&self.session.files.panel, index, dir, &items) else {
            return;
        };
        match plan.playlist_move {
            Some((item, to)) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match ops::move_item(store, item, to) {
                    Ok(_) => {
                        self.refresh_panel();
                        self.refresh_history();
                    }
                    Err(e) => self.store_error(&e),
                }
            }
            None => {
                self.session.files.panel.swap(index, plan.new_index);
                self.rebuild_rows();
            }
        }
    }

    /// „Usuń z listy”: pozycja playlisty znika z playlisty (cofane), samo nagranie – z panelu.
    fn remove_from_list(&mut self, file: FileRef) {
        match file.item {
            Some(item) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match ops::remove_item(store, item) {
                    Ok(_) => {
                        self.refresh_panel();
                        self.refresh_history();
                    }
                    Err(e) => self.store_error(&e),
                }
            }
            None => {
                self.session.files.panel.retain(|f| *f != file);
                self.refresh_panel();
            }
        }
    }

    fn ask_remove_from_library(&mut self, file: FileRef) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let name = self
            .rows
            .iter()
            .find(|r| r.file == file)
            .map(|r| r.name.clone())
            .unwrap_or_default();
        match ops::check_removal(store, file.media) {
            // Nic nie jest usuwane; informacja w dymku, który sam znika (uwaga 13).
            Ok(RemovalCheck::InPlaylists(names)) => {
                let text = self
                    .i18n
                    .tr_args("pnl-err-in-use", &[("names", names.join(", ").into())]);
                self.toasts.show(text, ToastKind::Info, Instant::now());
            }
            Ok(RemovalCheck::Confirm(warnings)) => {
                self.dialog = Some(Dialog::RemoveMedia {
                    file,
                    name,
                    warnings,
                });
            }
            Err(e) => self.store_error(&e),
        }
    }

    fn remove_from_library(&mut self, file: FileRef, clear_history: bool) {
        let Some(store) = self.store.as_mut() else {
            return;
        };
        match ops::delete_media(store, file.media, clear_history) {
            Ok(()) => {
                self.session.files.panel.retain(|f| f.media != file.media);
                self.refresh_panel();
                self.refresh_history();
            }
            Err(tp_store::Error::HistoryMismatch(key))
                if key == ops::HISTORY_REFERENCES_MEDIA_KEY =>
            {
                self.toast_error(self.i18n.tr(&key));
            }
            Err(e) => self.store_error(&e),
        }
    }

    fn apply_playlists_event(&mut self, event: PlaylistsEvent) {
        match event {
            PlaylistsEvent::SaveAs => {
                self.dialog = Some(Dialog::prompt(PromptKind::SaveAs, ""));
            }
            PlaylistsEvent::Import => self.import_playlist(),
            PlaylistsEvent::Export(id) => self.dialog = Some(Dialog::ExportMode { id }),
            PlaylistsEvent::Open(id) => self.open_playlist(Some(id)),
            PlaylistsEvent::Rename(id) => {
                let text = self
                    .playlist_rows
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                self.dialog = Some(Dialog::prompt(PromptKind::RenamePlaylist(id), text));
            }
            PlaylistsEvent::Move { id, dir } => {
                let Some(index) = self.playlist_rows.iter().position(|p| p.id == id) else {
                    return;
                };
                let Some(to) = playlists::move_target(self.playlist_rows.len(), index, dir) else {
                    return;
                };
                if let Some(store) = self.store.as_mut() {
                    if let Err(e) = store.move_playlist(id, to) {
                        self.store_error(&e);
                    }
                }
                self.refresh_playlists();
            }
            PlaylistsEvent::Delete(id) => {
                if let Some(p) = self.playlist_rows.iter().find(|p| p.id == id) {
                    self.dialog = Some(Dialog::DeletePlaylist {
                        id,
                        name: p.name.clone(),
                        items: p.item_count,
                    });
                }
            }
        }
    }

    fn delete_playlist(&mut self, id: PlaylistId) {
        let before = self.playlist_rows.clone();
        let open = self.playlist();
        let Some(store) = self.store.as_ref() else {
            return;
        };
        if let Err(e) = store.delete_playlist(id) {
            self.store_error(&e);
            return;
        }
        self.refresh_playlists();
        if open == Some(id) {
            self.open_playlist(playlists::open_after_delete(&before, id, open));
        }
    }

    fn import_playlist(&mut self) {
        if self.busy() {
            return;
        }
        let filter_name = self.i18n.tr("pnl-playlist-filter");
        let filter = file_dialog::Filter {
            name: &filter_name,
            extensions: &[tp_store::PLAYLIST_FILE_EXTENSION],
        };
        let picked = file_dialog::open_files(
            self.owner_hwnd,
            &self.i18n.tr("pnl-import-title"),
            &filter,
            false,
        );
        let picked = match picked {
            Ok(paths) => paths.into_iter().next(),
            Err(e) => return self.file_dialog_failed(&e),
        };
        if let Some(path) = picked {
            self.message = None;
            self.spawn_job(move |dirs| {
                let mut store = match Store::open(dirs) {
                    Ok(s) => s,
                    Err(e) => return JobResult::Imported(Err(e)),
                };
                let before = intake::media_ids(&store);
                match store.import_playlist(&path) {
                    Ok(report) => match intake::vet_imported_playlist(&store, &before, &report) {
                        Ok(()) => JobResult::Imported(Ok(report)),
                        Err(r) => JobResult::ImportRejected(r),
                    },
                    Err(e) => JobResult::Imported(Err(e)),
                }
            });
        }
    }

    fn export_playlist(&mut self, id: PlaylistId, with_recordings: bool) {
        let Some(name) = self
            .playlist_rows
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
        else {
            return;
        };
        let filter_name = self.i18n.tr("pnl-playlist-filter");
        let filter = file_dialog::Filter {
            name: &filter_name,
            extensions: &[tp_store::PLAYLIST_FILE_EXTENSION],
        };
        let dest = file_dialog::save_file(
            self.owner_hwnd,
            &self.i18n.tr("pnl-export-title"),
            &filter,
            &playlists::default_export_name(&name),
        );
        let dest = match dest {
            Ok(Some(dest)) => dest,
            Ok(None) => return,
            Err(e) => return self.file_dialog_failed(&e),
        };
        let mode = if with_recordings {
            ExportMode::WithRecordings
        } else {
            ExportMode::ModificationsOnly
        };
        self.message = None;
        self.spawn_job(move |dirs| {
            JobResult::Exported(
                Store::open(dirs)
                    .and_then(|store| store.export_playlist(id, &dest, mode))
                    .map(|report| (name, report)),
            )
        });
    }

    fn apply_dialog_result(&mut self, result: DialogResult) {
        match result {
            DialogResult::Pending => {}
            DialogResult::Cancelled => self.dialog = None,
            DialogResult::Prompt { kind, text } => {
                self.dialog = None;
                self.apply_prompt(kind, &text);
            }
            DialogResult::DeletePlaylist(id) => {
                self.dialog = None;
                self.delete_playlist(id);
            }
            DialogResult::RemoveMedia {
                file,
                clear_history,
            } => {
                self.dialog = None;
                self.remove_from_library(file, clear_history);
            }
            DialogResult::Export {
                id,
                with_recordings,
            } => {
                self.dialog = None;
                self.export_playlist(id, with_recordings);
            }
        }
    }

    fn apply_prompt(&mut self, kind: PromptKind, text: &str) {
        match kind {
            PromptKind::SaveAs => {
                let panel = self.session.files.panel.clone();
                let source = self.playlist();
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match ops::save_playlist_as(store, source, &panel, text) {
                    Ok((id, report)) => {
                        self.refresh_playlists();
                        self.open_playlist(Some(id));
                        self.report_save_as(&report);
                    }
                    Err(e) => self.store_error(&e),
                }
            }
            PromptKind::NewPlaylistFor(file) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                let created = store.create_playlist(text);
                match created {
                    Ok(id) => {
                        self.refresh_playlists();
                        self.send_to(file, id);
                    }
                    Err(e) => self.store_error(&e),
                }
            }
            PromptKind::RenamePlaylist(id) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match store.rename_playlist(id, text) {
                    Ok(_) => {
                        self.refresh_playlists();
                        self.refresh_history();
                    }
                    Err(e) => self.store_error(&e),
                }
            }
            PromptKind::RenameFile(file) => {
                // Nazwa należy do pozycji playlisty – plik bez pozycji dostaje ją teraz.
                let Some((_, item)) = self.ensure_item_for(file.media, file.item) else {
                    return;
                };
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match ops::rename_item(store, item, files::clean_title(text)) {
                    Ok(_) => {
                        self.refresh_panel();
                        self.refresh_history();
                    }
                    Err(e) => self.store_error(&e),
                }
            }
            PromptKind::RenameDetailList(id) => self.rename_list(id, text),
        }
    }

    /// Przeciągnięte pliki oraz skróty klawiszowe i pilot (tabela w `controls::actions`).
    /// Obsłużone klawisze są usuwane z wejścia, żeby egui nie użyło ich do zmiany fokusu.
    fn handle_input(&mut self, ctx: &egui::Context, input: &ControlInput) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        self.add_paths(dropped, true);
        // Okno dialogowe albo pole tekstowe (długość pauzy, opis znacznika) ma pierwszeństwo.
        // Ustawienia czekają na klawisz pilota – skróty programu wyłączone.
        if self.dialog.is_some() || ctx.egui_wants_keyboard_input() || self.settings.is_capturing()
        {
            return;
        }
        let actions: Vec<Action> = ctx.input_mut(|i| {
            let matched = match_events(&self.keymap, &i.events);
            let mut idx: Vec<usize> = matched.iter().map(|(n, _)| *n).collect();
            idx.sort_unstable_by(|a, b| b.cmp(a));
            for n in idx {
                i.events.remove(n);
            }
            matched.into_iter().map(|(_, a)| a).collect()
        });
        for action in actions {
            self.perform(action, input);
        }
    }

    /// Przełącza układ w locie. Plik, pozycja, zoom, podgląd auto-podziału, linia
    /// szczegółowa i historia zostają; przerywane są tylko otwarte pola edycji, gdy nowy
    /// układ nie ma narzędzi edycji.
    fn set_layout(&mut self, kind: LayoutKind) {
        if kind == self.layout {
            return;
        }
        self.layout = kind;
        self.session.ui.layout = Some(kind.id().to_owned());
        self.drawer_open = false;
        if !kind.editing_tools() {
            if let Some(file) = self.file.as_mut() {
                file.view.cancel_edit();
            }
            self.line.cancel();
            self.marker_strip.cancel();
        }
        self.ctx.request_repaint();
    }

    /// Zmienia tryb lub akcent motywu w locie i zapisuje wybór w sesji.
    fn set_theme(&mut self, mode: Mode, accent: Accent) {
        if mode == self.theme.preference && accent == self.theme.accent {
            return;
        }
        self.theme = Theme::resolve(mode, accent, self.ctx.system_theme());
        self.theme.apply(&self.ctx);
        self.session.ui.mode = Some(mode.id().to_owned());
        self.session.ui.theme = Some(accent.id().to_owned());
        self.ctx.request_repaint();
    }

    /// Tryb „Systemowy”: gdy Windows zmieni jasny/ciemny, przebuduj motyw (tylko przy zmianie).
    fn follow_system_theme(&mut self) {
        if self.theme.preference != Mode::System {
            return;
        }
        let mode = Mode::System.resolve(self.ctx.system_theme());
        if mode != self.theme.mode {
            self.theme = Theme::resolve(Mode::System, self.theme.accent, self.ctx.system_theme());
            self.theme.apply(&self.ctx);
            self.ctx.request_repaint();
        }
    }

    /// Zmienia język w locie i zapisuje wybór w sesji.
    fn set_language(&mut self, lang: Language) {
        self.i18n.set_language(lang);
        self.session.ui.language = Some(lang.code().to_owned());
        // Wiersze list mogą zawierać przetłumaczone teksty – odśwież je.
        self.refresh_playlists();
        self.refresh_panel();
        self.refresh_history();
        self.ctx.request_repaint();
    }

    fn apply_banner_event(&mut self, ctx: &egui::Context, ev: BannerEvent) {
        match ev {
            BannerEvent::Dismiss(id) => self.update.dismiss(id, self.store.as_ref()),
            BannerEvent::RollBack => {
                self.update.request_roll_back();
            }
            BannerEvent::Install => self.update.install(),
            BannerEvent::Restart => self.restart(ctx),
        }
    }

    /// Okno „Wróć do poprzedniej wersji”; po potwierdzeniu zmiana `current.json`
    /// i ponowne uruchomienie przez launcher (dane przywraca starsza wersja przy starcie).
    fn show_roll_back_confirm(&mut self, ctx: &egui::Context) {
        let Some(target) = self.update.pending_confirm().cloned() else {
            return;
        };
        match crate::update::view::show_confirm(ctx, &target, &self.i18n) {
            Some(true) => match self.update.roll_back() {
                Ok(_) => self.restart(ctx),
                Err(e) => self.update_state_error(&e),
            },
            Some(false) => self.update.cancel_roll_back(),
            None => {}
        }
    }

    /// Dymki na wysokości listy „Wczytane pliki” (bez układu – u dołu okna); następna
    /// klatka tylko na start zanikania i w jego trakcie.
    fn paint_toast(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let place = self
            .toast_place
            .unwrap_or_else(|| ToastPlace::window(ctx.content_rect()));
        self.toasts.paint(ctx, place, now);
        if let Some(after) = self.toasts.next_repaint(now) {
            ctx.request_repaint_after(after);
        }
    }

    /// Zamyka okno i uruchamia program ponownie przez launcher (`on_exit`).
    fn restart(&mut self, ctx: &egui::Context) {
        if self.update.prepare_restart() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn update_state_error(&mut self, e: &StateChangeError) {
        match e {
            StateChangeError::NotManaged => {}
            StateChangeError::NotAllowed => {
                self.message = Some(self.i18n.tr("set-auto-update-admin"));
            }
            StateChangeError::Changed => {
                self.message = Some(self.i18n.tr("upd-err-changed"));
            }
            StateChangeError::Store(detail) => self.error("upd-err-state", None, detail),
        }
    }

    /// Pierwsza klatka: zapamiętany rozmiar, położenie i maksymalizacja okna (P3-W5).
    fn restore_window(&mut self, ctx: &egui::Context) {
        if self.window_restored {
            return;
        }
        let Some(hwnd) = self.owner_hwnd else {
            return;
        };
        self.window_restored = true;
        if let Some(g) = self.session.window {
            if window_state::apply(hwnd, &g) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        }
    }

    /// „Dodaj pliki”. W trakcie innego zadania wybrane pliki trafiają do kolejki.
    fn pick_files(&mut self) {
        let filter_name = self.i18n.tr("app-file-filter");
        let filter = file_dialog::Filter {
            name: &filter_name,
            extensions: &AUDIO_EXTENSIONS,
        };
        match file_dialog::open_files(
            self.owner_hwnd,
            &self.i18n.tr("pnl-add-title"),
            &filter,
            true,
        ) {
            Ok(paths) if !paths.is_empty() => {
                // Pierwszy dodany plik otwieramy tylko wtedy, gdy nic jeszcze nie jest otwarte.
                let open = self.file.is_none() && self.loading.is_none();
                self.add_paths(paths, open);
            }
            Ok(_) => {}
            Err(e) => self.file_dialog_failed(&e),
        }
    }

    /// Okno plików nie zadziałało (błąd COM): wpis w `logs\app.log` i komunikat na pasku.
    fn file_dialog_failed(&mut self, e: &file_dialog::DialogError) {
        crate::fonts::write_log(
            self.dirs.as_ref().map(DataDir::logs_dir).as_deref(),
            &[format!("okno plików: {e}")],
        );
        self.message = Some(self.i18n.tr("err-file-dialog"));
    }
}

/// HWND okna eframe (właściciel okien plików); `None`, gdy uchwytu nie ma.
fn window_hwnd(frame: &eframe::Frame) -> file_dialog::Owner {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Import plików do biblioteki (wątek w tle). Pierwszy błąd jest zgłaszany po zakończeniu.
fn import_paths(dirs: DataDir, paths: &[PathBuf], open: bool) -> JobResult {
    let store = match Store::open(dirs) {
        Ok(s) => s,
        Err(e) => {
            return JobResult::Added {
                media: Vec::new(),
                error: Some(LoadError::other(e)),
                skipped: 0,
                open,
            }
        }
    };
    // Każdy plik sprawdzany przed kopiowaniem do biblioteki (P3-W4).
    let (media, rejected) = intake::import_files(&store, paths);
    let error = rejected.first().map(|(path, r)| match r {
        Rejected::Video => LoadError::Video,
        Rejected::Unsupported(ext) => LoadError::Unsupported(ext.clone()),
        Rejected::Unreadable(e) => LoadError::Other {
            name: Some(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
            detail: e.clone(),
        },
    });
    JobResult::Added {
        media,
        error,
        skipped: rejected.len(),
        open,
    }
}

/// Analiza nagrania z biblioteki: cache widma (z dysku albo nowy) i czas trwania w bazie.
fn load_in_background(dirs: DataDir, media: MediaRecord) -> Result<Loaded, LoadError> {
    let store = Store::open(dirs).map_err(LoadError::other)?;
    let path = store.media_path(&media);
    let peaks_path = store.peaks_path(&media);
    let peaks = match PeakCache::load(&peaks_path) {
        Ok(p) => p,
        Err(_) => {
            let p = PeakCache::analyze_file(&path).map_err(|e| match e {
                DecodeError::VideoNotSupported => LoadError::Video,
                DecodeError::UnsupportedFormat(ext) => LoadError::Unsupported(ext),
                e => LoadError::other(e),
            })?;
            // Cache można odtworzyć – błąd zapisu nie przerywa otwierania.
            let _ = p.save(&peaks_path);
            p
        }
    };
    if media.info.is_none() {
        let channels = tp_audio::open(&path)
            .map(|s| s.info().channels)
            .unwrap_or(1);
        let _ = store.set_media_info(
            media.id,
            MediaInfo {
                duration_ms: (peaks.duration_secs() * 1000.0).round() as u64,
                sample_rate: peaks.sample_rate(),
                channels,
            },
        );
    }
    Ok(Loaded { media, path, peaks })
}

impl eframe::App for TeacherPlayApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.sync_session();
        if let (Some(store), Some(autosave)) = (self.store.as_mut(), self.autosave.as_mut()) {
            let _ = autosave.flush_on_exit(store, &self.session);
        }
        // Ponowne uruchomienie (nowa wersja albo powrót do poprzedniej): baza zamknięta
        // przed startem launchera – starsza wersja może przy starcie podmienić plik bazy.
        self.store = None;
        self.update.launch_restart();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.owner_hwnd.is_none() {
            self.owner_hwnd = window_hwnd(frame);
        }
        self.restore_window(&ctx);
        // Czas dymków płynie tylko przy widocznym oknie (D4): raport z długiego importu przy
        // zminimalizowanym oknie czeka na powrót okna.
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.toasts.set_window_visible(!minimized, Instant::now());
        self.follow_system_theme();
        self.poll_loading();
        self.poll_job();
        for ev in self.player.take_events() {
            if let tp_audio::PlayerEvent::DecodeError(e) = ev {
                let name = self.current_name();
                self.error("err-open-file", name.as_deref(), e);
            }
        }
        let status = self.player.status();
        let input = self.control_input(&status);
        self.handle_input(&ctx, &input);
        // Skrót mógł zmienić stan (np. tempo, przeskok) – pasek rysujemy z aktualnym.
        let status = self.player.status();
        let input = self.control_input(&status);
        let playing = status.state == PlaybackState::Playing;
        // Położenie interpolowane między odczytami z silnika: z tego jednego statusu biorą
        // je kursor widma, kursor linii szczegółowej i licznik czasu (uwaga 7, §13).
        let status = self.smooth_status(&status);
        let mut fe = views::FrameEvents::default();
        self.draw_layout(ui, &status, &input, &mut fe);

        if std::mem::take(&mut fe.open_settings) {
            self.settings.toggle();
        }
        let update_settings = self.update.settings();
        let controls = ControlSettings {
            keymap: &self.keymap,
            jump_base: self.jump_base,
        };
        let settings_events = self.settings.show(
            &ctx,
            self.layout,
            &self.theme,
            &self.i18n,
            &update_settings,
            &controls,
        );
        for ev in settings_events {
            match ev {
                SettingsEvent::SetLayout(kind) => self.set_layout(kind),
                SettingsEvent::SetMode(mode) => self.set_theme(mode, self.theme.accent),
                SettingsEvent::SetAccent(accent) => self.set_theme(self.theme.preference, accent),
                SettingsEvent::SetLanguage(lang) => self.set_language(lang),
                SettingsEvent::SetAutoUpdate(on) => {
                    if let Err(e) = self.update.set_auto_update(on) {
                        self.update_state_error(&e);
                    }
                }
                SettingsEvent::RollBack => {
                    self.update.request_roll_back();
                }
                SettingsEvent::RestartNow => self.restart(&ctx),
                SettingsEvent::CheckUpdates => {
                    self.update.check_now();
                }
                SettingsEvent::OpenLink(link) => {
                    crate::about::open(link, self.update.launch_context());
                }
                SettingsEvent::SetJumpBase(base) => {
                    self.jump_base = base;
                    self.session.ui.jump_base = Some(base.id().to_owned());
                }
                SettingsEvent::AddRemoteKey { action, key, mods } => {
                    let mut keys: Vec<_> = self
                        .keymap
                        .remote_for(action)
                        .iter()
                        .map(|b| (b.key, b.mods))
                        .collect();
                    keys.push((key, mods));
                    self.keymap.set_remote(action, &keys);
                    self.session.ui.remote_keys = self.keymap.remote_overrides();
                }
                SettingsEvent::ClearRemoteKeys(action) => {
                    self.keymap.set_remote(action, &[]);
                    self.session.ui.remote_keys = self.keymap.remote_overrides();
                }
                SettingsEvent::ResetRemoteKeys => {
                    self.keymap = Keymap::default();
                    self.session.ui.remote_keys.clear();
                }
            }
        }
        for ev in std::mem::take(&mut fe.banner) {
            self.apply_banner_event(&ctx, ev);
        }
        self.show_roll_back_confirm(&ctx);
        let views::FrameEvents {
            wave: events,
            markers: marker_events,
            line: line_events,
            lists: lists_events,
            show_detail,
            bar: bar_events,
            split: split_events,
            files: files_events,
            playlists: playlists_events,
            ..
        } = fe;
        for ev in events {
            self.apply_event(ev);
        }
        for ev in marker_events {
            self.apply_marker_event(ev);
        }
        for ev in line_events {
            self.apply_line_event(ev);
        }
        for ev in lists_events {
            self.apply_lists_event(ev);
        }
        if show_detail {
            self.detail_closed = false;
        }
        for ev in bar_events {
            match ev {
                BarEvent::Action(a) => self.perform(a, &input),
                BarEvent::SetTempo(t) => self.set_tempo(t),
                BarEvent::SetSilence(c) => self.set_silence(c),
            }
        }
        for ev in split_events {
            self.apply_split_event(ev);
        }
        for ev in files_events {
            self.apply_files_event(ev);
        }
        for ev in playlists_events {
            self.apply_playlists_event(ev);
        }
        let dialog_result = match self.dialog.as_mut() {
            Some(d) => show_dialog(&ctx, d, &self.i18n),
            None => DialogResult::Pending,
        };
        self.apply_dialog_result(dialog_result);
        self.paint_toast(&ctx);
        self.save_session(&ctx);
        if std::mem::take(&mut self.open_requested) {
            self.pick_files();
        }
        // Podczas odtwarzania odświeżanie co klatkę (tempo ekranu, vsync) – kursor i licznik
        // płynnie; w spoczynku żadnych klatek bez zmian (0% CPU).
        if playing {
            let now = Instant::now();
            let size = ctx.content_rect().size();
            if size != self.last_size {
                self.last_size = size;
                self.resized_at = Some(now);
            }
            // Tylko z rendererem zapasowym glow (OpenGL): w trakcie zmiany rozmiaru okna
            // (maksymalizacja, przeciąganie krawędzi) bez dodatkowych klatek – każdą nową
            // wielkość i tak rysuje zdarzenie zmiany rozmiaru, a kolejne klatki w tym czasie
            // trafiają na blokady sterownika OpenGL (§13, uwaga 8). wgpu (DirectX 12) ich nie
            // ma, więc rysuje co klatkę (próba wgpu, PROGRESS.md).
            if frame.gl().is_some() && self.resized_at.is_some_and(|t| now - t < RESIZE_CALM) {
                ctx.request_repaint_after(RESIZE_REPAINT);
            } else {
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod error_text_tests {
    use super::*;

    /// Błąd dekodera (np. zła częstotliwość z nagłówka) nie pokazuje angielskiego opisu –
    /// tylko przetłumaczony komunikat z nazwą pliku; wideo ma osobny komunikat.
    #[test]
    fn blad_otwarcia_bez_tekstu_technicznego() {
        let codec =
            DecodeError::Codec("unsupported sample rate 0 Hz (damaged file header?)".into());
        let technical = codec.to_string();
        for lang in Language::ALL {
            let i18n = I18n::new(lang);
            let with_name = LoadError::Other {
                name: Some("lekcja 1.mp3".into()),
                detail: technical.clone(),
            };
            let text = load_error_text(&i18n, &with_name);
            assert!(text.contains("lekcja 1.mp3"), "{lang:?}: {text}");
            assert!(
                !text.contains("sample rate") && !text.contains("decoding"),
                "{text}"
            );
            let without = load_error_text(&i18n, &LoadError::other(&codec));
            assert!(
                without.contains(&i18n.tr("err-see-log")),
                "{lang:?}: {without}"
            );
            assert!(!without.contains("sample rate"), "{without}");
            assert_eq!(
                load_error_text(&i18n, &LoadError::Video),
                i18n.tr("err-video-not-supported")
            );
            // Eksport za duży (D1): czytelny komunikat zamiast „Błąd playlisty”.
            let too_large = tp_store::Error::PlaylistFileTooLarge("playlist.json");
            let export = known_store_error(&i18n, &too_large, StoreOp::Export).unwrap();
            assert_eq!(export, i18n.tr("pnl-err-export-too-large"));
            let import = known_store_error(&i18n, &too_large, StoreOp::Import).unwrap();
            assert_eq!(import, i18n.tr("pnl-err-import-too-large"));
            for t in [&export, &import] {
                assert!(
                    !t.contains("playlist.json")
                        && !t.contains('{')
                        && t != &i18n.tr("pnl-err-playlist"),
                    "{lang:?}: {t}"
                );
            }
            assert_ne!(export, import);
            assert!(known_store_error(&i18n, &too_large, StoreOp::Other).is_none());
            for key in ["err-data", "err-edit", "pnl-err-playlist", "upd-err-state"] {
                let t = user_error(&i18n, key, None);
                assert!(
                    t.contains(&i18n.tr("err-see-log")) && !t.contains('{'),
                    "{t}"
                );
            }
        }
    }
}
