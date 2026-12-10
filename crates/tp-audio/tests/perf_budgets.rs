//! Budżety wydajności silnika odtwarzania (PLAN.md §3.5, §8 „cel < 50 ms”) – osobny przebieg
//! pomiarowy, **nie** część `cargo test --workspace` (wszystkie testy mają `#[ignore]`):
//! wynik zależy od obciążenia procesora i sprzętu, a nie od poprawności kodu. Poprawność
//! przeskoków, tempa i pauz sprawdza `engine_player.rs` (stabilnie, także w CI).
//!
//! Uruchomienie (najlepiej w release, bez innych obciążeń):
//! `cargo test -p tp-audio --release --test perf_budgets -- --ignored --nocapture --test-threads=1`
//! albo cały komplet: `scripts\perf-budgets.ps1`.
//!
//! Każdy pomiar wypisuje wiersz `PERF|<budżet>|<wartość>|<jednostka>|<limit>|<OK|PRZEKROCZONE>`
//! (zbiera go skrypt), a potem sprawdza limit asercją.

mod common;

use std::f64::consts::PI;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tp_audio::engine::{
    OutputKind, OutputStatus, PlaybackState, Player, PlayerConfig, PlayerEvent, PlayerStatus,
    SeqPos, SeqSegment, VirtualClock,
};
use tp_audio::MemoryStream;
use tp_core::schedule::{Schedule, TimeBase};
use tp_core::silence::{Segment, SegmentKind};

