//! Testy odtwarzacza na urządzeniu wirtualnym (bez karty dźwiękowej): przeskok i „Pomiń
//! pauzę” trafiają w cel, pozycja i tempo, koniec, utrata i brak urządzenia, resampler.
//!
//! Tylko poprawność – stabilne przy obciążonym procesorze (CI). Budżety czasowe (opóźnienie
//! przeskoku < 50 ms, CPU, niedobory) mierzy osobny przebieg `tests\perf_budgets.rs`
//! (`#[ignore]`, `scripts\perf-budgets.ps1`).

use std::f64::consts::PI;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tp_audio::engine::{
    OutputKind, OutputStatus, PlaybackState, Player, PlayerConfig, PlayerEvent, PlayerStatus,
    VirtualClock,
};
use tp_audio::MemoryStream;
use tp_core::schedule::{PauseAction, PauseOverride, Schedule};
use tp_core::silence::{Segment, SegmentKind};

const SR: u32 = 44_100;
const TIMEOUT: Duration = Duration::from_secs(5);

/// Każdy test ma własne wątki renderujący i urządzenia – równoległe testy obciążały się
/// nawzajem (przegląd Fazy 7, D1; na 2-rdzeniowym runnerze CI tym bardziej). Po kolei.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn secs(s: f64) -> u64 {
    (s * f64::from(SR)).round() as u64
}

fn player(sample_rate: Option<u32>) -> Player {
    player_with_clock(sample_rate, VirtualClock::new())
}

fn player_with_clock(sample_rate: Option<u32>, clock: VirtualClock) -> Player {
    Player::with_config(PlayerConfig {
        output: OutputKind::Virtual {
            channels: 2,
            sample_rate,
            period_frames: 441, // 10 ms, jak typowy okres WASAPI
            clock,
        },
        ..PlayerConfig::default()
    })
}

