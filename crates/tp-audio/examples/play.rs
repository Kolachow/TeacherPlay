//! Odsłuch silnika: odtwarza plik w zadanym tempie, wypisuje pauzy wykryte z domyślnymi
//! parametrami i pozwala sprawdzić tempo, przeskoki i modyfikacje pauz na własnych nagraniach.
//!
//! ```text
//! cargo run -p tp-audio --release --example play -- "D:\nagrania\lekcja.mp3" 0,75
//! ```
//!
//! Opcje detekcji (domyślnie jak w programie): `--offset -30` (próg względem głośności, dB),
//! `--floor -60` (najniższy próg, dB), `--min 0.5` (minimalna pauza, s).
//! Polecenia w trakcie odtwarzania – `h` + Enter (m.in. `c 3` – zagraj część 3 jak
//! dwuklik, `w c1 p1 c3` – zagraj zaznaczenie części i pauz, `z 1:02 1:10` – zakres).
//!
//! Sekwencja zakresów z kilku nagrań (linia szczegółowa), każdy segment jako
//! `<plik>@<od>-<do>[/<przerwa s>]` (czas w oryginale, m:ss albo sekundy):
//!
//! ```text
//! cargo run -p tp-audio --release --example play -- --seq "D:\a.mp3@0:10-0:25/1,5" "D:\b.wav@3-9" --tempo 0,75
//! ```

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tp_audio::engine::{PlaybackState, Player, PlayerEvent, SeqPos, SeqSegment};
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
  c 3                  zagraj tylko część nr 3 (jak dwuklik) – staje na jej końcu
  w c1 p1 c3 c4        zagraj zaznaczenie: części (cN) i pauzy (pN) w kolejności nagrania
  z 1:02 1:10          zagraj zakres oryginału od–do
  k                    koniec trybu zakresów (gra dalej normalnie)
  i                    stan, opóźnienia
  q                    koniec";

