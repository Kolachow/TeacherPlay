//! Most między wątkiem renderującym a callbackiem urządzenia audio.
//!
//! Wątek renderujący wkłada gotowe bloki (format urządzenia, przeplatane) do kolejki SPSC
//! [`rtrb`]; callback ([`RtOutput::process`]) tylko je kopiuje, nakłada krótkie
//! wyciszenia (pauza, przeskok) i publikuje pozycję przez atomiki.
//!
//! Zasady callbacku czasu rzeczywistego: bez alokacji, bez blokad, bez wywołań systemowych
//! poza odczytem zegara przy pierwszej próbce nowego przeskoku (pomiar opóźnienia).
//! Sprawdza to test `callback_bez_alokacji`.
//!
//! Przeskok (seek, „Pomiń pauzę”) nie czeka na opróżnienie kolejki: każdy blok ma numer
//! generacji. Gdy w kolejce pojawi się blok nowszej generacji, callback wycisza bieżący
//! dźwięk (ok. 3 ms), odrzuca starsze bloki i zaczyna nową generację z narastaniem.

use std::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};

/// Liczba próbek (wszystkie kanały) w jednym bloku.
pub(crate) const BLOCK_SAMPLES: usize = 1024;

/// Czas wyciszenia przy pauzie i przeskoku.
pub(crate) const FADE_SECS: f64 = 0.003;

/// Brak generacji (nic jeszcze nie zagrało).
pub(crate) const NO_GEN: u32 = 0;

/// Blok gotowego dźwięku w formacie urządzenia.
#[derive(Clone, Copy)]
pub(crate) struct Block {
    /// Generacja (zmienia się przy każdym przeskoku).
    pub gen: u32,
    /// Wersja harmonogramu, w którego czasie podano `pos`.
    pub epoch: u32,
    pub frames: u32,
    /// Ostatni blok harmonogramu.
    pub end: bool,
    /// Czas harmonogramu (ramki źródła) pierwszej ramki bloku.
    pub pos: f64,
    /// Przyrost czasu harmonogramu na ramkę wyjścia (tempo × częstotliwości).
    pub step: f64,
    pub data: [f32; BLOCK_SAMPLES],
}

impl Block {
    pub(crate) fn new() -> Self {
        Self {
            gen: NO_GEN,
            epoch: 0,
            frames: 0,
            end: false,
            pos: 0.0,
            step: 1.0,
            data: [0.0; BLOCK_SAMPLES],
        }
    }
}

/// Stan wyjścia audio (atomik `Shared::output_state`).
pub(crate) mod out_state {
    pub const NONE: u8 = 0;
    pub const OK: u8 = 1;
    pub const NO_DEVICE: u8 = 2;
    pub const ERROR: u8 = 3;
}

/// Stan wspólny Player ↔ wątek renderujący ↔ callback (same atomiki).
pub(crate) struct Shared {
    pub t0: Instant,
    /// Żądanie odtwarzania (Player). Callback wycisza/podgłaśnia płynnie.
    pub playing: AtomicBool,
    /// Tempo (bity f64), czytane przez wątek renderujący przed każdym blokiem.
    pub tempo_bits: AtomicU64,
    /// Licznik generacji (przydziela Player i wątek renderujący).
    pub next_gen: AtomicU32,
    /// Generacja, której dźwięk właśnie gra (ustawia callback).
    pub cur_gen: AtomicU32,
    /// Chwila (ns od `t0`) pierwszej próbki generacji `cur_gen` w buforze urządzenia.
    pub gen_started_ns: AtomicU64,
    /// Pozycja odtwarzania: `epoch` (16 b) | czas harmonogramu w ramkach (48 b).
    /// Zapis i odczyt tylko parą z `pos_ns` przez seqlock `pos_seq`
    /// ([`Shared::publish_position`], [`Shared::position_stamped`]).
    pos: AtomicU64,
    /// Chwila (ns od `t0`) callbacku, który zapisał `pos` (0 = jeszcze żaden). UI
    /// interpoluje kursor między odczytami: `pos` + upływ czasu × tempo.
    pos_ns: AtomicU64,
    /// Licznik wersji pary (`pos`, `pos_ns`): nieparzysty = zapis w toku.
    pos_seq: AtomicU64,
    /// Generacja, której ostatni blok (koniec harmonogramu) już zagrał.
    pub ended_gen: AtomicU32,
    pub underruns: AtomicU32,
    /// Opóźnienie bufora urządzenia (callback → głośnik) według sterownika, ns.
    pub device_latency_ns: AtomicU64,
    /// Ostatni callback nic nie wysłał (pauza po wyciszeniu albo koniec).
    pub silent: AtomicBool,
    /// Błąd strumienia zgłoszony przez cpal (0 = brak) – wątek renderujący otwiera wyjście ponownie.
    pub stream_error: AtomicU32,
    pub output_state: AtomicU8,
    pub output_rate: AtomicU32,
    pub output_channels: AtomicU32,
    /// Test: urządzenie wirtualne udaje brak urządzenia.
    pub debug_no_device: AtomicBool,
}

