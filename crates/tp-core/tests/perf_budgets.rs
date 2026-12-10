//! Budżet z PLAN.md §12: zmiana progu przelicza segmentację < 100 ms dla 60-minutowego
//! pliku. Pomiar czasu – osobny przebieg (`#[ignore]`), nie część `cargo test --workspace`:
//! `cargo test -p tp-core --release --test perf_budgets -- --ignored --nocapture`
//! albo `scripts\perf-budgets.ps1`. Poprawność tej samej detekcji sprawdza
//! `silence_synthetic::sixty_minute_file_redetects`.

use std::time::{Duration, Instant};

use tp_core::silence::{LevelEnvelope, SilenceParams, Threshold};

const WINDOWS_60_MIN: usize = 360_000; // 60 min po 10 ms
const BUDGET_MS: f64 = 100.0;

/// Deterministyczny generator (jak w `silence_synthetic.rs`).
struct Lcg(u64);

impl Lcg {
    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }
    fn unit(&mut self) -> f64 {
        f64::from(self.next_u32()) / f64::from(1u32 << 31)
    }
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + u64::from(self.next_u32()) % (hi - lo + 1)
    }
}

/// Poziomy okien „lekcji”: mowa 0,5–8 s, pauzy 0,1–3 s.
fn lesson_levels() -> Vec<f32> {
    let mut rng = Lcg(99);
    let mut db = Vec::with_capacity(WINDOWS_60_MIN);
    while db.len() < WINDOWS_60_MIN {
        for _ in 0..rng.range(50, 800) {
            db.push((-30.0 + 20.0 * rng.unit()) as f32);
        }
        for _ in 0..rng.range(10, 300) {
            db.push((-75.0 + 10.0 * rng.unit()) as f32);
        }
    }
    db.truncate(WINDOWS_60_MIN);
    db
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn report(name: &str, value: f64, limit: f64) -> bool {
    let ok = value <= limit;
    println!(
        "PERF|{name}|{value:.3}|ms|{limit}|{}",
        if ok { "OK" } else { "PRZEKROCZONE" }
    );
    ok
}

#[test]
#[ignore = "pomiar czasu – scripts\\perf-budgets.ps1"]
fn budzet_zmiana_progu_60_min() {
    let db = lesson_levels();
    let t = Instant::now();
    let env = LevelEnvelope::new(db, 441, 44_100, WINDOWS_60_MIN as u64 * 441);
    let build = ms(t.elapsed());

    let mut times = Vec::new();
    let mut pauses = 0;
    for _ in 0..4 {
        for offset in [-20.0, -25.0, -30.0, -35.0, -40.0] {
            let t = Instant::now();
            let s = env.detect(&SilenceParams {
                threshold: Threshold::Relative {
                    offset_db: offset,
                    floor_db: -60.0,
                },
                ..SilenceParams::default()
            });
            times.push(ms(t.elapsed()));
            pauses += s.pause_count();
        }
    }
    assert!(pauses > 0);
    times.sort_by(f64::total_cmp);
    let max = times[times.len() - 1];
    eprintln!(
        "LevelEnvelope::new (raz na plik): {build:.1} ms; detect: mediana {:.2} ms, maks. {max:.2} ms (n={})",
        times[times.len() / 2],
        times.len()
    );
    // Raz na plik po wczytaniu – informacyjnie, ten sam limit jako punkt odniesienia.
    report(
        "segmentacja 60 min: przygotowanie (raz na plik)",
        build,
        BUDGET_MS,
    );
    assert!(
        report("segmentacja 60 min: zmiana progu (maks.)", max, BUDGET_MS),
        "zmiana progu trwała {max:.1} ms"
    );
}