const SR: u32 = 44_100;
const TIMEOUT: Duration = Duration::from_secs(5);
/// Cel z PLAN.md §8: przeskok i „Pomiń pauzę” < 50 ms.
const SEEK_BUDGET_MS: f64 = 50.0;
/// PLAN.md §3.5: CPU w trakcie odtwarzania ≤ 3% (całego procesora, jak w Menedżerze zadań).
const CPU_BUDGET_PCT: f64 = 3.0;
/// PLAN.md §3.5: 0% w bezczynności – dopuszczamy szum pomiaru 0,1% całego procesora.
const IDLE_BUDGET_PCT: f64 = 0.1;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn secs(s: f64) -> u64 {
    (s * f64::from(SR)).round() as u64
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn cores() -> f64 {
    thread::available_parallelism().map_or(1, |n| n.get()) as f64
}

/// Wiersz wyniku dla skryptu i asercja limitu (`lower_is_better`: wartość ≤ limit).
fn report(name: &str, value: f64, unit: &str, limit: f64) -> bool {
    let ok = value <= limit;
    println!(
        "PERF|{name}|{value:.3}|{unit}|{limit}|{}",
        if ok { "OK" } else { "PRZEKROCZONE" }
    );
    ok
}

fn virtual_player(clock: VirtualClock) -> Player {
    Player::with_config(PlayerConfig {
        output: OutputKind::Virtual {
            channels: 2,
            sample_rate: None,
            period_frames: 441, // 10 ms, jak typowy okres WASAPI
            clock,
        },
        ..PlayerConfig::default()
    })
}

/// Mowa-atrapa: dźwięk (440 Hz) i cisza na zmianę po 2 s, 60 s.
fn load_material(p: &mut Player) {
    let total = secs(60.0);
    let samples: Vec<f32> = (0..total)
        .map(|i| {
            if (i / secs(2.0)).is_multiple_of(2) {
                (0.3 * (2.0 * PI * 440.0 * i as f64 / f64::from(SR)).sin()) as f32
            } else {
                0.0
            }
        })
        .collect();
    let segments: Vec<Segment> = (0..30)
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
    p.load_stream(
        Box::new(MemoryStream::new(samples, SR, 1)),
        Schedule::from_segments(&segments, SR, total, &[]),
        0,
    );
}

fn wait_for(p: &mut Player, what: &str, mut cond: impl FnMut(&PlayerStatus) -> bool) {
    let t0 = Instant::now();
    loop {
        let s = p.status();
        if cond(&s) {
            return;
        }
        assert!(t0.elapsed() < TIMEOUT, "nie doczekano się: {what}; {s:?}");
        thread::sleep(Duration::from_millis(2));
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

/// Opóźnienie przeskoku: od polecenia do oddania urządzeniu pierwszej ramki nowego miejsca.
fn seek_latency(p: &mut Player) -> Duration {
    let t0 = Instant::now();
    loop {
        for e in p.take_events() {
            if let PlayerEvent::SeekCompleted { latency } = e {
                return latency;
            }
        }
        assert!(t0.elapsed() < TIMEOUT, "przeskok się nie zakończył");
        thread::sleep(Duration::from_millis(1));
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let i = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[i]
}

/// Czas CPU całego procesu (użytkownik + jądro).
#[cfg(windows)]
fn process_cpu() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: pseudo-uchwyt bieżącego procesu, wskaźniki na lokalne struktury.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) }
        .expect("GetProcessTimes");
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Duration::from_nanos((ticks(k) + ticks(u)) * 100)
}

/// Obciążenie CPU procesu w czasie `d` (procent jednego rdzenia).
#[cfg(windows)]
fn cpu_percent(d: Duration) -> f64 {
    let (c0, t0) = (process_cpu(), Instant::now());
    thread::sleep(d);
    (process_cpu() - c0).as_secs_f64() / t0.elapsed().as_secs_f64() * 100.0
}

/// Przewijanie (przeskok w miejsce, ±5 s), „Pomiń pauzę”, „Pomiń ścieżkę” i „Poprzedni
/// fragment” przy tempach 0,25–2,0× na urządzeniu wirtualnym (okres 10 ms). Mierzone do
/// oddania pierwszej ramki urządzeniu – bez bufora sprzętu (ten dolicza test niżej).
#[test]
#[ignore = "pomiar czasu – scripts\\perf-budgets.ps1"]
fn budzet_opoznienie_przeskoku_urzadzenie_wirtualne() {
    let _serial = serial();
    let mut p = virtual_player(VirtualClock::new());
    load_material(&mut p);
    start_playing(&mut p);

    let mut seek = Vec::new();
    let mut skip = Vec::new();
    let mut worst = (0.0, String::new());
    let mut note = |what: String, d: Duration, into: &mut Vec<f64>| {
        let v = ms(d);
        if v > worst.0 {
            worst = (v, what);
        }
        into.push(v);
    };
    for tempo in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
        p.set_tempo(tempo);
        thread::sleep(Duration::from_millis(150));
        p.take_events();
        for k in 0..6 {
            // Klik na widmie / przewijanie: dowolne miejsce.
            p.seek(secs(1.0 + 9.7 * k as f64));
            note(format!("seek @ {tempo}×"), seek_latency(&mut p), &mut seek);
            p.jump(5.0, TimeBase::Schedule);
            note(format!("+5 s @ {tempo}×"), seek_latency(&mut p), &mut seek);
            p.jump(-5.0, TimeBase::Schedule);
            note(format!("−5 s @ {tempo}×"), seek_latency(&mut p), &mut seek);
        }
        for k in 0..6 {
            // „Pomiń pauzę”: wejście w pauzę (2k+1 … 2k+2 s), przeskok na dźwięk.
            p.seek(secs(4.0 * k as f64 + 3.0));
            seek_latency(&mut p);
            assert!(p.skip_pause(), "pozycja w pauzie");
            note(
                format!("pomiń pauzę @ {tempo}×"),
                seek_latency(&mut p),
                &mut skip,
            );
            p.skip_sound();
            note(
                format!("pomiń ścieżkę @ {tempo}×"),
                seek_latency(&mut p),
                &mut skip,
            );
            p.prev_sound(1.0);
            note(
                format!("poprzedni @ {tempo}×"),
                seek_latency(&mut p),
                &mut skip,
            );
        }
    }
    let underruns = p.status().underruns;
    let mut ok = true;
    for (name, v) in [("przewijanie", &mut seek), ("pomin", &mut skip)] {
        v.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: n={}, mediana {:.1} ms, p95 {:.1} ms, maks. {:.1} ms",
            v.len(),
            percentile(v, 0.5),
            percentile(v, 0.95),
            v[v.len() - 1]
        );
        ok &= report(
            &format!("opoznienie {name} (wirtualne, maks.)"),
            v[v.len() - 1],
            "ms",
            SEEK_BUDGET_MS,
        );
        report(
            &format!("opoznienie {name} (wirtualne, mediana)"),
            percentile(v, 0.5),
            "ms",
            SEEK_BUDGET_MS,
        );
    }
    eprintln!(
        "najgorszy: {} – {:.1} ms; niedobory {underruns}",
        worst.1, worst.0
    );
    assert!(
        ok,
        "przekroczony budżet opóźnienia: {} {:.1} ms",
        worst.1, worst.0
    );
}