impl Shared {
    pub(crate) fn new() -> Self {
        Self {
            t0: Instant::now(),
            playing: AtomicBool::new(false),
            tempo_bits: AtomicU64::new(1.0f64.to_bits()),
            next_gen: AtomicU32::new(NO_GEN + 1),
            cur_gen: AtomicU32::new(NO_GEN),
            gen_started_ns: AtomicU64::new(0),
            pos: AtomicU64::new(0),
            pos_ns: AtomicU64::new(0),
            pos_seq: AtomicU64::new(0),
            ended_gen: AtomicU32::new(NO_GEN),
            underruns: AtomicU32::new(0),
            device_latency_ns: AtomicU64::new(0),
            silent: AtomicBool::new(true),
            stream_error: AtomicU32::new(0),
            output_state: AtomicU8::new(out_state::NONE),
            output_rate: AtomicU32::new(0),
            output_channels: AtomicU32::new(0),
            debug_no_device: AtomicBool::new(false),
        }
    }

    pub(crate) fn alloc_gen(&self) -> u32 {
        self.next_gen.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn tempo(&self) -> f64 {
        f64::from_bits(self.tempo_bits.load(Ordering::Relaxed))
    }

    pub(crate) fn set_tempo(&self, tempo: f64) {
        self.tempo_bits.store(tempo.to_bits(), Ordering::Relaxed);
    }

    /// (epoch & 0xFFFF, pozycja w ramkach).
    pub(crate) fn position(&self) -> (u16, u64) {
        unpack_pos(self.position_stamped().0)
    }

    /// Spójna para: spakowana pozycja i znacznik czasu (ns od `t0`, 0 = brak) callbacku,
    /// który ją zapisał. Obie wartości zawsze z tego samego zapisu (seqlock: przy zapisie
    /// w toku albo zmianie licznika w trakcie odczytu odczyt jest powtarzany).
    pub(crate) fn position_stamped(&self) -> (u64, u64) {
        let mut spins = 0u32;
        loop {
            let s1 = self.pos_seq.load(Ordering::Acquire);
            if s1 & 1 == 0 {
                let pos = self.pos.load(Ordering::Relaxed);
                let ns = self.pos_ns.load(Ordering::Relaxed);
                fence(Ordering::Acquire);
                if self.pos_seq.load(Ordering::Relaxed) == s1 {
                    return (pos, ns);
                }
            }
            // Pisarz (callback) przerwany w środku zapisu: czekaj tylko po stronie czytelnika.
            spins += 1;
            if spins < 64 {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
        }
    }

    /// Zapis pary pozycja + znacznik (jeden pisarz: callback urządzenia). Bez alokacji,
    /// blokad i czekania – same zapisy atomowe.
    pub(crate) fn publish_position(&self, packed: u64, ns: u64) {
        let s = self.pos_seq.load(Ordering::Relaxed);
        self.pos_seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.pos.store(packed, Ordering::Relaxed);
        self.pos_ns.store(ns, Ordering::Relaxed);
        self.pos_seq.store(s.wrapping_add(2), Ordering::Release);
    }

    pub(crate) fn nanos_since_start(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.t0).as_nanos() as u64
    }
}

const POS_BITS: u32 = 48;
const POS_MASK: u64 = (1 << POS_BITS) - 1;

pub(crate) fn pack_pos(epoch: u32, pos: f64) -> u64 {
    let p = if pos.is_finite() && pos > 0.0 {
        (pos.round() as u64).min(POS_MASK)
    } else {
        0
    };
    (u64::from(epoch & 0xFFFF) << POS_BITS) | p
}

pub(crate) fn unpack_pos(v: u64) -> (u16, u64) {
    ((v >> POS_BITS) as u16, v & POS_MASK)
}

/// Strona produkująca (wątek renderujący).
pub(crate) struct BlockWriter {
    producer: Producer<Block>,
    capacity: usize,
    channels: usize,
}

impl BlockWriter {
    /// Maksymalna liczba ramek w bloku dla tego urządzenia.
    pub(crate) fn frames_per_block(&self) -> usize {
        BLOCK_SAMPLES / self.channels
    }

