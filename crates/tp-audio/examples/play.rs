//! Odsłuch silnika: odtwarza plik w zadanym tempie, wypisuje pauzy wykryte z domyślnymi
//! parametrami i pozwala sprawdzić tempo, przeskoki i modyfikacje pauz na własnych nagraniach.
//!
//! ```text
//! cargo run -p tp-audio --release --example play -- "D:\nagrania\lekcja.mp3" 0,75
//! ```
//!
//! Opcje detekcji (domyślnie jak w programie): `--offset -30` (próg względem głośności, dB),
//! `--floor -60` (najniższy próg, dB), `--min 0.5` (minimalna pauza, s).
//! Polecenia w trakcie odtwarzania – `h` + Enter.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tp_audio::engine::{PlaybackState, Player, PlayerEvent};
use tp_audio::PeakCache;
use tp_core::schedule::{PauseAction, PauseOverride, Schedule, TimeBase};
use tp_core::silence::{LevelEnvelope, Segment, SilenceParams, Threshold};

const HELP: &str = "\
Polecenia (Enter po każdym):
  p albo pusta linia   odtwarzaj / pauza
  t 0,75               tempo 0,25–2,0
  s                    Pomiń pauzę (tylko w trakcie pauzy)
  n / b                następny / poprzedni fragment z dźwiękiem
  +5 / -5              przewiń o sekundy (czas po modyfikacjach pauz)
  g 1:23,5             idź do miejsca w oryginale (m:ss lub sekundy)
  x 3                  pomiń pauzę nr 3 (ponownie – przywróć)
  l 3 2,5              pauza nr 3 trwa 2,5 s
  r 3                  przywróć pauzę nr 3
  i                    stan, opóźnienia
  q                    koniec";

fn main() {
    if let Err(e) = run() {
        eprintln!("Błąd: {e}");
        std::process::exit(1);
    }
}

struct Args {
    path: PathBuf,
    tempo: f64,
    params: SilenceParams,
}

fn parse_num(s: &str) -> Result<f64, String> {
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .map_err(|_| format!("to nie liczba: {s}"))
}

fn parse_args() -> Result<Args, String> {
    let mut path = None;
    let mut tempo = 1.0;
    let mut params = SilenceParams::default();
    let (mut offset, mut floor) = match params.threshold {
        Threshold::Relative {
            offset_db,
            floor_db,
        } => (offset_db, floor_db),
        Threshold::Absolute { db } => (0.0, db),
    };
    let mut it = std::env::args().skip(1);
    let mut positional = 0;
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().ok_or(format!("brak wartości dla {name}"));
        match a.as_str() {
            "--offset" => offset = parse_num(&value("--offset")?)? as f32,
            "--floor" => floor = parse_num(&value("--floor")?)? as f32,
            "--min" => params.min_silence_secs = parse_num(&value("--min")?)?,
            "-h" | "--help" => {
                println!(
                    "Użycie: play <plik> [tempo] [--offset dB] [--floor dB] [--min s]\n\n{HELP}"
                );
                std::process::exit(0);
            }
            _ => {
                match positional {
                    0 => path = Some(PathBuf::from(&a)),
                    1 => tempo = parse_num(&a)?,
                    _ => return Err(format!("nieznany argument: {a}")),
                }
                positional += 1;
            }
        }
    }
    params.threshold = Threshold::Relative {
        offset_db: offset,
        floor_db: floor,
    };
    let path = path.ok_or("Użycie: play <plik> [tempo] (np. play nagranie.mp3 0,75)")?;
    Ok(Args {
        path,
        tempo,
        params,
    })
}

/// Odmiana po „wykryto”: 1 pauzę, 2–4 pauzy, 5+ pauz (12–14 pauz).
fn pauzy(n: usize) -> &'static str {
    match (n % 10, n % 100) {
        _ if n == 1 => "pauzę",
        (2..=4, r) if !(12..=14).contains(&r) => "pauzy",
        _ => "pauz",
    }
}

