//! Pełne przywracanie stanu sesji (PLAN.md §3.3). Wszystko w katalogach tymczasowych.

use std::time::{Duration, Instant};

use tp_store::{
    Command, CommandKind, DataDir, DetailFragment, Edit, FileRef, FilesState, ItemId, MediaId,
    MediaInfo, PlaybackState, PlaylistId, RestoreIssue, SessionAutosave, SessionState,
    SilenceState, Store, ThresholdState, UiState, WaveformView, WindowGeometry, AUTOSAVE_DELAY,
};

const DURATION_MS: u64 = 60_000;

struct Fixture {
    store: Store,
    media: MediaId,
    pl: PlaylistId,
    item: ItemId,
    // Ostatnie pole: pola są zwalniane w kolejności deklaracji, więc sklep (otwarta
    // baza SQLite) musi się zamknąć przed usunięciem katalogu tymczasowego (Windows).
    dir: tempfile::TempDir,
}

impl Fixture {
    fn reopen(&mut self) {
        self.store = Store::open(DataDir::new(self.dir.path())).unwrap();
    }
}

fn setup() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(DataDir::new(dir.path())).unwrap();
    let src = dir.path().join("lekcja.mp3");
    std::fs::write(&src, b"ID3 dane testowe").unwrap();
    let media = store.import_file(&src).unwrap().media.id;
    store
        .set_media_info(
            media,
            MediaInfo {
                duration_ms: DURATION_MS,
                sample_rate: 44_100,
                channels: 2,
            },
        )
        .unwrap();
    store
        .conn()
        .execute(
            "INSERT INTO playlist (name, created_at, updated_at) VALUES ('Tydzień 1', 0, 0)",
            [],
        )
        .unwrap();
    let pl = PlaylistId(store.conn().last_insert_rowid());
    let item = store
        .execute(
            pl,
            Command::new(
                CommandKind::ItemAdd,
                Edit::AddItem {
                    media,
                    title: None,
                    index: None,
                    overrides: vec![],
                    markers: vec![],
                },
            ),
        )
        .unwrap()
        .created_items[0];
    Fixture {
        dir,
        store,
        media,
        pl,
        item,
    }
}

fn full_state(f: &Fixture) -> SessionState {
    let file = FileRef::item(f.media, f.item);
    SessionState {
        ui: UiState {
            layout: Some("classic".into()),
            theme: Some("dark".into()),
            mode: Some("teacher".into()),
            language: Some("pl".into()),
            jump_base: Some("original".into()),
            remote_keys: [("play_pause".to_owned(), vec!["Shift+F5".to_owned()])].into(),
        },
        window: Some(WindowGeometry {
            x: -8,
            y: 40,
            width: 1280,
            height: 800,
            maximized: false,
        }),
        open_playlist: Some(f.pl),
        files: FilesState {
            panel: vec![file, FileRef::media(f.media)],
            selected: Some(file),
        },
        playback: PlaybackState {
            position_ms: 12_345,
            tempo: 0.75,
        },
        waveform: WaveformView {
            start_ms: 10_000,
            visible_ms: 5_000,
        },
        detail: Some(DetailFragment { at_ms: 11_000 }),
        silence: SilenceState {
            threshold: ThresholdState::Relative {
                offset_db: -25.0,
                floor_db: -55.0,
            },
            min_silence_ms: 700,
        },
        selection: vec![2_000, 11_500],
    }
}

fn set_raw(store: &Store, key: &str, value: &str) {
    store
        .conn()
        .execute(
            "INSERT OR REPLACE INTO session_state (key, value) VALUES (?1, ?2)",
            [key, value],
        )
        .unwrap();
}

#[test]
fn pierwsze_uruchomienie_daje_stan_domyslny() {
    let f = setup();
    let r = f.store.load_session().unwrap();
    assert!(r.first_run);
    assert!(!r.previous_run_crashed);
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert_eq!(r.state, SessionState::default());
    assert_eq!(r.state.playback.tempo, 1.0);
}

#[test]
fn stan_wraca_po_restarcie_bez_zmian() {
    let mut f = setup();
    let state = full_state(&f);
    f.store.mark_session_running().unwrap();
    f.store.save_session_on_exit(&state).unwrap();
    f.reopen();

    let r = f.store.load_session().unwrap();
    assert!(!r.first_run);
    assert!(!r.previous_run_crashed);
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert_eq!(r.state, state);
}