    pub(crate) fn free_blocks(&self) -> usize {
        self.producer.slots()
    }

    pub(crate) fn queued_blocks(&self) -> usize {
        self.capacity - self.producer.slots()
    }

    /// `false`, gdy kolejka jest pełna (blok przepada – wołający sprawdza `free_blocks`).
    pub(crate) fn push(&mut self, block: Block) -> bool {
        self.producer.push(block).is_ok()
    }
}

/// Tworzy kolejkę i obie jej strony. `capacity` w blokach.
pub(crate) fn rt_pair(
    shared: Arc<Shared>,
    channels: usize,
    sample_rate: u32,
    capacity: usize,
) -> (BlockWriter, RtOutput) {
    let channels = channels.clamp(1, BLOCK_SAMPLES);
    let capacity = capacity.max(2);
    let (producer, consumer) = RingBuffer::new(capacity);
    let fade_frames = (FADE_SECS * f64::from(sample_rate.max(1))).max(1.0);
    (
        BlockWriter {
            producer,
            capacity,
            channels,
        },
        RtOutput {
            consumer,
            shared,
            channels,
            offset: 0,
            gen: NO_GEN,
            epoch: 0,
            gain: 0.0,
            xgain: 0.0,
            switching: false,
            fade_step: (1.0 / fade_frames) as f32,
            stamp_pending: false,
            last_pos: None,
        },
    )
}

/// Strona callbacku urządzenia.
pub(crate) struct RtOutput {
    consumer: Consumer<Block>,
    shared: Arc<Shared>,
    channels: usize,
    /// Ramki już odczytane z bloku na czele kolejki.
    offset: usize,
    /// Generacja, której dźwięk gra.
    gen: u32,
    epoch: u32,
    /// Wzmocnienie pauzy/wznowienia (0..1).
    gain: f32,
    /// Wzmocnienie przeskoku (0..1).
    xgain: f32,
    /// Trwa wyciszanie starej generacji przed przeskokiem.
    switching: bool,
    fade_step: f32,
    /// Zapisz chwilę pierwszej próbki nowej generacji.
    stamp_pending: bool,
    last_pos: Option<f64>,
}

impl RtOutput {
    /// Wypełnia bufor urządzenia (`out` przeplatane, `channels` kanałów).
    /// `device_latency` – opóźnienie bufora według sterownika (jeśli znane).
    pub(crate) fn process(&mut self, out: &mut [f32], device_latency: Option<Duration>) {
        if let Some(lat) = device_latency {
            self.shared
                .device_latency_ns
                .store(lat.as_nanos() as u64, Ordering::Relaxed);
        }
        let ch = self.channels;
        let frames = out.len() / ch;
        let playing = self.shared.playing.load(Ordering::Acquire);

        // Nowsza generacja w kolejce -> przeskok.
        if let Some(newest) = self.newest_gen() {
            if newest != self.gen && !self.switching {
                if self.gen == NO_GEN || (self.gain <= 0.0 && !playing) || self.xgain <= 0.0 {
                    // Nic nie słychać – przełącz od razu.
                    self.switch_to(newest);
                } else {
                    self.switching = true;
                }
            }
        }

        let mut i = 0;
        let mut wrote_audio = false;
        while i < frames {
            if self.switching && self.xgain <= 0.0 {
                if let Some(newest) = self.newest_gen() {
                    self.switch_to(newest);
                } else {
                    self.switching = false;
                }
            }
            if !playing && self.gain <= 0.0 {
                break; // pauza po wyciszeniu: nie zużywaj bloków
            }
            let Ok(block) = self.consumer.peek() else {
                if playing && self.gen != NO_GEN && !self.ended() {
                    self.shared.underruns.fetch_add(1, Ordering::Relaxed);
                }
                break;
            };
            if block.gen != self.gen {
                // Blok nowszej generacji przed końcem wyciszania – przełącz natychmiast.
                let g = block.gen;
                self.switch_to(g);
                continue;
            }

            let target = if playing { 1.0 } else { 0.0 };
            let xtarget = if self.switching { 0.0 } else { 1.0 };
            let avail = block.frames as usize - self.offset;
            let n = avail.min(frames - i);
            let src = &block.data[self.offset * ch..];
            let dst = &mut out[i * ch..];
            let mut done = 0;
            while done < n {
                self.gain = step_toward(self.gain, target, self.fade_step);
                self.xgain = step_toward(self.xgain, xtarget, self.fade_step);
                let g = self.gain * self.xgain;
                let s = &src[done * ch..done * ch + ch];
                let d = &mut dst[done * ch..done * ch + ch];
                for (d, s) in d.iter_mut().zip(s) {
                    *d = s * g;
                }
                done += 1;
                if (self.switching && self.xgain <= 0.0) || (!playing && self.gain <= 0.0) {
                    break;
                }
            }
            // Pusty blok końca (przeskok na sam koniec, np. „Pomiń pauzę” w ostatniej pauzie)
            // też rozpoczyna generację – inaczej przeskok nigdy by się nie zakończył.
            if done > 0 || block.frames == 0 {
                wrote_audio |= done > 0;
                if self.stamp_pending {
                    self.stamp_pending = false;
                    let now = self.shared.nanos_since_start(Instant::now());
                    self.shared.gen_started_ns.store(now, Ordering::Relaxed);
                    self.shared.cur_gen.store(self.gen, Ordering::Release);
                }
            }
            self.offset += done;
            i += done;
            self.last_pos = Some(block.pos + self.offset as f64 * block.step);
            self.epoch = block.epoch;
            if self.offset >= block.frames as usize {
                let end = block.end;
                self.drop_head();
                if end {
                    self.shared.ended_gen.store(self.gen, Ordering::Release);
                    // Za końcem nic nie gra: następna generacja (np. dalszy ciąg po końcu
                    // zakresu, w pauzie) nie może zabrzmieć wyciszaniem od pełnej głośności.
                    self.gain = 0.0;
                }
            }
        }
        out[i * ch..].fill(0.0);
        self.shared.silent.store(!wrote_audio, Ordering::Relaxed);
        if let Some(pos) = self.last_pos {
            // Pozycja i znacznik czasu jako spójna para (seqlock; zegar monotoniczny, bez
            // alokacji i blokad).
            let now = self.shared.nanos_since_start(Instant::now()).max(1);
            self.shared.publish_position(pack_pos(self.epoch, pos), now);
        }
    }