/// CPU silnika przy różnych tempach (time-stretch) i w bezczynności, urządzenie wirtualne
/// (zużycie samego silnika, bez interfejsu i sterownika). Limit: ≤ 3% całego procesora.
#[cfg(windows)]
/// Zakresy (zaznaczenie części i pauz) i sekwencja z dwóch plików (44,1 kHz stereo i 48 kHz
/// mono, dłuższa niż pamięć podręczna wczytywania – część przeskoków trafia w miejsca jeszcze
/// niewczytane): start zaznaczenia, przeskok, „Pomiń pauzę”, start od znacznika < 50 ms;
/// pierwszy dźwięk po wczytaniu sekwencji – informacyjnie (limit 100 ms).
#[test]
#[ignore = "pomiar czasu – scripts\\perf-budgets.ps1"]
fn budzet_zakresy_i_sekwencja_urzadzenie_wirtualne() {
    let _serial = serial();
    let mut p = virtual_player(VirtualClock::new());
    load_material(&mut p);
    start_playing(&mut p);

    let mut lat = Vec::new();
    let mut worst = (0.0, String::new());
    let mut note = |what: String, d: Duration| {
        let v = ms(d);
        if v > worst.0 {
            worst = (v, what);
        }
        lat.push(v);
    };
    // Zaznaczenie: części 0, 3, 7 i pauza po części 3 (dźwięk/pauza co 2 s).
    let sel = [
        (secs(0.0), secs(2.0)),
        (secs(12.0), secs(16.0)),
        (secs(28.0), secs(30.0)),
    ];
    for tempo in [0.25, 1.0, 2.0] {
        p.set_tempo(tempo);
        thread::sleep(Duration::from_millis(100));
        p.take_events();
        for k in 0..4 {
            assert!(p.play_ranges_from(&sel, secs(0.5 + 12.0 * f64::from(k % 3))));
            note(
                format!("start zaznaczenia @ {tempo}×"),
                seek_latency(&mut p),
            );
            p.seek(secs(13.0 + 0.3 * f64::from(k)));
            note(
                format!("seek w zaznaczeniu @ {tempo}×"),
                seek_latency(&mut p),
            );
            p.seek(secs(14.5));
            seek_latency(&mut p);
            assert!(p.skip_pause(), "pozycja w zaznaczonej pauzie");
            note(
                format!("pomiń pauzę w zaznaczeniu @ {tempo}×"),
                seek_latency(&mut p),
            );
        }
    }

    // Sekwencja: 10 segmentów po 14 s na przemian z A i B, przerwy 0,5 s (≈ 145 s).
    let dir = common::TempDir::new("perfseq");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    let st: Vec<f32> = common::sine_at(500.0, SR, 0, SR as usize * 90, 0.3)
        .flat_map(|v| [v, v * 0.7])
        .collect();
    common::write_wav(&a, SR, 2, &st);
    common::write_wav(
        &b,
        48_000,
        1,
        &common::sine_at(700.0, 48_000, 0, 48_000 * 90, 0.3).collect::<Vec<_>>(),
    );
    let list: Vec<SeqSegment> = (0..10u64)
        .map(|k| {
            let from = k / 2 * 14 + 2;
            if k % 2 == 0 {
                SeqSegment::file(&a, from * 44_100, (from + 14) * 44_100, 500)
            } else {
                SeqSegment::file(&b, from * 48_000, (from + 14) * 48_000, 500)
            }
            .with_id(k + 1)
        })
        .collect();
    let t0 = Instant::now();
    let layout = p
        .load_sequence(
            &list,
            SeqPos::Source {
                segment: 6,
                frame: 20 * 44_100,
            },
        )
        .expect("sekwencja");
    p.play();
    wait_for(&mut p, "pierwszy dźwięk sekwencji", |s| {
        s.state == PlaybackState::Playing
            && s.position
                > layout.time_of(SeqPos::Source {
                    segment: 6,
                    frame: 20 * 44_100,
                })
    });
    let first = ms(t0.elapsed());
    p.take_events();
    let r = f64::from(layout.sample_rate());
    let mut seq = Vec::new();
    for tempo in [0.5, 1.0, 2.0] {
        p.set_tempo(tempo);
        thread::sleep(Duration::from_millis(100));
        p.take_events();
        for k in 0..10usize {
            // Znacznik w segmencie daleko od bieżącego miejsca.
            let seg = (k * 7 + 3) % 10;
            let e = layout.entries()[seg];
            p.seek_seq(SeqPos::Source {
                segment: seg,
                frame: e.source_start + (e.source_end - e.source_start) / 3,
            });
            let d = seek_latency(&mut p);
            seq.push(ms(d));
            note(format!("znacznik w sekwencji @ {tempo}×"), d);
            // Przerwa po segmencie i „Pomiń pauzę”.
            p.seek(e.end() + (0.2 * r) as u64);
            seek_latency(&mut p);
            assert!(p.skip_pause(), "w przerwie");
            note(
                format!("pomiń pauzę w sekwencji @ {tempo}×"),
                seek_latency(&mut p),
            );
        }
    }
    let underruns = p.status().underruns;
    lat.sort_by(f64::total_cmp);
    seq.sort_by(f64::total_cmp);
    eprintln!(
        "zakresy+sekwencja: n={}, mediana {:.1} ms, p95 {:.1} ms, maks. {:.1} ms; \
         znaczniki w sekwencji: mediana {:.1} ms, maks. {:.1} ms; pierwszy dźwięk {first:.1} ms",
        lat.len(),
        percentile(&lat, 0.5),
        percentile(&lat, 0.95),
        lat[lat.len() - 1],
        percentile(&seq, 0.5),
        seq[seq.len() - 1],
    );
    eprintln!(
        "najgorszy: {} – {:.1} ms; niedobory {underruns}",
        worst.1, worst.0
    );
    let ok = report(
        "opoznienie zakresy i sekwencja (wirtualne, maks.)",
        lat[lat.len() - 1],
        "ms",
        SEEK_BUDGET_MS,
    );
    report(
        "opoznienie zakresy i sekwencja (wirtualne, mediana)",
        percentile(&lat, 0.5),
        "ms",
        SEEK_BUDGET_MS,
    );
    report("pierwszy dzwiek sekwencji (wirtualne)", first, "ms", 100.0);
    assert!(ok, "przekroczony budżet: {} {:.1} ms", worst.1, worst.0);
}