/// Czeka, aż urządzenie wirtualne pobierze `frames` ramek (czas urządzenia, a nie zegar
/// ścienny – przy obciążonym procesorze wątek urządzenia bywa wywłaszczany). Zwraca `false`
/// po `max_wall` (np. urządzenie wstrzymane po długiej pauzie).
fn wait_device(clock: &VirtualClock, frames: u64, max_wall: Duration) -> bool {
    let (start, t0) = (clock.frames(), Instant::now());
    while clock.frames() - start < frames {
        if t0.elapsed() > max_wall {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
    true
}

/// Prędkość pozycji (sekundy nagrania na sekundę urządzenia) w oknie `window_s` czasu
/// urządzenia. Pozycja i licznik ramek są czytane w tej samej chwili (między callbackami).
/// Okno z niedoborem (wątek renderujący nie zdążył – callback oddał ciszę, pozycja stała)
/// jest mierzone od nowa: to błąd pomiaru, nie tempa. Niedobory sprawdza osobny test.
fn measured_speed(p: &mut Player, clock: &VirtualClock, device_rate: u32, window_s: f64) -> f64 {
    const ATTEMPTS: u32 = 10;
    for _ in 0..ATTEMPTS {
        let underruns = p.status().underruns;
        let (f0, a) = clock.sample(|| p.position());
        assert!(
            wait_device(clock, secs_at(window_s, device_rate), TIMEOUT),
            "urządzenie wirtualne stoi"
        );
        let (f1, b) = clock.sample(|| p.position());
        if p.status().underruns != underruns {
            continue;
        }
        let played = (b - a) as f64 / f64::from(SR);
        let speed = played / ((f1 - f0) as f64 / f64::from(device_rate));
        eprintln!("prędkość pozycji: {speed:.4} s/s");
        return speed;
    }
    panic!("{ATTEMPTS} okien pomiaru z niedoborami");
}

/// Dopuszczalny błąd prędkości pozycji. Pomiar zegarem urządzenia jest dokładny co do ramki
/// (zmierzone 1,0000 / 1,5000 / 0,5000 s/s także przy obciążonym procesorze); zapas na
/// przenikanie przy zmianie tempa. Wcześniej (zegar ścienny) 12% nie wystarczało.
const SPEED_TOLERANCE: f64 = 0.02;

fn secs_at(s: f64, rate: u32) -> u64 {
    (s * f64::from(rate)).round() as u64
}

/// Dźwięk (440 Hz) i cisza na zmianę po 2 s: D P D P D (10 s) i odcinki.
fn material() -> (MemoryStream, Vec<Segment>, u64) {
    let total = secs(10.0);
    let samples: Vec<f32> = (0..total)
        .map(|i| {
            let sound = (i / secs(2.0)).is_multiple_of(2);
            if sound {
                (0.3 * (2.0 * PI * 440.0 * i as f64 / f64::from(SR)).sin()) as f32
            } else {
                0.0
            }
        })
        .collect();
    let segments = (0..5)
        .map(|k| Segment {
            kind: if k % 2 == 0 {
                SegmentKind::Sound
            } else {
                SegmentKind::Pause
            },
            start: secs(2.0 * k as f64),
            end: secs(2.0 * (k + 1) as f64),
        })
        .collect();
    (MemoryStream::new(samples, SR, 1), segments, total)
}

fn load(p: &mut Player, overrides: &[PauseOverride]) -> Vec<Segment> {
    let (stream, segs, total) = material();
    p.load_stream(
        Box::new(stream),
        Schedule::from_segments(&segs, SR, total, overrides),
        0,
    );
    segs
}

fn wait_for(
    p: &mut Player,
    what: &str,
    mut cond: impl FnMut(&PlayerStatus) -> bool,
) -> PlayerStatus {
    let t0 = Instant::now();
    loop {
        let s = p.status();
        if cond(&s) {
            return s;
        }
        assert!(
            t0.elapsed() < TIMEOUT,
            "nie doczekano się: {what}; stan {s:?}"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

/// Czeka na zakończenie przeskoku (pierwsza ramka nowego miejsca oddana urządzeniu).
/// Czasu nie sprawdza – to budżet wydajności (`perf_budgets.rs`).
fn wait_seek(p: &mut Player) {
    let t0 = Instant::now();
    loop {
        if p.take_events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::SeekCompleted { .. }))
        {
            return;
        }
        assert!(t0.elapsed() < TIMEOUT, "przeskok się nie zakończył");
        thread::sleep(Duration::from_millis(1));
    }
}

fn start_playing(p: &mut Player) {
    p.play();
    wait_for(p, "start odtwarzania", |s| {
        matches!(s.output, OutputStatus::Ready { .. })
            && s.state == PlaybackState::Playing
            && s.position > 0
    });
    p.take_events();
}

/// Przeskok i „Pomiń pauzę” przy różnych tempach kończą się w docelowym miejscu.
/// Opóźnienie (< 50 ms) mierzy `perf_budgets::budzet_opoznienie_przeskoku_urzadzenie_wirtualne`.
#[test]
fn seek_i_pomin_pauze_trafiaja_w_cel() {
    let _serial = serial();
    let mut p = player(None);
    load(&mut p, &[]);
    start_playing(&mut p);

    for tempo in [1.0, 0.75, 1.5, 0.5] {
        p.set_tempo(tempo);
        for target in [6.3, 1.1, 8.7, 4.4, 0.2] {
            p.seek(secs(target));
            wait_seek(&mut p);
            // Pozycja zaraz po przeskoku – w okolicy celu.
            let pos = p.status().position as f64 / f64::from(SR);
            assert!(
                (target..target + 0.2).contains(&pos),
                "tempo {tempo}: po przeskoku do {target} s pozycja {pos:.3} s"
            );
        }
        // „Pomiń pauzę”: wejdź w pauzę (3,0 s), przeskocz na początek dźwięku (4,0 s).
        p.seek(secs(3.0));
        wait_seek(&mut p);
        assert!(
            p.skip_pause(),
            "pozycja w pauzie, a skip_pause nic nie zrobił"
        );
        wait_seek(&mut p);
        let pos = p.status().position;
        assert!(
            (secs(4.0)..secs(4.2)).contains(&pos),
            "po „Pomiń pauzę” pozycja {pos}"
        );
    }
}

/// Prędkość pozycji mierzona zegarem urządzenia (przegląd Fazy 7, D1: zegar ścienny dawał
/// przy obciążonym procesorze np. 0,70 s/s, bo wątek urządzenia gubił czas).
#[test]
fn pozycja_zgodna_z_tempem_i_pauza_ja_zatrzymuje() {
    let _serial = serial();
    let clock = VirtualClock::new();
    let mut p = player_with_clock(None, clock.clone());
    load(&mut p, &[]);
    start_playing(&mut p);
    for tempo in [1.0, 1.5, 0.5] {
        p.set_tempo(tempo);
        // Nowe tempo dociera przez kolejkę (≤ 90 ms) i przenikanie (20 ms) – w czasie
        // urządzenia, bo to ono zużywa kolejkę.
        assert!(wait_device(&clock, secs(0.2), TIMEOUT));
        let speed = measured_speed(&mut p, &clock, SR, 0.6);
        assert!(
            (speed / tempo - 1.0).abs() < SPEED_TOLERANCE,
            "tempo {tempo}: pozycja przyrasta {speed:.3} s/s"
        );
    }
    p.pause();
    // Wyciszenie trwa 3 ms czasu urządzenia; urządzenie gra dalej ciszę do wstrzymania.
    wait_device(&clock, secs(0.05), Duration::from_secs(1));
    let a = p.status();
    wait_device(&clock, secs(0.3), Duration::from_secs(1));
    let b = p.status();
    assert_eq!(b.state, PlaybackState::Paused);
    assert_eq!(a.position, b.position, "pozycja zmienia się w pauzie");
}

#[test]
fn koniec_nagrania_i_ponowne_odtworzenie() {
    let _serial = serial();
    let mut p = player(None);
    load(&mut p, &[]);
    start_playing(&mut p);
    p.seek(secs(9.8));
    let s = wait_for(&mut p, "koniec", |s| s.state == PlaybackState::Ended);
    assert_eq!(s.position, s.duration);
    p.play(); // od początku
    let s = wait_for(&mut p, "ponowny start", |s| {
        s.state == PlaybackState::Playing
    });
    assert!(
        s.position < secs(0.5),
        "po ponownym starcie pozycja {}",
        s.position
    );
}

#[test]
fn utrata_urzadzenia_i_powrot_w_tym_samym_miejscu() {
    let _serial = serial();
    let mut p = player(None);
    load(&mut p, &[]);
    start_playing(&mut p);
    thread::sleep(Duration::from_millis(300));
    let before = p.status().position;
    p.debug_simulate_output_error();
    let t0 = Instant::now();
    let mut lost = false;
    let mut reopened = false;
    while !(lost && reopened) {
        for e in p.take_events() {
            match e {
                PlayerEvent::OutputLost => lost = true,
                PlayerEvent::OutputOpened { .. } if lost => reopened = true,
                _ => {}
            }
        }
        assert!(t0.elapsed() < TIMEOUT, "brak OutputLost/OutputOpened");
        thread::sleep(Duration::from_millis(2));
    }
    let s = wait_for(&mut p, "dźwięk po powrocie", |s| {
        s.position > before + secs(0.2)
    });
    assert_eq!(s.state, PlaybackState::Playing);
    // Nie wróciło do początku ani nie przeskoczyło dalej niż czas, który minął.
    let elapsed = t0.elapsed().as_secs_f64() + 0.5;
    assert!(s.position <= before + secs(elapsed));
}

#[test]
fn brak_urzadzenia_potem_podlaczenie() {
    let _serial = serial();
    let mut p = player(None);
    p.debug_set_no_device(true);
    load(&mut p, &[]);
    p.play();
    let s = wait_for(&mut p, "stan NoDevice", |s| {
        s.output == OutputStatus::NoDevice
    });
    assert_eq!(s.position, 0);
    assert!(p.take_events().contains(&PlayerEvent::NoDevice));
    p.debug_set_no_device(false); // „podłączono słuchawki”
    wait_for(&mut p, "dźwięk po podłączeniu", |s| {
        matches!(s.output, OutputStatus::Ready { .. }) && s.position > secs(0.1)
    });
}

#[test]
fn wyjscie_48k_z_plikiem_44k_przez_resampler() {
    let _serial = serial();
    let clock = VirtualClock::new();
    let mut p = player_with_clock(Some(48_000), clock.clone());
    load(&mut p, &[]);
    start_playing(&mut p);
    let opened = p.status();
    assert_eq!(
        opened.output,
        OutputStatus::Ready {
            sample_rate: 48_000,
            channels: 2
        }
    );
    // Zegar urządzenia (48 kHz), nie ścienny – jak w teście tempa (D1).
    let speed = measured_speed(&mut p, &clock, 48_000, 0.5);
    assert!(
        (speed - 1.0).abs() < SPEED_TOLERANCE,
        "pozycja przyrasta {speed:.3} s/s"
    );
    p.seek(secs(5.0));
    wait_seek(&mut p);
    let pos = p.status().position;
    assert!((secs(5.0)..secs(5.2)).contains(&pos), "pozycja {pos}");
}

#[test]
fn zmiana_harmonogramu_w_trakcie_bez_przerwy() {
    let _serial = serial();
    let mut p = player(None);
    let segs = load(&mut p, &[]);
    start_playing(&mut p);
    // Gra pierwszy dźwięk; pomijamy pauzę 2–4 s, zanim do niej dojdzie.
    let (stream_total, overrides) = (
        secs(10.0),
        [PauseOverride::for_segment(&segs[1], PauseAction::Skip)],
    );
    let before = p.status().position;
    assert!(before < secs(1.0));
    p.set_schedule(Schedule::from_segments(&segs, SR, stream_total, &overrides));
    let s = p.status();
    assert_eq!(s.duration, secs(8.0));
    assert!(
        s.position >= before,
        "pozycja cofnęła się po zmianie harmonogramu"
    );
    assert!(
        !p.take_events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::SeekCompleted { .. })),
        "zmiana nieodtwarzanego miejsca nie powinna przeskakiwać"
    );
    // Za 2 s harmonogramu słychać już drugi dźwięk (oryginał 4 s +).
    p.seek(secs(1.9));
    wait_seek(&mut p);
    let s = wait_for(&mut p, "minięcie pominiętej pauzy", |s| {
        s.position > secs(2.2)
    });
    assert!(
        s.source_position > secs(4.2),
        "oryginał: {}",
        s.source_position
    );
}