#[test]
fn awaria_zachowuje_ostatni_autozapis() {
    let mut f = setup();
    let r = f.store.load_session().unwrap();
    f.store.mark_session_running().unwrap();
    let mut autosave = SessionAutosave::new(r.state);

    let t0 = Instant::now();
    let mut state = full_state(&f);
    // Przed upływem opóźnienia nic nie jest zapisywane.
    assert!(!autosave.tick(&mut f.store, &state, t0).unwrap());
    assert!(!autosave
        .tick(&mut f.store, &state, t0 + Duration::from_millis(500))
        .unwrap());
    assert!(!f.store.load_session().unwrap().first_run);
    assert_eq!(
        f.store.load_session().unwrap().state,
        SessionState::default()
    );
    assert!(autosave
        .tick(&mut f.store, &state, t0 + AUTOSAVE_DELAY)
        .unwrap());
    assert!(!autosave.is_dirty());

    // Zmiana pozycji w trakcie odtwarzania, potem „awaria” przed kolejnym zapisem.
    state.playback.position_ms = 13_000;
    let t1 = t0 + Duration::from_secs(2);
    assert!(!autosave.tick(&mut f.store, &state, t1).unwrap());
    let saved_position = 12_345;
    drop(autosave);
    f.reopen();

    let r = f.store.load_session().unwrap();
    assert!(r.previous_run_crashed);
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert_eq!(r.state.playback.position_ms, saved_position);
    assert_eq!(r.state.ui, full_state(&f).ui);

    // Następne poprawne zamknięcie kasuje znacznik awarii.
    f.store.mark_session_running().unwrap();
    SessionAutosave::new(r.state.clone())
        .flush_on_exit(&mut f.store, &state)
        .unwrap();
    f.reopen();
    let r = f.store.load_session().unwrap();
    assert!(!r.previous_run_crashed);
    assert_eq!(r.state.playback.position_ms, 13_000);
}

#[test]
fn ciagle_zmiany_sa_zapisywane_co_opoznienie() {
    let mut f = setup();
    let mut autosave = SessionAutosave::new(SessionState::default());
    let t0 = Instant::now();
    let mut state = SessionState::default();
    let mut saves = 0;
    // 3 s odtwarzania, pozycja zmienia się co klatkę (~16 ms).
    for frame in 0..=187u64 {
        state.playback.position_ms = frame * 16;
        let now = t0 + Duration::from_millis(frame * 16);
        if autosave.tick(&mut f.store, &state, now).unwrap() {
            saves += 1;
        }
    }
    assert!((2..=3).contains(&saves), "zapisów: {saves}");
}

#[test]
fn brakujace_playlisty_pozycje_i_nagrania_sa_pomijane() {
    let mut f = setup();
    let mut state = full_state(&f);
    let missing_media = FileRef::media(MediaId(999));
    state.files.panel.push(missing_media);
    f.store.save_session(&state).unwrap();

    // Pozycja usunięta komendą, playlista usunięta (bez API – bezpośrednio).
    f.store
        .execute(
            f.pl,
            Command::new(CommandKind::ItemRemove, Edit::RemoveItem { item: f.item }),
        )
        .unwrap();
    f.store
        .conn()
        .execute("DELETE FROM playlist WHERE id = ?1", [f.pl.0])
        .unwrap();

    let r = f.store.load_session().unwrap();
    let removed = FileRef::item(f.media, f.item);
    assert_eq!(r.state.open_playlist, None);
    assert_eq!(r.state.files.panel, vec![FileRef::media(f.media)]);
    assert_eq!(r.state.files.selected, None);
    // Bez zaznaczonego pliku pozycja i widok wracają do początku, tempo zostaje.
    assert_eq!(r.state.playback.position_ms, 0);
    assert_eq!(r.state.playback.tempo, 0.75);
    assert_eq!(r.state.waveform, WaveformView::default());
    assert_eq!(r.state.detail, None);
    assert!(r.issues.contains(&RestoreIssue::PlaylistMissing(f.pl)));
    assert!(r.issues.contains(&RestoreIssue::FileMissing(removed)));
    assert!(r.issues.contains(&RestoreIssue::FileMissing(missing_media)));
    assert!(r.issues.contains(&RestoreIssue::SelectionMissing(removed)));
}