#[test]
#[ignore = "pomiar CPU – scripts\\perf-budgets.ps1"]
fn budzet_cpu_tempo_urzadzenie_wirtualne() {
    let _serial = serial();
    let clock = VirtualClock::new();
    let mut p = virtual_player(clock);
    load_material(&mut p);
    start_playing(&mut p);
    let n = cores();
    let mut ok = true;
    for tempo in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
        p.set_tempo(tempo);
        thread::sleep(Duration::from_millis(300));
        let core = cpu_percent(Duration::from_secs(3));
        eprintln!(
            "tempo {tempo}×: {core:.2}% rdzenia, {:.3}% procesora",
            core / n
        );
        ok &= report(
            &format!("CPU silnika {tempo}x (wirtualne)"),
            core / n,
            "% CPU",
            CPU_BUDGET_PCT,
        );
    }
    p.pause();
    thread::sleep(Duration::from_millis(2500)); // wstrzymanie strumienia po 2 s
    let idle = cpu_percent(Duration::from_secs(3));
    ok &= report(
        "CPU silnika bezczynnosc",
        idle / n,
        "% CPU",
        IDLE_BUDGET_PCT,
    );
    assert_eq!(p.status().underruns, 0, "niedobory podczas pomiaru");
    assert!(ok, "przekroczony budżet CPU");
}

