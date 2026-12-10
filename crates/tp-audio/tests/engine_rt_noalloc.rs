//! Wątek audio (callback urządzenia) nie alokuje i nie zwalnia pamięci – także przy
//! zakresach, sekwencjach, zmianie listy, tempie, pauzie i przeskokach (PLAN.md §3.3).
//!
//! Globalny alokator liczy alokacje i zwolnienia w wątku urządzenia wirtualnego: zegar
//! [`VirtualClock::with_thread_hook`] oznacza ten wątek na czas pętli callbacku. Jeden test w
//! pliku – licznik jest wspólny dla całego programu testowego.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::{sine_at, write_wav, TempDir};
use tp_audio::engine::{
    OutputKind, Player, PlayerConfig, PlayerEvent, SeqPos, SeqSegment, VirtualClock,
};
use tp_audio::MemoryStream;
use tp_core::schedule::Schedule;
use tp_core::silence::{Segment, SegmentKind};

struct Counting;

static RT_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static RT_THREADS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static IN_RT: Cell<bool> = const { Cell::new(false) };
}

fn note() {
    if IN_RT.try_with(Cell::get).unwrap_or(false) {
        RT_ALLOCS.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: przekazuje wszystko do alokatora systemowego; tylko liczy wywołania.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: te same wymagania co wywołanie.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: jw.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        // SAFETY: jw.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        // SAFETY: jw.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn rt_hook(on: bool) {
    if on {
        RT_THREADS.fetch_add(1, Ordering::Relaxed);
    }
    IN_RT.with(|f| f.set(on));
}

const SR: u32 = 44_100;
const TIMEOUT: Duration = Duration::from_secs(10);

fn secs(s: f64) -> u64 {
    (s * f64::from(SR)).round() as u64
}

fn wait_event(p: &mut Player, pred: impl Fn(&PlayerEvent) -> bool) {
    let t0 = Instant::now();
    loop {
        if p.take_events().iter().any(&pred) {
            return;
        }
        assert!(t0.elapsed() < TIMEOUT, "brak zdarzenia");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn watek_audio_bez_alokacji() {
    // Licznik działa: alokacja w oznaczonym wątku jest widoczna.
    rt_hook(true);
    let probe = std::hint::black_box(Box::new(7u64));
    drop(probe);
    rt_hook(false);
    assert!(RT_ALLOCS.swap(0, Ordering::Relaxed) >= 2);
    RT_THREADS.store(0, Ordering::Relaxed);

    let clock = VirtualClock::with_thread_hook(rt_hook);
    let mut p = Player::with_config(PlayerConfig {
        output: OutputKind::Virtual {
            channels: 2,
            sample_rate: None,
            period_frames: 441,
            clock: clock.clone(),
        },
        ..PlayerConfig::default()
    });
    let sleep = |ms: u64| thread::sleep(Duration::from_millis(ms));

    // Plik: dźwięk i pauzy po 1 s.
    let total = secs(6.0) as usize;
    let samples: Vec<f32> = sine_at(440.0, SR, 0, total, 0.4)
        .enumerate()
        .map(|(i, v)| {
            if (i / SR as usize).is_multiple_of(2) {
                v
            } else {
                0.0
            }
        })
        .collect();
    let segs: Vec<Segment> = (0..6)
        .map(|k| Segment {
            kind: if k % 2 == 0 {
                SegmentKind::Sound
            } else {
                SegmentKind::Pause
            },
            start: secs(k as f64),
            end: secs(k as f64 + 1.0),
        })
        .collect();
    let schedule = Schedule::from_segments(&segs, SR, secs(6.0), &[]);
    p.load_stream(Box::new(MemoryStream::new(samples, SR, 1)), schedule, 0);
    p.play();
    sleep(150);
    p.set_tempo(0.5);
    sleep(150);
    p.seek(secs(1.5));
    sleep(50);
    p.skip_pause();
    sleep(100);
    p.pause();
    sleep(50);
    p.play();
    p.set_tempo(2.0);
    // Zaznaczenie: część, pauza, część (niesąsiadujące) – do końca.
    assert!(p.play_ranges(&[
        (secs(0.0), secs(0.3)),
        (secs(1.0), secs(1.2)),
        (secs(4.0), secs(4.3)),
    ]));
    wait_event(&mut p, |e| matches!(e, PlayerEvent::RangeEnded { .. }));
    p.play();
    sleep(100);

    // Sekwencja z dwóch plików (inna częstotliwość i kanały) – nowe wyjście 48 kHz.
    let dir = TempDir::new("noalloc");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    let st: Vec<f32> = sine_at(500.0, SR, 0, SR as usize * 2, 0.4)
        .flat_map(|v| [v, v * 0.5])
        .collect();
    write_wav(&a, SR, 2, &st);
    let mono: Vec<f32> = sine_at(900.0, 48_000, 0, 96_000, 0.4).collect();
    write_wav(&b, 48_000, 1, &mono);
    let list = vec![
        SeqSegment::file(&a, 0, 44_100, 100).with_id(1),
        SeqSegment::file(&b, 0, 48_000, 0).with_id(2),
        SeqSegment::file(&a, 44_100, 88_200, 0).with_id(3),
    ];
    p.set_tempo(1.0);
    p.load_sequence(&list, SeqPos::Time(0)).expect("sekwencja");
    p.play();
    sleep(150);
    let mut longer = list.clone();
    longer.push(SeqSegment::file(&b, 48_000, 96_000, 0).with_id(4));
    p.set_sequence(&longer).expect("lista");
    sleep(100);
    p.set_tempo(0.75);
    p.seek_seq(SeqPos::Source {
        segment: 2,
        frame: 60_000,
    });
    sleep(150);
    p.seek(50_000);
    p.skip_pause();
    sleep(100);
    p.set_sequence(&longer[1..]).expect("lista");
    sleep(100);
    p.pause();
    sleep(50);
    p.unload();
    sleep(50);
    drop(p);

    assert!(
        RT_THREADS.load(Ordering::Relaxed) >= 2,
        "wątek urządzenia nie ruszył"
    );
    assert!(clock.frames() > 0);
    let n = RT_ALLOCS.load(Ordering::Relaxed);
    eprintln!("alokacje/zwolnienia w wątku audio: {n}");
    assert_eq!(n, 0, "wątek audio alokował albo zwalniał pamięć");
}