const HELP_SEQ: &str = "\
Polecenia sekwencji (Enter po każdym):
  p albo pusta linia   odtwarzaj / pauza
  t 0,75               tempo 0,25–2,0
  s                    Pomiń pauzę (przerwę po segmencie)
  n / b                następny / poprzedni segment
  +5 / -5              przewiń o sekundy
  g 3 [1,5]            idź do segmentu nr 3 (albo 1,5 s od jego początku) – PLAY od znacznika
  c 3                  zagraj tylko segment nr 3 – staje na jego końcu
  l                    lista segmentów
  d 3                  usuń segment nr 3 (w trakcie odtwarzania)
  a <plik>@<od>-<do>[/<przerwa s>]   dodaj segment na końcu
  m 3 1                przenieś segment nr 3 na miejsce nr 1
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
    /// Tryb sekwencji: segmenty `<plik>@<od>-<do>[/<przerwa s>]`.
    seq: Vec<String>,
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
    let mut seq = Vec::new();
    let mut in_seq = false;
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().ok_or(format!("brak wartości dla {name}"));
        match a.as_str() {
            "--offset" => offset = parse_num(&value("--offset")?)? as f32,
            "--floor" => floor = parse_num(&value("--floor")?)? as f32,
            "--min" => params.min_silence_secs = parse_num(&value("--min")?)?,
            "--tempo" => tempo = parse_num(&value("--tempo")?)?,
            "--seq" => in_seq = true,
            "-h" | "--help" => {
                println!(
                    "Użycie: play <plik> [tempo] [--offset dB] [--floor dB] [--min s]\n       \
                     play --seq <plik>@<od>-<do>[/<przerwa s>] … [--tempo 0,75]\n\n{HELP}\n\n{HELP_SEQ}"
                );
                std::process::exit(0);
            }
            _ if in_seq => seq.push(a),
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
    if in_seq {
        if seq.is_empty() {
            return Err("--seq: podaj segmenty <plik>@<od>-<do>[/<przerwa s>]".into());
        }
        return Ok(Args {
            path: PathBuf::new(),
            tempo,
            params,
            seq,
        });
    }
    let path = path.ok_or("Użycie: play <plik> [tempo] (np. play nagranie.mp3 0,75)")?;
    Ok(Args {
        path,
        tempo,
        params,
        seq,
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
    if !args.seq.is_empty() {
        return run_seq(&args);
    }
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
    let sound_parts: Vec<Segment> = seg
        .segments()
        .iter()
        .filter(|s| !s.is_pause())
        .copied()
        .collect();
    println!("Części: {}", sound_parts.len());
    for (i, p) in sound_parts.iter().enumerate().take(60) {
        println!(
            "  część {:>3}: {} – {}",
            i + 1,
            fmt_time(p.start, sr),
            fmt_time(p.end, sr)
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
    // Zakres harmonogramu części (`c`) albo pauzy (`p`) o numerze `n` (od 1).
    let piece = |player: &Player, label: &str| -> Option<(u64, u64)> {
        let (want_pause, n) = match label.split_at_checked(1)? {
            ("c" | "C", n) => (false, n.parse::<usize>().ok()?),
            ("p" | "P", n) => (true, n.parse::<usize>().ok()?),
            _ => return None,
        };
        let s = player.schedule()?;
        let found = s
            .segments()
            .iter()
            .filter(|x| x.is_pause() == want_pause)
            .nth(n.checked_sub(1)?)?;
        Some((found.start, found.end()))
    };
    let mut last_seg: Option<usize> = None;
    let mut last_range: Option<usize> = None;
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
                    "c" => match rest.first().and_then(|n| piece(&player, &format!("c{n}"))) {
                        Some((a, b)) => {
                            player.play_range(a, b);
                            println!(
                                "część {}: {} – {}",
                                rest[0],
                                fmt_time(a, sr),
                                fmt_time(b, sr)
                            );
                            ended = false;
                        }
                        None => println!("np. c 3 (części 1–{})", sound_parts.len()),
                    },
                    "w" => {
                        let ranges: Option<Vec<(u64, u64)>> =
                            rest.iter().map(|l| piece(&player, l)).collect();
                        match ranges {
                            Some(r) if !r.is_empty() && player.play_ranges(&r) => {
                                let n = player.ranges().map_or(0, <[_]>::len);
                                println!("zaznaczenie: {n} zakres(y/ów) w kolejności nagrania");
                                ended = false;
                            }
                            _ => println!("np. w c1 p1 c3 c4 (części cN, pauzy pN)"),
                        }
                    }
                    "z" => match (
                        rest.first().map(|s| parse_time(s)),
                        rest.get(1).map(|s| parse_time(s)),
                    ) {
                        (Some(Ok(a)), Some(Ok(b))) if b > a => {
                            let f = |s: f64| (s * f64::from(sr)) as u64;
                            player.play_range_source(f(a), f(b));
                            ended = false;
                        }
                        _ => println!("np. z 1:02 1:10"),
                    },
                    "k" => {
                        player.clear_ranges();
                        println!("koniec trybu zakresów");
                    }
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

        print_events(&mut player, sr);

        let st = player.status();
        let range = st.range.map(|r| r.index);
        if range != last_range {
            if let Some(r) = st.range {
                println!(
                    "{}  [zakres {}/{}: {} – {}]",
                    fmt_time(st.position, sr),
                    r.index + 1,
                    r.count,
                    fmt_time(r.start, sr),
                    fmt_time(r.end, sr)
                );
            }
            last_range = range;
        }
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

/// Zdarzenia odtwarzacza na konsolę.
fn print_events(player: &mut Player, sr: u32) {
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
            PlayerEvent::RangeEnded { start, end } => println!(
                "[zakres] koniec: {} – {} (p – graj dalej)",
                fmt_time(start, sr),
                fmt_time(end, sr)
            ),
            PlayerEvent::SequenceEnded => println!("[sekwencja] koniec"),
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
}

/// Segment z opisu `<plik>@<od>-<do>[/<przerwa s>]` (czas w oryginale) i jego etykieta.
fn parse_spec(spec: &str, id: u64) -> Result<(SeqSegment, String), String> {
    let (path, rest) = spec.rsplit_once('@').ok_or(format!(
        "brak @ w „{spec}” (np. nagranie.mp3@0:10-0:25/1,5)"
    ))?;
    let (range, gap) = match rest.split_once('/') {
        Some((r, g)) => (r, parse_num(g)?),
        None => (rest, 0.0),
    };
    let (a, b) = range
        .split_once('-')
        .ok_or(format!("brak zakresu od-do w „{spec}”"))?;
    let (a, b) = (parse_time(a)?, parse_time(b)?);
    if b <= a || a < 0.0 || gap < 0.0 {
        return Err(format!("zły zakres w „{spec}”"));
    }
    let info = tp_audio::probe(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    let f = |s: f64| (s * f64::from(info.sample_rate)).round() as u64;
    let name = Path::new(path)
        .file_name()
        .map_or(path.to_string(), |n| n.to_string_lossy().into_owned());
    let label = format!(
        "{name} {} – {} ({} Hz, {} kan.), przerwa {}",
        fmt_time(f(a), info.sample_rate),
        fmt_time(f(b), info.sample_rate),
        info.sample_rate,
        info.channels,
        format!("{gap} s").replace('.', ",")
    );
    let gap_ms = (gap * 1000.0).round() as u32;
    Ok((
        SeqSegment::file(path, f(a), f(b), gap_ms).with_id(id),
        label,
    ))
}

fn seq_list(list: &[(SeqSegment, String)]) -> Vec<SeqSegment> {
    list.iter().map(|(s, _)| s.clone()).collect()
}

fn print_seq(player: &Player, list: &[(SeqSegment, String)]) {
    let Some(l) = player.sequence() else {
        return;
    };
    let r = l.sample_rate();
    println!(
        "Sekwencja: {} segm., oś {} Hz, {} kan., długość {}",
        list.len(),
        r,
        l.channels(),
        fmt_time(l.len(), r)
    );
    for (i, ((_, label), e)) in list.iter().zip(l.entries()).enumerate() {
        println!(
            "  {:>2}: {label}  [oś {} – {}]",
            i + 1,
            fmt_time(e.start, r),
            fmt_time(e.end(), r)
        );
    }
}

/// Tryb sekwencji (linia szczegółowa): segmenty z różnych nagrań po kolei.
fn run_seq(args: &Args) -> Result<(), String> {
    let mut list: Vec<(SeqSegment, String)> = args
        .seq
        .iter()
        .enumerate()
        .map(|(i, s)| parse_spec(s, i as u64 + 1))
        .collect::<Result<_, _>>()?;
    let mut next_id = list.len() as u64 + 1;
    let mut player = Player::new();
    let t0 = Instant::now();
    player
        .load_sequence(&seq_list(&list), SeqPos::Time(0))
        .map_err(|e| e.to_string())?;
    println!(
        "Wczytanie sekwencji (otwarcie plików): {:.1} ms",
        t0.elapsed().as_secs_f64() * 1000.0
    );
    print_seq(&player, &list);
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

    let mut last: Option<(usize, bool)> = None;
    let mut ended = false;
    loop {
        let sr = player.sequence().map_or(48_000, |l| l.sample_rate());
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(line) => {
                let line = line.trim().to_string();
                let mut parts = line.split_whitespace();
                let cmd = parts.next().unwrap_or("");
                let rest: Vec<&str> = parts.collect();
                let entry = |k: usize| -> Option<(usize, tp_audio::engine::SeqEntry)> {
                    let n = rest.get(k)?.parse::<usize>().ok()?.checked_sub(1)?;
                    Some((n, *player.sequence()?.entries().get(n)?))
                };
                let mut changed = false;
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
                            println!("(to nie przerwa – „Pomiń pauzę” działa tylko w przerwie)");
                        }
                    }
                    "n" => player.skip_sound(),
                    "b" => player.prev_sound(1.0),
                    "g" => match entry(0) {
                        Some((_, e)) => {
                            let off = rest
                                .get(1)
                                .and_then(|s| parse_num(s).ok())
                                .map_or(0, |s| (s.max(0.0) * f64::from(sr)) as u64);
                            player.seek_seq(SeqPos::Time((e.start + off).min(e.end())));
                            ended = false;
                        }
                        None => println!("np. g 2 albo g 2 1,5"),
                    },
                    "c" => match entry(0) {
                        Some((_, e)) => {
                            player.play_range(e.start, e.end());
                            ended = false;
                        }
                        None => println!("np. c 2"),
                    },
                    "l" => print_seq(&player, &list),
                    "d" => match entry(0) {
                        Some((n, _)) if list.len() > 1 => {
                            list.remove(n);
                            changed = true;
                        }
                        _ => println!("np. d 2 (ostatniego segmentu nie usuwam)"),
                    },
                    "a" => match (!rest.is_empty()).then(|| parse_spec(&rest.join(" "), next_id)) {
                        Some(Ok(seg)) => {
                            next_id += 1;
                            list.push(seg);
                            changed = true;
                        }
                        Some(Err(e)) => println!("{e}"),
                        None => println!("np. a D:\\nagranie.mp3@1:00-1:10/1"),
                    },
                    "m" => match (entry(0), entry(1)) {
                        (Some((x, _)), Some((y, _))) => {
                            let seg = list.remove(x);
                            list.insert(y, seg);
                            changed = true;
                        }
                        _ => println!("np. m 3 1"),
                    },
                    "i" => {
                        let s = player.status();
                        let opt_ms = |d: Option<Duration>| {
                            d.map_or("–".into(), |d| {
                                format!("{:.1} ms", d.as_secs_f64() * 1000.0)
                            })
                        };
                        let seg = s.sequence.map_or("–".into(), |q| {
                            format!(
                                "segment {}{}, w źródle {}",
                                q.segment + 1,
                                if q.in_gap { " (przerwa)" } else { "" },
                                q.source_frame
                            )
                        });
                        println!(
                            "{:?} {:?}, {} / {}, {seg}, tempo {}×, wyjście {:?}, ostatni przeskok {}, niedobory {}",
                            s.state,
                            s.mode,
                            fmt_time(s.position, sr),
                            fmt_time(s.duration, sr),
                            s.tempo.to_string().replace('.', ","),
                            s.output,
                            opt_ms(s.last_seek_latency),
                            s.underruns
                        );
                    }
                    "h" | "?" => println!("{HELP_SEQ}"),
                    "q" => break,
                    c if c.starts_with('+') || c.starts_with('-') => match parse_num(c) {
                        Ok(secs) => player.jump(secs, TimeBase::Schedule),
                        Err(e) => println!("{e}"),
                    },
                    _ => println!("Nieznane polecenie. h – pomoc."),
                }
                if changed {
                    let t = Instant::now();
                    match player.set_sequence(&seq_list(&list)) {
                        Ok(_) => {
                            println!(
                                "lista zmieniona w {:.1} ms",
                                t.elapsed().as_secs_f64() * 1000.0
                            );
                            print_seq(&player, &list);
                            last = None;
                        }
                        Err(e) => println!("Błąd: {e}"),
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        let sr = player.sequence().map_or(48_000, |l| l.sample_rate());
        print_events(&mut player, sr);
        let st = player.status();
        if st.state == PlaybackState::Ended {
            if !ended {
                println!("Koniec sekwencji (p – od początku, q – wyjście).");
                ended = true;
            }
            continue;
        }
        if st.state != PlaybackState::Playing {
            continue;
        }
        let now = st.sequence.map(|q| (q.segment, q.in_gap));
        if now != last {
            last = now;
            if let Some((i, gap)) = now {
                let label = list.get(i).map_or("?", |(_, l)| l.as_str());
                if gap {
                    println!(
                        "{}  przerwa po segmencie {}",
                        fmt_time(st.position, sr),
                        i + 1
                    );
                } else {
                    println!("{}  segment {}: {label}", fmt_time(st.position, sr), i + 1);
                }
            }
        }
    }
    Ok(())
}