/// Brak niedoborów przy zwykłym odtwarzaniu (wątek renderujący zdąża) – zależy od
/// obciążenia procesora, więc tu, a nie w `engine_player.rs`.
#[test]
#[ignore = "zależy od obciążenia procesora – scripts\\perf-budgets.ps1"]
fn bez_niedoborow_przy_odtwarzaniu() {
    let _serial = serial();
    let clock = VirtualClock::new();
    let mut p = virtual_player(clock.clone());
    load_material(&mut p);
    start_playing(&mut p);
    for tempo in [1.0, 1.5, 0.5, 0.25, 2.0] {
        p.set_tempo(tempo);
        let start = clock.frames();
        let t0 = Instant::now();
        while clock.frames() - start < secs(0.5) {
            assert!(t0.elapsed() < TIMEOUT, "urządzenie wirtualne stoi");
            thread::sleep(Duration::from_millis(1));
        }
    }
    let u = p.status().underruns;
    report("niedobory (wirtualne)", u as f64, "szt.", 0.0);
    assert_eq!(u, 0, "niedobory w trakcie odtwarzania");
}

/// Prawdziwe urządzenie (WASAPI) – gra cyfrową ciszę, więc nic nie słychać. Przeskok do
/// oddania urządzeniu + bufor urządzenia < 50 ms; CPU przy 0,75× i 1,0× oraz w spoczynku.
/// Bez karty dźwiękowej pomiar jest pomijany (wiersz `PERF|…|POMINIETE`).
#[cfg(windows)]
#[test]
#[ignore = "wymaga karty dźwiękowej – scripts\\perf-budgets.ps1"]
fn urzadzenie_rzeczywiste_opoznienie_i_cpu() {
    let _serial = serial();
    let mut p = Player::new();
    let total = secs(120.0);
    let silence = MemoryStream::new(vec![0.0f32; total as usize * 2], SR, 2);
    p.load_stream(Box::new(silence), Schedule::identity(total, SR), 0);
    p.set_tempo(0.75);
    p.play();
    let t0 = Instant::now();
    let no_device = loop {
        let s = p.status();
        if s.output == OutputStatus::NoDevice {
            break true;
        }
        if s.state == PlaybackState::Playing && s.position > 0 {
            break false;
        }
        assert!(t0.elapsed() < TIMEOUT, "brak startu: {s:?}");
        thread::sleep(Duration::from_millis(2));
    };
    if no_device {
        println!("PERF|urzadzenie rzeczywiste|0|-|-|POMINIETE");
        eprintln!("brak urządzenia wyjściowego – pomijam");
        return;
    }
    eprintln!("wyjście: {:?}", p.take_events());
    let mut lats = Vec::new();
    for k in 0..30 {
        p.seek(secs(5.0 + 3.1 * k as f64));
        lats.push(ms(seek_latency(&mut p)));
        thread::sleep(Duration::from_millis(30));
    }
    lats.sort_by(f64::total_cmp);
    let s = p.status();
    let device = s.device_latency.map_or(0.0, ms);
    eprintln!(
        "przeskok (do oddania urządzeniu): mediana {:.1} ms, maks. {:.1} ms; bufor urządzenia {device:.1} ms",
        percentile(&lats, 0.5),
        lats[lats.len() - 1]
    );
    let n = cores();
    let play = cpu_percent(Duration::from_secs(5));
    p.set_tempo(1.0);
    thread::sleep(Duration::from_millis(300));
    let play_1x = cpu_percent(Duration::from_secs(5));
    p.pause();
    thread::sleep(Duration::from_millis(2500)); // wstrzymanie strumienia po 2 s
    let idle = cpu_percent(Duration::from_secs(5));
    eprintln!(
        "CPU (% rdzenia): 0,75× {play:.2}, 1,0× {play_1x:.2}, bezczynność {idle:.3}; {n} wątków; niedobory {}",
        p.status().underruns
    );
    let mut ok = report(
        "przeskok + bufor (karta, maks.)",
        lats[lats.len() - 1] + device,
        "ms",
        SEEK_BUDGET_MS,
    );
    report(
        "przeskok + bufor (karta, mediana)",
        percentile(&lats, 0.5) + device,
        "ms",
        SEEK_BUDGET_MS,
    );
    ok &= report(
        "CPU silnika 0.75x (karta)",
        play / n,
        "% CPU",
        CPU_BUDGET_PCT,
    );
    ok &= report(
        "CPU silnika 1.0x (karta)",
        play_1x / n,
        "% CPU",
        CPU_BUDGET_PCT,
    );
    ok &= report(
        "CPU silnika bezczynnosc (karta)",
        idle / n,
        "% CPU",
        IDLE_BUDGET_PCT,
    );
    assert!(ok, "przekroczony budżet na prawdziwym urządzeniu");
}