#[test]
fn pozycja_niezgodna_z_nagraniem_pozycji_jest_poprawiana() {
    let mut f = setup();
    let mut state = full_state(&f);
    let wrong = FileRef::item(MediaId(999), f.item);
    state.files.selected = Some(wrong);
    state.files.panel = vec![wrong];
    f.store.save_session(&state).unwrap();

    let r = f.store.load_session().unwrap();
    let fixed = FileRef::item(f.media, f.item);
    assert_eq!(r.state.files.selected, Some(fixed));
    assert_eq!(r.state.files.panel, vec![fixed]);
    assert!(r.issues.contains(&RestoreIssue::FileMediaMismatch {
        stored: wrong,
        actual: f.media
    }));
}

#[test]
fn czasy_poza_nagraniem_sa_przycinane() {
    let mut f = setup();
    let mut state = full_state(&f);
    state.playback.position_ms = DURATION_MS + 1;
    state.waveform = WaveformView {
        start_ms: DURATION_MS * 2,
        visible_ms: 1_000,
    };
    state.detail = Some(DetailFragment { at_ms: DURATION_MS });
    state.selection = vec![1_000, DURATION_MS, DURATION_MS + 5];
    f.store.save_session(&state).unwrap();

    let r = f.store.load_session().unwrap();
    // Zaznaczenie: elementy poza nagraniem pominięte, reszta zostaje.
    assert_eq!(r.state.selection, vec![1_000]);
    assert_eq!(r.state.playback.position_ms, 0);
    assert_eq!(r.state.waveform, WaveformView::default());
    assert_eq!(r.state.detail, None);
    assert!(r.issues.contains(&RestoreIssue::PositionOutOfRange {
        position_ms: DURATION_MS + 1,
        duration_ms: DURATION_MS
    }));
    assert!(r.issues.contains(&RestoreIssue::WaveformOutOfRange));
    assert!(r.issues.contains(&RestoreIssue::DetailOutOfRange));
    // Zaznaczenie zostaje.
    assert_eq!(r.state.files.selected, state.files.selected);
}

#[test]
fn bez_dlugosci_nagrania_pozycja_zostaje() {
    let mut f = setup();
    // Nagranie bez analizy (brak długości): pozycji nie da się sprawdzić.
    f.store
        .conn()
        .execute("UPDATE media SET duration_ms = NULL", [])
        .unwrap();
    let mut state = full_state(&f);
    state.playback.position_ms = DURATION_MS * 10;
    f.store.save_session(&state).unwrap();
    let r = f.store.load_session().unwrap();
    assert_eq!(r.state.playback.position_ms, DURATION_MS * 10);
    assert!(r.issues.is_empty(), "{:?}", r.issues);
}

#[test]
fn uszkodzona_sekcja_nie_niszczy_pozostalych() {
    let mut f = setup();
    let state = full_state(&f);
    f.store.save_session(&state).unwrap();
    set_raw(&f.store, "playback", "{\"position_ms\": 12, \"tempo\": ");
    set_raw(&f.store, "window", "nie json");

    let r = f.store.load_session().unwrap();
    assert_eq!(r.state.playback, PlaybackState::default());
    assert_eq!(r.state.window, None);
    assert_eq!(r.state.ui, state.ui);
    assert_eq!(r.state.files, state.files);
    assert_eq!(r.state.silence, state.silence);
    assert!(r.issues.contains(&RestoreIssue::CorruptSection {
        key: "playback".into()
    }));
    assert!(r.issues.contains(&RestoreIssue::CorruptSection {
        key: "window".into()
    }));
}

