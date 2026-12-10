//! Ręczny test zabezpieczenia DLL (Faza 6): po `harden_dll_search()` (biblioteki ładowane
//! w trakcie działania tylko z System32 – tak startuje `teacherplay-app`) działa
//! dekodowanie WMA przez Media Foundation i wyjście dźwięku WASAPI.
//!
//! ```text
//! cargo test -p tp-app --release --test dll_hardening -- --ignored --nocapture
//! ```
//!
//! Okno OpenGL (glow) sprawdza się, uruchamiając sam program (PROGRESS.md, Faza 6).

#[cfg(windows)]
#[test]
#[ignore = "wymaga karty dźwiękowej (gra cyfrową ciszę, nic nie słychać)"]
fn dzwiek_i_media_foundation_po_ograniczeniu_dll() {
    use std::path::Path;
    use std::time::{Duration, Instant};
    use tp_audio::engine::{OutputStatus, PlaybackState, Player};
    use tp_audio::MemoryStream;
    use tp_core::schedule::Schedule;

    assert!(tp_launcher::client::harden_dll_search());

    // WMA dekoduje systemowa Media Foundation (mfplat.dll i kodeki ładowane dynamicznie).
    let wma = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("tp-audio")
        .join("tests")
        .join("fixtures")
        .join("tone.wma");
    let audio = tp_audio::decode_all(&wma).expect("dekodowanie WMA przez Media Foundation");
    assert!(audio.frames() > 0);

    // WASAPI (cpal): 3 s ciszy na domyślnym urządzeniu.
    let sr = 44_100u32;
    let frames = u64::from(sr) * 3;
    let silence = MemoryStream::new(vec![0.0f32; frames as usize * 2], sr, 2);
    let mut p = Player::new();
    p.load_stream(Box::new(silence), Schedule::identity(frames, sr), 0);
    p.play();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let s = p.status();
        if s.output == OutputStatus::NoDevice {
            eprintln!("brak urządzenia wyjściowego – pomijam część WASAPI");
            return;
        }
        if s.state == PlaybackState::Playing && s.position > u64::from(sr) / 2 {
            eprintln!("wyjście: {:?}, {:?}", s.output, p.take_events());
            break;
        }
        assert!(Instant::now() < deadline, "odtwarzanie nie ruszyło: {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    p.pause();
}
