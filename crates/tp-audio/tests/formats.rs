//! Test dekodowania 6 formatów na syntetycznych plikach z `tests/fixtures`
//! (wygenerowane przez `cargo run -p tp-audio --example gen_fixtures`).
//! Sygnał: 0,25 s ciszy, 1 s sinusa 440 Hz (amplituda 0,5), 0,25 s ciszy, 44,1 kHz.

use std::path::{Path, PathBuf};

use tp_audio::{decode_all, open, open_with, AudioFormat, Backend, PeakCache};

const EXPECTED_SECS: f64 = 1.5;
/// Stratne kodery dodają opóźnienie/wypełnienie (np. AAC 2112 ramek).
const DURATION_TOLERANCE: f64 = 0.12;
const TONE_RMS: f32 = 0.5 / std::f32::consts::SQRT_2;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Sprawdza długość, częstotliwość i obwiednię RMS: cisza – dźwięk – cisza.
fn check(name: &str, expected_backend: Backend, channels: u16) {
    let path = fixture(name);
    let stream = open(&path).unwrap_or_else(|e| panic!("{name}: open: {e}"));
    let info = stream.info().clone();
    assert_eq!(info.backend, expected_backend, "{name}");
    assert_eq!(info.sample_rate, 44_100, "{name}");
    assert_eq!(info.channels, channels, "{name}");
    assert_eq!(info.format, AudioFormat::from_path(&path).unwrap());
    drop(stream);

    let audio = decode_all(&path).unwrap_or_else(|e| panic!("{name}: decode: {e}"));
    let secs = audio.duration_secs();
    assert!(
        (secs - EXPECTED_SECS).abs() < DURATION_TOLERANCE,
        "{name}: długość {secs:.3} s"
    );

    let cache = PeakCache::analyze_file(&path).unwrap();
    assert_eq!(cache.total_frames() as usize, audio.frames(), "{name}");
    let rms: Vec<f32> = cache.rms().collect();
    let at = |s: f64| rms[(s / cache.window_secs()) as usize];
    // Środek ciszy na początku i na końcu, środek tonu.
    assert!(at(0.1) < 0.01, "{name}: cisza na początku, rms {}", at(0.1));
    assert!(at(1.42) < 0.01, "{name}: cisza na końcu, rms {}", at(1.42));
    let mid = at(0.75);
    assert!((mid - TONE_RMS).abs() < 0.04, "{name}: rms tonu {mid}");
}

#[test]
fn format_wav() {
    check("tone.wav", Backend::Symphonia, 2);
}

#[test]
fn format_flac() {
    check("tone.flac", Backend::Symphonia, 1);
}

#[test]
fn format_ogg() {
    check("tone.ogg", Backend::Symphonia, 1);
}

#[test]
fn format_mp3() {
    check("tone.mp3", Backend::Symphonia, 1);
}

#[test]
fn format_m4a() {
    check("tone.m4a", Backend::Symphonia, 1);
}

#[cfg(windows)]
#[test]
fn format_wma() {
    check("tone.wma", Backend::MediaFoundation, 1);
}

/// Media Foundation jako dekoder awaryjny radzi sobie też z MP3 i M4A.
#[cfg(windows)]
#[test]
fn media_foundation_awaryjnie() {
    for name in ["tone.mp3", "tone.m4a"] {
        let mut s = open_with(&fixture(name), Backend::MediaFoundation).unwrap();
        assert_eq!(s.info().backend, Backend::MediaFoundation);
        let a = tp_audio::read_to_end(s.as_mut()).unwrap();
        assert!(
            (a.duration_secs() - EXPECTED_SECS).abs() < DURATION_TOLERANCE,
            "{name}"
        );
    }
}

/// Przewijanie: po seek do środka tonu pierwsza porcja ma sygnał, pozycja się zgadza.
#[test]
fn przewijanie_wszystkie_formaty() {
    let mut names = vec!["tone.wav", "tone.flac", "tone.ogg", "tone.mp3", "tone.m4a"];
    if cfg!(windows) {
        names.push("tone.wma");
    }
    for name in names {
        let mut s = open(&fixture(name)).unwrap();
        let ch = usize::from(s.info().channels);
        let target = 44_100 * 3 / 4; // 0,75 s
        s.seek(target).unwrap();
        assert_eq!(s.position(), target, "{name}");
        let mut buf = Vec::new();
        let frames = s.read_chunk(&mut buf).unwrap();
        assert!(frames > 0, "{name}");
        assert_eq!(buf.len(), frames * ch);
        let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(
            peak > 0.3,
            "{name}: po przewinięciu brak sygnału (peak {peak})"
        );
        assert_eq!(s.position(), target + frames as u64, "{name}");

        // Za koniec -> koniec strumienia; powrót na początek -> cisza.
        s.seek(10 * 44_100).unwrap();
        assert_eq!(s.read_chunk(&mut buf).unwrap(), 0, "{name}");
        s.seek(0).unwrap();
        let frames = s.read_chunk(&mut buf).unwrap();
        assert!(frames > 0, "{name}");
        let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(
            peak < 0.05,
            "{name}: początek powinien być cichy (peak {peak})"
        );
    }
}

#[test]
fn wideo_odrzucone() {
    let err = open(Path::new("lekcja.mp4")).err().unwrap();
    assert!(matches!(err, tp_audio::DecodeError::VideoNotSupported));
}

#[test]
fn uszkodzony_plik_daje_blad_a_nie_panike() {
    let dir = std::env::temp_dir().join(format!("tp-audio-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("smieci.mp3");
    std::fs::write(&path, [0x13u8; 4096]).unwrap();
    assert!(decode_all(&path).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