#[test]
fn czesciowy_zapis_uzupelniany_domyslnymi() {
    let f = setup();
    // Tylko część kluczy i część pól (np. zapis przerwany albo ręcznie zmieniony).
    set_raw(&f.store, "ui", r#"{"theme":"light"}"#);
    set_raw(&f.store, "playback", r#"{"tempo":1.5}"#);

    let r = f.store.load_session().unwrap();
    assert!(!r.first_run);
    assert!(r.previous_run_crashed, "brak znacznika zamknięcia = awaria");
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert_eq!(r.state.ui.theme.as_deref(), Some("light"));
    assert_eq!(r.state.ui.layout, None);
    assert_eq!(r.state.playback.tempo, 1.5);
    assert_eq!(r.state.playback.position_ms, 0);
    assert_eq!(r.state.silence, SilenceState::default());
}

#[test]
fn wartosci_spoza_zakresu_sa_poprawiane() {
    let f = setup();
    set_raw(&f.store, "playback", r#"{"position_ms":0,"tempo":7.3}"#);
    set_raw(
        &f.store,
        "silence",
        r#"{"threshold":{"kind":"absolute","db":-500.0},"min_silence_ms":400}"#,
    );
    set_raw(&f.store, "window", r#"{"x":0,"y":0,"width":5,"height":5}"#);
    // Typ niezgodny (liczba ujemna jako u64) = uszkodzona sekcja.
    set_raw(&f.store, "waveform", r#"{"start_ms":-5}"#);

    let r = f.store.load_session().unwrap();
    assert_eq!(r.state.playback.tempo, 2.0);
    assert_eq!(
        r.state.silence.threshold,
        ThresholdState::Absolute { db: -120.0 }
    );
    assert_eq!(r.state.window, None);
    assert_eq!(r.state.waveform, WaveformView::default());
    assert!(r.issues.contains(&RestoreIssue::InvalidValue {
        field: "playback.tempo"
    }));
    assert!(r
        .issues
        .contains(&RestoreIssue::InvalidValue { field: "window" }));
    assert!(r.issues.contains(&RestoreIssue::CorruptSection {
        key: "waveform".into()
    }));
}

#[test]
fn zapis_nowszej_wersji_czytany_czesciowo() {
    let mut f = setup();
    let state = full_state(&f);
    f.store.save_session_on_exit(&state).unwrap();
    // Nowsza wersja dopisała pola i sekcje, których ta wersja nie zna.
    set_raw(&f.store, "format", "2");
    set_raw(
        &f.store,
        "playback",
        r#"{"position_ms":12345,"tempo":0.75,"loop":true}"#,
    );
    set_raw(&f.store, "future_section", r#"{"x":1}"#);

    let r = f.store.load_session().unwrap();
    assert_eq!(r.issues, vec![RestoreIssue::NewerFormat { found: 2 }]);
    assert_eq!(r.state, state);

    // Zapis tej wersji nie usuwa nieznanych sekcji.
    f.store.save_session(&state).unwrap();
    let kept: i64 = f
        .store
        .conn()
        .query_row(
            "SELECT count(*) FROM session_state WHERE key = 'future_section'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn zapis_starszej_wersji_bez_nowych_pol() {
    let f = setup();
    // Format 1 bez pól dodanych później (np. `maximized`, `item`) i bez klucza `format`.
    set_raw(
        &f.store,
        "window",
        r#"{"x":10,"y":20,"width":800,"height":600}"#,
    );
    set_raw(
        &f.store,
        "files",
        &format!(r#"{{"panel":[{{"media":{}}}]}}"#, f.media.0),
    );
    set_raw(&f.store, "clean_exit", "1");

    let r = f.store.load_session().unwrap();
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert!(!r.previous_run_crashed);
    assert_eq!(
        r.state.window,
        Some(WindowGeometry {
            x: 10,
            y: 20,
            width: 800,
            height: 600,
            maximized: false
        })
    );
    assert_eq!(r.state.files.panel, vec![FileRef::media(f.media)]);
    assert_eq!(r.state.files.selected, None);
}

#[test]
fn nieczytelna_wersja_formatu() {
    let f = setup();
    set_raw(&f.store, "format", "abc");
    let r = f.store.load_session().unwrap();
    assert_eq!(
        r.issues,
        vec![RestoreIssue::UnknownFormat {
            value: "abc".into()
        }]
    );
    assert_eq!(r.state, SessionState::default());
}

#[test]
fn nan_nie_psuje_zapisu() {
    let mut f = setup();
    let mut state = full_state(&f);
    state.playback.tempo = f32::NAN;
    f.store.save_session(&state).unwrap();
    let r = f.store.load_session().unwrap();
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert_eq!(r.state.playback.tempo, 1.0);
    assert_eq!(r.state.playback.position_ms, 12_345);
}

#[test]
fn clear_session_przywraca_pierwsze_uruchomienie() {
    let mut f = setup();
    f.store.save_session(&full_state(&f)).unwrap();
    f.store.clear_session().unwrap();
    assert!(f.store.load_session().unwrap().first_run);
}