fn fmt_time(frames: u64, sr: u32) -> String {
    let ms = frames * 1000 / u64::from(sr.max(1));
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

fn secs_str(frames: u64, sr: u32) -> String {
    format!("{:.2} s", frames as f64 / f64::from(sr.max(1))).replace('.', ",")
}

/// „1:23,5” albo „83,5” → sekundy.
fn parse_time(s: &str) -> Result<f64, String> {
    match s.split_once(':') {
        Some((m, rest)) => Ok(parse_num(m)? * 60.0 + parse_num(rest)?),
        None => parse_num(s),
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    println!("Plik: {}", args.path.display());

    // Analiza: cache RMS + detekcja ciszy z domyślnymi parametrami.
    let t0 = Instant::now();
    let cache = PeakCache::analyze_file(&args.path).map_err(|e| e.to_string())?;
    let t_decode = t0.elapsed();
    let t1 = Instant::now();
    let envelope = LevelEnvelope::new(
        cache.rms_db(),
        cache.window_frames(),
        cache.sample_rate(),
        cache.total_frames(),
    );
    let seg = envelope.detect(&args.params);
    let t_detect = t1.elapsed();
    let sr = seg.sample_rate();
    let pauses: Vec<Segment> = seg.pauses().copied().collect();
    println!(
        "Długość {} ({} Hz). Analiza: dekodowanie {:.0} ms, detekcja ciszy {:.1} ms.",
        fmt_time(seg.total_frames(), sr),
        sr,
        t_decode.as_secs_f64() * 1000.0,
        t_detect.as_secs_f64() * 1000.0
    );
    println!(
        "Próg ciszy {:.1} dBFS, minimalna pauza {} s – wykryto {} {}:",
        seg.threshold_db(),
        args.params.min_silence_secs.to_string().replace('.', ","),
        pauses.len(),
        pauzy(pauses.len())
    );
    for (i, p) in pauses.iter().enumerate() {
        println!(
            "  pauza {:>3}: {} – {}  ({})",
            i + 1,
            fmt_time(p.start, sr),
            fmt_time(p.end, sr),
            secs_str(p.len_frames(), sr)
        );
    }

    let mut actions: BTreeMap<usize, PauseAction> = BTreeMap::new();
    let build = |actions: &BTreeMap<usize, PauseAction>| {
        let ov: Vec<PauseOverride> = actions
            .iter()
            .map(|(&n, &a)| PauseOverride::for_segment(&pauses[n - 1], a))
            .collect();
        Schedule::build(&seg, &ov)
    };

    let mut player = Player::new();
    player
        .load(&args.path, build(&actions), 0)
        .map_err(|e| e.to_string())?;
    let tempo = player.set_tempo(args.tempo);
    player.play();
    println!(
        "\nOdtwarzanie, tempo {}×. Wpisz h + Enter, by zobaczyć polecenia.\n",
        tempo.to_string().replace('.', ",")
    );

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let pause_no = |start: u64| pauses.iter().position(|p| p.start == start).map(|i| i + 1);
    let mut last_seg: Option<usize> = None;
    let mut ended = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(line) => {
                let line = line.trim().to_string();
                let mut parts = line.split_whitespace();
                let cmd = parts.next().unwrap_or("");
                let rest: Vec<&str> = parts.collect();
                let arg_pause = |k: usize| -> Option<usize> {
                    let n = rest.get(k)?.parse::<usize>().ok()?;
                    (1..=pauses.len()).contains(&n).then_some(n)
                };
                let mut schedule_changed = false;
                match cmd {
                    "" | "p" => {
                        player.toggle();
                        ended = false;
                    }
                    "t" => match rest.first().map(|s| parse_num(s)) {
                        Some(Ok(t)) => {
                            let t = player.set_tempo(t);
                            println!("tempo {}×", t.to_string().replace('.', ","));
                        }
                        _ => println!("np. t 0,75"),
                    },
                    "s" => {
                        if !player.skip_pause() {
                            println!("(to nie pauza – „Pomiń pauzę” działa tylko w pauzie)");
                        }
                    }
                    "n" => player.skip_sound(),
                    "b" => player.prev_sound(1.0),
                    "g" => match rest.first().map(|s| parse_time(s)) {
                        Some(Ok(t)) => player.seek_source((t * f64::from(sr)) as u64),
                        _ => println!("np. g 1:23,5"),
                    },
                    "x" => match arg_pause(0) {
                        Some(n) => {
                            if actions.get(&n) == Some(&PauseAction::Skip) {
                                actions.remove(&n);
                                println!("pauza {n}: przywrócona");
                            } else {
                                actions.insert(n, PauseAction::Skip);
                                println!("pauza {n}: pominięta");
                            }
                            schedule_changed = true;
                        }
                        None => println!("np. x 3 (pauzy 1–{})", pauses.len()),
                    },
                    "l" => match (arg_pause(0), rest.get(1).map(|s| parse_num(s))) {
                        (Some(n), Some(Ok(s))) if s >= 0.0 => {
                            let ms = (s * 1000.0).round() as u32;
                            actions.insert(n, PauseAction::Length { ms });
                            println!("pauza {n}: {} s", s.to_string().replace('.', ","));
                            schedule_changed = true;
                        }
                        _ => println!("np. l 3 2,5"),
                    },
                    "r" => match arg_pause(0) {
                        Some(n) => {
                            actions.remove(&n);
                            println!("pauza {n}: przywrócona");
                            schedule_changed = true;
                        }
                        None => println!("np. r 3"),
                    },
                    "i" => {
                        let s = player.status();
                        let opt_ms = |d: Option<Duration>| {
                            d.map_or("–".into(), |d| {
                                format!("{:.1} ms", d.as_secs_f64() * 1000.0)
                            })
                        };
                        println!(
                            "{:?}, {} / {} (oryginał {}), tempo {}×, wyjście {:?}, ostatni przeskok {}, bufor urządzenia {}, niedobory {}",
                            s.state,
                            fmt_time(s.position, sr),
                            fmt_time(s.duration, sr),
                            fmt_time(s.source_position, sr),
                            s.tempo.to_string().replace('.', ","),
                            s.output,
                            opt_ms(s.last_seek_latency),
                            opt_ms(s.device_latency),
                            s.underruns
                        );
                    }
                    "h" | "?" => println!("{HELP}"),
                    "q" => break,
                    c if c.starts_with('+') || c.starts_with('-') => match parse_num(c) {
                        Ok(secs) => player.jump(secs, TimeBase::Schedule),
                        Err(e) => println!("{e}"),
                    },
                    _ => println!("Nieznane polecenie. h – pomoc."),
                }
                if schedule_changed {
                    let s = build(&actions);
                    println!(
                        "harmonogram: {} (oryginał {})",
                        fmt_time(s.len(), sr),
                        fmt_time(s.source_frames(), sr)
                    );
                    player.set_schedule(s);
                    last_seg = None;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        for e in player.take_events() {
            match e {
                PlayerEvent::OutputOpened {
                    name,
                    sample_rate,
                    channels,
                    resampled,
                } => println!(
                    "[wyjście] {name}: {sample_rate} Hz, {channels} kan.{}",
                    if resampled {
                        ", z przeliczaniem częstotliwości"
                    } else {
                        ""
                    }
                ),
                PlayerEvent::OutputLost => println!("[wyjście] utracone – ponowne otwieranie…"),
                PlayerEvent::NoDevice => {
                    println!("[wyjście] brak urządzenia – czekam na podłączenie")
                }
                PlayerEvent::OutputError(m) => println!("[wyjście] błąd: {m}"),
                PlayerEvent::DecodeError(m) => println!("[dekoder] {m}"),
                PlayerEvent::SeekCompleted { latency } => {
                    let dev = player.status().device_latency.unwrap_or_default();
                    println!(
                        "[przeskok] {:.1} ms do urządzenia + {:.1} ms bufor urządzenia = {:.1} ms",
                        latency.as_secs_f64() * 1000.0,
                        dev.as_secs_f64() * 1000.0,
                        (latency + dev).as_secs_f64() * 1000.0
                    );
                }
            }
        }

        let st = player.status();
        if st.state == PlaybackState::Ended {
            if !ended {
                println!("Koniec nagrania (p – od początku, q – wyjście).");
                ended = true;
            }
            continue;
        }
        if st.state != PlaybackState::Playing {
            continue;
        }
        let Some(schedule) = player.schedule().cloned() else {
            continue;
        };
        let idx = schedule.segment_index_at(st.position);
        if idx != last_seg {
            last_seg = idx;
            if let Some(s) = idx.map(|i| schedule.segments()[i]) {
                let at = fmt_time(st.position, sr);
                if s.is_pause() {
                    let n = pause_no(s.source.start).map_or("?".into(), |n| n.to_string());
                    let how = if s.is_modified() {
                        format!(
                            "{} → {}",
                            secs_str(s.source.len_frames(), sr),
                            secs_str(s.len, sr)
                        )
                    } else {
                        secs_str(s.len, sr)
                    };
                    println!("{at}  PAUZA {n} ({how})");
                } else {
                    println!(
                        "{at}  dźwięk {} – {}",
                        fmt_time(s.source.start, sr),
                        fmt_time(s.source.end, sr)
                    );
                }
            }
        }
    }
    Ok(())
}
