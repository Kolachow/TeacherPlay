//! Przygotowanie danych do pomiaru budżetów całego programu (PLAN.md §3.5: „RAM w spoczynku
//! ≤ 80 MB z 20 plikami na liście”, CPU w trakcie odtwarzania i w bezczynności, czas startu).
//! Sam pomiar robi `scripts\perf-budgets.ps1` (uruchamia `teacherplay-app.exe` release
//! z `TEACHERPLAY_DATA_DIR`). Test ma `#[ignore]` – nie jest częścią `cargo test --workspace`:
//! `$env:TP_PERF_DATA_DIR = 'D:\DevCache\temp\tp-perf\data'`
//! `cargo test -p tp-app --release --test perf_budgets -- --ignored --nocapture`
//!
//! Katalog danych musi leżeć w katalogu tymczasowym (TEMP = `D:\DevCache\temp`) – test nigdy
//! nie dotyka `%APPDATA%\TeacherPlay`.

use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};

use tp_store::{DataDir, FileRef, MediaId, Store};

const SR: u32 = 44_100;
/// Liczba plików na liście (§3.5).
const FILES: usize = 20;
/// Zaznaczony (otwarty) plik – 10 min, reszta po 30 s.
const LONG_SECS: u32 = 600;
const SHORT_SECS: u32 = 30;

/// WAV mono 16 bit: „mowa” (ton 2 s) i pauzy (1,5 s) na zmianę. Bardzo cicho (ok. −50 dBFS),
/// bo pomiar CPU odtwarza plik na domyślnym urządzeniu.
fn write_wav(path: &Path, secs: u32, freq: f64) {
    let frames = secs * SR;
    let mut pcm = Vec::with_capacity(frames as usize * 2);
    for i in 0..frames {
        let t = f64::from(i) / f64::from(SR);
        let sound = (t % 3.5) < 2.0;
        let s = if sound {
            0.004 * (2.0 * PI * freq * t).sin()
        } else {
            0.0
        };
        pcm.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
    }
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SR.to_le_bytes());
    out.extend_from_slice(&(SR * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(&pcm);
    fs::write(path, out).unwrap();
}

/// Katalog z `TP_PERF_DATA_DIR`, wyłącznie wewnątrz katalogu tymczasowego.
fn target_dir() -> PathBuf {
    let dir = PathBuf::from(
        std::env::var_os("TP_PERF_DATA_DIR").expect("ustaw TP_PERF_DATA_DIR (katalog w TEMP)"),
    );
    let temp = std::env::temp_dir();
    let norm = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    assert!(
        dir.is_absolute() && norm(&dir).starts_with(&norm(&temp)),
        "TP_PERF_DATA_DIR musi leżeć w {temp:?}, jest {dir:?}"
    );
    dir
}

#[test]
#[ignore = "przygotowanie danych pomiaru – scripts\\perf-budgets.ps1"]
fn przygotuj_dane_pomiaru_ram_i_cpu() {
    let root = target_dir();
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    let sources = root.with_file_name(format!(
        "{}-zrodla",
        root.file_name().unwrap().to_string_lossy()
    ));
    fs::create_dir_all(&sources).unwrap();

    let mut store = Store::open(DataDir::new(&root)).unwrap();
    let mut media: Vec<MediaId> = Vec::new();
    for i in 0..FILES {
        let secs = if i == 0 { LONG_SECS } else { SHORT_SECS };
        let src = sources.join(format!("lekcja-{:02}.wav", i + 1));
        // Inna częstotliwość = inna treść = osobne nagranie (biblioteka deduplikuje po SHA-256).
        write_wav(&src, secs, 200.0 + 10.0 * i as f64);
        media.push(store.import_file(&src).unwrap().media.id);
    }
    fs::remove_dir_all(&sources).unwrap();

    let mut session = store.load_session().unwrap().state;
    session.files.panel = media.iter().map(|m| FileRef::media(*m)).collect();
    session.files.selected = Some(FileRef::media(media[0]));
    session.playback.tempo = 0.75; // budżet CPU przy tempie innym niż 1,0×
    store.save_session_on_exit(&session).unwrap();
    assert_eq!(store.list_media().unwrap().len(), FILES);
    println!("PERF_DATA|{}|{FILES}", root.display());
}

/// Po pomiarze odtwarzania (skrypt): pozycja zapisana przy zamknięciu programu – dowód, że
/// odtwarzanie rzeczywiście trwało (skrypt steruje programem klawiszem Spacja).
#[test]
#[ignore = "odczyt po pomiarze – scripts\\perf-budgets.ps1"]
fn odczytaj_pozycje_po_pomiarze() {
    let store = Store::open(DataDir::new(target_dir())).unwrap();
    let restored = store.load_session().unwrap();
    println!(
        "PERF_POS|{}|{}|{}",
        restored.state.playback.position_ms,
        restored.state.playback.tempo,
        restored.previous_run_crashed
    );
}