    fn ended(&self) -> bool {
        self.shared.ended_gen.load(Ordering::Relaxed) == self.gen
    }

    /// Generacja ostatniego bloku w kolejce (bloki są w kolejności generacji).
    fn newest_gen(&mut self) -> Option<u32> {
        let n = self.consumer.slots();
        if n == 0 {
            return None;
        }
        let chunk = self.consumer.read_chunk(n).ok()?;
        let (a, b) = chunk.as_slices();
        // Bez `commit` – nic nie jest zużywane.
        b.last().or(a.last()).map(|blk| blk.gen)
    }

    fn drop_head(&mut self) {
        if let Ok(chunk) = self.consumer.read_chunk(1) {
            chunk.commit_all();
        }
        self.offset = 0;
    }

    /// Odrzuca bloki starszych generacji i zaczyna generację `gen` od narastania.
    fn switch_to(&mut self, gen: u32) {
        while let Ok(b) = self.consumer.peek() {
            if b.gen == gen {
                break;
            }
            self.drop_head();
        }
        self.offset = 0;
        self.gen = gen;
        self.switching = false;
        self.xgain = 0.0;
        self.stamp_pending = true;
        if let Ok(b) = self.consumer.peek() {
            self.last_pos = Some(b.pos);
            self.epoch = b.epoch;
        }
        // Pauza: pozycja nowej generacji widoczna od razu, choć nic nie gra.
        if !self.shared.playing.load(Ordering::Relaxed) && self.gain <= 0.0 {
            self.stamp_pending = false;
            let now = self.shared.nanos_since_start(Instant::now());
            self.shared.gen_started_ns.store(now, Ordering::Relaxed);
            self.shared.cur_gen.store(gen, Ordering::Release);
        }
    }
}

fn step_toward(v: f32, target: f32, step: f32) -> f32 {
    if v < target {
        (v + step).min(target)
    } else if v > target {
        (v - step).max(target)
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::AtomicUsize;

    /// Liczy alokacje wykonane w wątku, który włączył śledzenie.
    struct CountingAlloc;
    static ALLOCS: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static TRACK: Cell<bool> = const { Cell::new(false) };
    }

    unsafe impl GlobalAlloc for CountingAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if TRACK.try_with(|t| t.get()).unwrap_or(false) {
                ALLOCS.fetch_add(1, Ordering::Relaxed);
            }
            // SAFETY: przekazanie do alokatora systemowego z tym samym układem.
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if TRACK.try_with(|t| t.get()).unwrap_or(false) {
                ALLOCS.fetch_add(1, Ordering::Relaxed);
            }
            // SAFETY: wskaźnik pochodzi z `alloc` z tym samym układem.
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            if TRACK.try_with(|t| t.get()).unwrap_or(false) {
                ALLOCS.fetch_add(1, Ordering::Relaxed);
            }
            // SAFETY: jak wyżej.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static GLOBAL: CountingAlloc = CountingAlloc;

    const CH: usize = 2;
    const SR: u32 = 48_000;

    fn block(gen: u32, pos: f64, value: f32, end: bool) -> Block {
        let mut b = Block::new();
        b.gen = gen;
        b.frames = (BLOCK_SAMPLES / CH) as u32;
        b.pos = pos;
        b.step = 1.0;
        b.end = end;
        b.data.fill(value);
        b
    }

    fn setup() -> (Arc<Shared>, BlockWriter, RtOutput) {
        let shared = Arc::new(Shared::new());
        let (w, rt) = rt_pair(shared.clone(), CH, SR, 32);
        (shared, w, rt)
    }

    #[test]
    fn pauza_nie_zuzywa_blokow_i_wycisza_plynnie() {
        let (shared, mut w, mut rt) = setup();
        for k in 0..4 {
            assert!(w.push(block(1, k as f64 * 512.0, 0.5, false)));
        }
        let mut out = vec![1.0f32; 256 * CH];
        rt.process(&mut out, None);
        assert!(out.iter().all(|&s| s == 0.0), "pauza na starcie = cisza");
        assert_eq!(w.queued_blocks(), 4);
        // Pozycja nowej generacji widoczna mimo pauzy.
        assert_eq!(shared.cur_gen.load(Ordering::Relaxed), 1);

        shared.playing.store(true, Ordering::Relaxed);
        rt.process(&mut out, None);
        // Narastanie od zera do 0,5 w ok. 3 ms (144 ramki), bez skoków.
        assert!(out[0].abs() < 0.01);
        assert!((out[255 * CH] - 0.5).abs() < 1e-6);
        let max_step = out
            .chunks(CH)
            .zip(out.chunks(CH).skip(1))
            .map(|(a, b)| (b[0] - a[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(max_step < 0.01, "skok {max_step}");

        shared.playing.store(false, Ordering::Relaxed);
        rt.process(&mut out, None);
        assert!(out[0] > 0.49 && out[255 * CH] == 0.0);
        let (_, pos) = shared.position();
        assert!((256 + 140..=256 + 150).contains(&pos), "pozycja {pos}");
    }

    /// Każdy callback, który zapisuje pozycję, zapisuje też chwilę odczytu (rosnącą) –
    /// UI interpoluje z niej kursor między callbackami.
    #[test]
    fn pozycja_ze_znacznikiem_czasu_callbacku() {
        let (shared, mut w, mut rt) = setup();
        assert_eq!(shared.position_stamped(), (0, 0));
        shared.playing.store(true, Ordering::Relaxed);
        for k in 0..4 {
            w.push(block(1, k as f64 * 512.0, 0.5, false));
        }
        let mut out = vec![0.0f32; 256 * CH];
        let before = shared.nanos_since_start(Instant::now());
        rt.process(&mut out, None);
        let (pos, ns1) = shared.position_stamped();
        assert!(ns1 >= before.max(1), "{ns1} < {before}");
        assert_eq!(unpack_pos(pos).1, 256);
        std::thread::sleep(Duration::from_millis(2));
        rt.process(&mut out, None);
        let (pos2, ns2) = shared.position_stamped();
        assert_eq!(unpack_pos(pos2).1, 512);
        assert!(ns2 > ns1);
    }

    /// D3: pisarz symuluje callbacki (para pozycja/znacznik wyliczona z jednego licznika),
    /// czytelnik w drugim wątku sprawdza, że każda odczytana para pochodzi z jednego zapisu.
    #[test]
    fn pozycja_i_znacznik_zawsze_z_jednego_zapisu() {
        use std::sync::atomic::AtomicBool;
        // Pisarz pracuje przez stały czas (a nie stałą liczbę zapisów), żeby czytelnik
        // trafiał w okno między zapisem pozycji a znacznika także w kompilacji release.
        const RUN: Duration = Duration::from_millis(300);
        let shared = Arc::new(Shared::new());
        let done = Arc::new(AtomicBool::new(false));
        let start = Arc::new(std::sync::Barrier::new(2));
        let reader = {
            let (shared, done, start) = (shared.clone(), done.clone(), start.clone());
            std::thread::spawn(move || {
                let (mut reads, mut last) = (0u64, 0u64);
                start.wait();
                while !done.load(Ordering::Acquire) {
                    let (packed, ns) = shared.position_stamped();
                    let (ep, pos) = unpack_pos(packed);
                    if ns == 0 {
                        assert_eq!(packed, 0, "pozycja bez znacznika");
                        continue;
                    }
                    // Zapis k: pozycja 512·k, epoka k mod 2^16, znacznik 7·k + 3.
                    let k = (ns - 3) / 7;
                    assert_eq!((ns - 3) % 7, 0, "znacznik spoza zapisu: {ns}");
                    assert_eq!(
                        pos,
                        k * 512,
                        "pozycja {pos} z innego zapisu niż znacznik {ns}"
                    );
                    assert_eq!(ep, (k & 0xFFFF) as u16, "epoka z innego zapisu");
                    assert!(k >= last, "odczyt cofnął się w czasie");
                    last = k;
                    reads += 1;
                }
                reads
            })
        };
        start.wait();
        let t = Instant::now();
        let mut k = 0u64;
        while t.elapsed() < RUN {
            for _ in 0..1000 {
                k += 1;
                shared.publish_position(pack_pos(k as u32, (k * 512) as f64), 7 * k + 3);
            }
        }
        done.store(true, Ordering::Release);
        let reads = reader.join().expect("czytelnik");
        assert!(reads > 1000, "czytelnik odczytał tylko {reads} razy");
        assert_eq!(
            shared.position_stamped(),
            (pack_pos(k as u32, (k * 512) as f64), 7 * k + 3)
        );
    }

    #[test]
    fn przeskok_wycisza_stara_i_odrzuca_jej_bloki() {
        let (shared, mut w, mut rt) = setup();
        shared.playing.store(true, Ordering::Relaxed);
        for k in 0..6 {
            w.push(block(1, k as f64 * 512.0, 0.5, false));
        }
        let mut out = vec![0.0f32; 480 * CH];
        rt.process(&mut out, None);
        // Nowa generacja za starymi blokami.
        w.push(block(2, 100_000.0, -0.25, false));
        w.push(block(2, 100_512.0, -0.25, false));
        rt.process(&mut out, None);
        assert_eq!(shared.cur_gen.load(Ordering::Relaxed), 2);
        // Najpierw wyciszenie starej (dodatnie), potem narastanie nowej (ujemne).
        assert!(out[0] > 0.4);
        assert!((out[479 * CH] + 0.25).abs() < 1e-6);
        // Stare bloki odrzucone.
        assert!(w.queued_blocks() <= 2);
        let (_, pos) = shared.position();
        assert!(pos > 100_000 && pos < 100_512, "pozycja {pos}");
    }

    #[test]
    fn koniec_harmonogramu_i_niedobor() {
        let (shared, mut w, mut rt) = setup();
        shared.playing.store(true, Ordering::Relaxed);
        w.push(block(1, 0.0, 0.1, true));
        let mut out = vec![0.0f32; 600 * CH];
        rt.process(&mut out, None);
        assert_eq!(shared.ended_gen.load(Ordering::Relaxed), 1);
        assert_eq!(
            shared.underruns.load(Ordering::Relaxed),
            0,
            "koniec to nie niedobór"
        );
        assert!(out[600 * CH - 1] == 0.0);

        let (shared, mut w, mut rt) = setup();
        shared.playing.store(true, Ordering::Relaxed);
        w.push(block(1, 0.0, 0.1, false));
        rt.process(&mut out, None);
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 1);
    }

    /// Callback nie alokuje ani nie zwalnia pamięci w żadnym scenariuszu.
    #[test]
    fn callback_bez_alokacji() {
        let (shared, mut w, mut rt) = setup();
        let mut out = vec![0.0f32; 441 * CH];
        let mut gen = 1;
        let mut pos = 0.0;
        TRACK.with(|t| t.set(true));
        ALLOCS.store(0, Ordering::Relaxed);
        for round in 0..400 {
            // Producent (tu w tym samym wątku – push nie alokuje).
            while w.free_blocks() > 0 && w.queued_blocks() < 8 {
                w.push(block(gen, pos, 0.3, round == 399));
                pos += 512.0;
            }
            match round % 50 {
                10 => shared.playing.store(true, Ordering::Relaxed),
                20 => {
                    gen += 1; // przeskok
                    pos = 1e6;
                }
                30 => shared.playing.store(false, Ordering::Relaxed),
                35 => gen += 1, // przeskok w pauzie
                40 => shared.playing.store(true, Ordering::Relaxed),
                _ => {}
            }
            rt.process(&mut out, Some(Duration::from_millis(10)));
        }
        TRACK.with(|t| t.set(false));
        assert_eq!(ALLOCS.load(Ordering::Relaxed), 0, "alokacje w callbacku");
    }

    #[test]
    fn pakowanie_pozycji() {
        let v = pack_pos(70_000, 123_456.6);
        assert_eq!(unpack_pos(v), ((70_000u32 & 0xFFFF) as u16, 123_457));
        assert_eq!(unpack_pos(pack_pos(1, -5.0)).1, 0);
    }
}
