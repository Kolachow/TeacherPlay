//! Wczytywanie segmentów sekwencji w tle i strumień sekwencji dla silnika.
//!
//! - Wątek `tp-audio-seqload` dekoduje segmenty fragmentami po [`CHUNK_FRAMES`] ramek osi
//!   sekwencji: przelicza częstotliwość (sinc) i kanały do formatu sekwencji i trzyma je w
//!   pamięci (limit [`CACHE_BYTES`]). Kolejność: od miejsca odtwarzania w przód, potem trochę
//!   wstecz (przewijanie −5 s); to, co poza oknem, jest zwalniane.
//! - [`SeqStream`] to zwykły [`AudioStream`] osi sekwencji (wątek renderujący, nie czasu
//!   rzeczywistego): kopiuje gotowe fragmenty, przerwy oddaje jako ciszę, na granicach
//!   segmentów nakłada wyciszenie 5 ms. Pliki są otwierane i dekodowane tylko w wątku
//!   wczytującym; wątek renderujący czeka na fragment tylko po przeskoku w miejsce jeszcze
//!   niewczytane (krótko – ten fragment jest dekodowany jako pierwszy).
//!
//! Callback urządzenia (wątek czasu rzeczywistego) nie ma z tym nic wspólnego: dostaje
//! gotowe bloki z kolejki, jak przy zwykłym pliku.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::sequence::{SeqEntry, SequenceLayout, SharedStream, SourceId};
use super::sinc::SincKernel;
use crate::decode::{AudioStream, Backend, DecodeError, StreamInfo};
use crate::format::AudioFormat;

/// Ramki osi sekwencji w jednym fragmencie (ok. 0,34 s przy 48 kHz).
pub(crate) const CHUNK_FRAMES: u64 = 16_384;
/// Najwięcej pamięci na zdekodowane fragmenty jednej sekwencji (ok. 87 s stereo 48 kHz).
pub(crate) const CACHE_BYTES: usize = 32 << 20;
/// Najdłużej, ile wątek renderujący czeka na fragment (potem cisza i błąd w zdarzeniach).
const WAIT_TIMEOUT: Duration = Duration::from_secs(1);
/// Najwięcej ramek zwracanych przez jedno `read_chunk`.
const MAX_READ: u64 = 4096;
/// Ramki źródła trzymane przed bieżącym odczytem (zapas filtru resamplera między fragmentami).
const KEEP_BEHIND: u64 = 8192;
/// Największa wartość próbki przekazywana dalej (jak w czytniku harmonogramu).
const MAX_SAMPLE_ABS: f32 = 16.0;

/// Fragment segmentu: źródło, zakres i numer fragmentu. Nie zależy od kolejności na liście,
/// więc po zmianie kolejności fragmenty zostają w pamięci.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ChunkKey {
    source: SourceId,
    start: u64,
    end: u64,
    index: u64,
}

fn key_of(e: &SeqEntry, index: u64) -> ChunkKey {
    ChunkKey {
        source: e.source,
        start: e.source_start,
        end: e.source_end,
        index,
    }
}

fn chunk_count(e: &SeqEntry) -> u64 {
    e.len.div_ceil(CHUNK_FRAMES)
}

fn chunk_frames(e: &SeqEntry, index: u64) -> u64 {
    (e.len - index * CHUNK_FRAMES).min(CHUNK_FRAMES)
}

struct State {
    layout: Arc<SequenceLayout>,
    /// Czas osi sekwencji, wokół którego wczytujemy.
    cursor: u64,
    cache: HashMap<ChunkKey, Arc<[f32]>>,
    bytes: usize,
    errors: Vec<String>,
    shutdown: bool,
}

struct Shared {
    state: Mutex<State>,
    /// Budzi wątek wczytujący (nowy układ, kursor, koniec).
    work: Condvar,
    /// Budzi czekających na fragment.
    loaded: Condvar,
    has_errors: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Uchwyt wątku wczytującego; zniszczenie kończy wątek (bez czekania na niego).
pub(crate) struct Loader {
    shared: Arc<Shared>,
}

impl Loader {
    pub(crate) fn spawn(layout: Arc<SequenceLayout>, cursor: u64) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                layout,
                cursor,
                cache: HashMap::new(),
                bytes: 0,
                errors: Vec::new(),
                shutdown: false,
            }),
            work: Condvar::new(),
            loaded: Condvar::new(),
            has_errors: AtomicBool::new(false),
        });
        let s = shared.clone();
        let spawned = thread::Builder::new()
            .name("tp-audio-seqload".into())
            .spawn(move || run(&s));
        if let Err(e) = spawned {
            let mut st = shared.lock();
            st.errors.push(format!("sequence loader thread: {e}"));
            shared.has_errors.store(true, Ordering::Release);
        }
        Self { shared }
    }

    pub(crate) fn set_layout(&self, layout: Arc<SequenceLayout>, cursor: u64) {
        let mut st = self.shared.lock();
        st.layout = layout;
        st.cursor = cursor;
        drop(st);
        self.shared.work.notify_all();
    }

    pub(crate) fn set_cursor(&self, cursor: u64) {
        self.shared.lock().cursor = cursor;
        self.shared.work.notify_all();
    }

    /// Fragment `key`; jeśli go nie ma – czeka (wątek wczytujący zaczyna od `cursor`).
    /// `None` po przekroczeniu czasu albo gdy wątek nie działa.
    pub(crate) fn get(&self, key: ChunkKey, cursor: u64) -> Option<Arc<[f32]>> {
        let mut st = self.shared.lock();
        if let Some(d) = st.cache.get(&key) {
            return Some(d.clone());
        }
        st.cursor = cursor;
        self.shared.work.notify_all();
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            if let Some(d) = st.cache.get(&key) {
                return Some(d.clone());
            }
            let now = Instant::now();
            if now >= deadline {
                st.errors
                    .push("sequence: segment not decoded in time (played as silence)".into());
                self.shared.has_errors.store(true, Ordering::Release);
                return None;
            }
            st = self
                .shared
                .loaded
                .wait_timeout(st, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    pub(crate) fn take_errors(&self) -> Vec<String> {
        if !self.shared.has_errors.swap(false, Ordering::AcqRel) {
            return Vec::new();
        }
        std::mem::take(&mut self.shared.lock().errors)
    }

    /// Czy wszystkie fragmenty z okna wczytywania są w pamięci (testy, pomiary).
    pub(crate) fn is_idle(&self) -> bool {
        let st = self.shared.lock();
        desired(&st.layout, st.cursor, CACHE_BYTES)
            .iter()
            .all(|k| st.cache.contains_key(k))
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.lock().shutdown = true;
        self.shared.work.notify_all();
        self.shared.loaded.notify_all();
    }
}

/// Fragmenty do trzymania w pamięci, w kolejności ważności: od kursora w przód (¾ limitu),
/// potem wstecz. Powtórzone segmenty (ten sam zakres) liczą się raz.
fn desired(layout: &SequenceLayout, cursor: u64, budget: usize) -> Vec<ChunkKey> {
    let entries = layout.entries();
    let Some(loc) = layout.locate(cursor) else {
        return Vec::new();
    };
    let bpf = usize::from(layout.channels()) * std::mem::size_of::<f32>();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut bytes = 0usize;
    let mut take = |key: ChunkKey, frames: u64, limit: usize, out: &mut Vec<ChunkKey>| {
        let size = frames as usize * bpf;
        if bytes + size > limit && !out.is_empty() {
            return false;
        }
        if seen.insert(key) {
            out.push(key);
            bytes += size;
        }
        true
    };
    let here = &entries[loc.segment];
    let in_sound = loc.offset < here.len;
    let first = if in_sound {
        loc.offset / CHUNK_FRAMES
    } else {
        0
    };
    let start_seg = if in_sound {
        loc.segment
    } else {
        loc.segment + 1
    };
    let forward = budget - budget / 4;
    'fwd: for (i, e) in entries.iter().enumerate().skip(start_seg) {
        let c0 = if i == loc.segment { first } else { 0 };
        for c in c0..chunk_count(e) {
            if !take(key_of(e, c), chunk_frames(e, c), forward, &mut out) {
                break 'fwd;
            }
        }
    }
    // Wstecz: od fragmentu przed kursorem.
    let back_end = if in_sound { first } else { chunk_count(here) };
    'back: for i in (0..=loc.segment).rev() {
        let e = &entries[i];
        let c_end = if i == loc.segment {
            back_end
        } else {
            chunk_count(e)
        };
        for c in (0..c_end).rev() {
            if !take(key_of(e, c), chunk_frames(e, c), budget, &mut out) {
                break 'back;
            }
        }
    }
    out
}

/// Pętla wątku wczytującego.
fn run(shared: &Shared) {
    let mut readers: HashMap<SourceId, SourceReader> = HashMap::new();
    let mut kernels: HashMap<u32, SincKernel> = HashMap::new();
    let mut st = shared.lock();
    loop {
        if st.shutdown {
            return;
        }
        let wanted = desired(&st.layout, st.cursor, CACHE_BYTES);
        let Some(&key) = wanted.iter().find(|k| !st.cache.contains_key(k)) else {
            st = shared.work.wait(st).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let layout = st.layout.clone();
        drop(st);

        readers.retain(|id, _| layout.has_source(*id));
        let mut err = None;
        let data = decode_chunk(&layout, key, &mut readers, &mut kernels, &mut err);

        st = shared.lock();
        if let Some(e) = err {
            st.errors.push(e.to_string());
            shared.has_errors.store(true, Ordering::Release);
        }
        st.bytes += data.len() * std::mem::size_of::<f32>();
        if let Some(old) = st.cache.insert(key, data.into()) {
            st.bytes -= old.len() * std::mem::size_of::<f32>();
        }
        if st.bytes > CACHE_BYTES {
            let keep: HashSet<ChunkKey> = desired(&st.layout, st.cursor, CACHE_BYTES)
                .into_iter()
                .collect();
            let st = &mut *st;
            st.cache.retain(|k, v| {
                let kept = keep.contains(k);
                if !kept {
                    st.bytes -= v.len() * std::mem::size_of::<f32>();
                }
                kept
            });
        }
        shared.loaded.notify_all();
    }
}

/// Dekoduje fragment `key` w formacie sekwencji (przeplatane). Błąd dekodera → cisza w
/// tym miejscu i komunikat w `err`.
fn decode_chunk(
    layout: &SequenceLayout,
    key: ChunkKey,
    readers: &mut HashMap<SourceId, SourceReader>,
    kernels: &mut HashMap<u32, SincKernel>,
    err: &mut Option<DecodeError>,
) -> Vec<f32> {
    let rate = layout.sample_rate();
    let ch = usize::from(layout.channels());
    let Some(slot) = layout.source(key.source) else {
        return Vec::new();
    };
    let len = if slot.rate == rate {
        key.end - key.start
    } else {
        ((u128::from(key.end - key.start) * u128::from(rate) + u128::from(slot.rate) / 2)
            / u128::from(slot.rate)) as u64
    };
    let j0 = key.index * CHUNK_FRAMES;
    let j1 = (j0 + CHUNK_FRAMES).min(len);
    let sc = usize::from(slot.channels);
    let reader = readers
        .entry(key.source)
        .or_insert_with(|| SourceReader::new(slot.stream.clone(), sc));
    if slot.rate == rate {
        let src = reader.fetch((key.start + j0) as i64, (key.start + j1) as i64, err);
        convert_channels(&src, sc, ch)
    } else {
        let kernel = kernels
            .entry(slot.rate)
            .or_insert_with(|| SincKernel::new(slot.rate, rate));
        let base = key.start as f64;
        let (lo, hi) = kernel.input_span(base, j0, j1);
        let src = reader.fetch(lo, hi, err);
        let conv = convert_channels(&src, sc, ch);
        let mut out = Vec::with_capacity((j1 - j0) as usize * ch);
        kernel.process(&conv, ch, lo, base, j0, j1, &mut out);
        debug_assert_eq!(kernel.ratio(), f64::from(slot.rate) / f64::from(rate));
        out
    }
}

/// Kanały źródła → kanały sekwencji (jak w czytniku harmonogramu: mono na oba kanały,
/// stereo do mono jako średnia, wielokanałowe – przód L/P + środek −3 dB).
fn convert_channels(src: &[f32], sc: usize, dc: usize) -> Vec<f32> {
    if sc == dc {
        return src.to_vec();
    }
    let frames = src.len() / sc.max(1);
    let mut out = Vec::with_capacity(frames * dc);
    for fr in src.chunks_exact(sc) {
        let (l, r) = match sc {
            1 => (fr[0], fr[0]),
            2 => (fr[0], fr[1]),
            _ => {
                let c = fr[2] * std::f32::consts::FRAC_1_SQRT_2;
                (fr[0] + c, fr[1] + c)
            }
        };
        if dc == 1 {
            out.push(if sc == 1 { l } else { 0.5 * (l + r) });
        } else {
            out.push(l);
            out.push(r);
        }
    }
    out
}

/// Czytanie ramek źródła z zapamiętanym ostatnim fragmentem (kolejne fragmenty tego samego
/// segmentu nie wymagają przewijania dekodera).
struct SourceReader {
    stream: SharedStream,
    channels: usize,
    /// Zdekodowane ramki `[start, start + buf.len() / channels)`, przeplatane.
    buf: Vec<f32>,
    start: u64,
    /// Dekoder doszedł do końca pliku.
    eof: bool,
    dec: Vec<f32>,
}

impl SourceReader {
    fn new(stream: SharedStream, channels: usize) -> Self {
        Self {
            stream,
            channels: channels.max(1),
            buf: Vec::new(),
            start: 0,
            eof: false,
            dec: Vec::new(),
        }
    }

    fn end(&self) -> u64 {
        self.start + (self.buf.len() / self.channels) as u64
    }

    /// Ramki źródła `[lo, hi)` (przeplatane, kanały źródła); poza plikiem i po błędzie – zera.
    fn fetch(&mut self, lo: i64, hi: i64, err: &mut Option<DecodeError>) -> Vec<f32> {
        let ch = self.channels;
        let n = (hi - lo).max(0) as usize;
        let mut out = vec![0.0f32; n * ch];
        let (a, b) = (lo.max(0) as u64, hi.max(0) as u64);
        if a >= b {
            return out;
        }
        let stream = self.stream.clone();
        let mut s = stream.lock();
        // Ciągłość: bufor zaczyna się nie później niż `a`, a dekoder stoi tam, gdzie bufor
        // się kończy (inny wątek wczytujący mógł go przewinąć – wtedy od nowa).
        let contiguous =
            a >= self.start && a <= self.end() && (self.eof || s.position() == self.end());
        if !contiguous {
            self.buf.clear();
            self.eof = false;
            if let Err(e) = s.seek(a) {
                err.get_or_insert(e);
                return out;
            }
            self.start = s.position();
        }
        let mut bad = 0;
        while self.end() < b && !self.eof {
            match s.read_chunk(&mut self.dec) {
                Ok(0) => self.eof = true,
                Ok(f) => {
                    let n = (f * ch).min(self.dec.len());
                    for v in &mut self.dec[..n] {
                        if !v.is_finite() {
                            *v = 0.0;
                        } else {
                            *v = v.clamp(-MAX_SAMPLE_ABS, MAX_SAMPLE_ABS);
                        }
                    }
                    self.buf.extend_from_slice(&self.dec[..n]);
                }
                Err(e) => {
                    err.get_or_insert(e);
                    bad += 1;
                    if bad >= 3 {
                        break;
                    }
                }
            }
        }
        drop(s);
        // Kopia części wspólnej z buforem.
        let (c0, c1) = (a.max(self.start), b.min(self.end()));
        if c1 > c0 {
            let src = (c0 - self.start) as usize * ch;
            let dst = (c0 as i64 - lo) as usize * ch;
            let k = (c1 - c0) as usize * ch;
            out[dst..dst + k].copy_from_slice(&self.buf[src..src + k]);
        }
        // Zostaw tylko końcówkę (zapas dla następnego fragmentu).
        let keep_from = b.saturating_sub(KEEP_BEHIND).max(self.start);
        let drop_frames = (keep_from - self.start) as usize;
        if drop_frames > 0 {
            self.buf.drain(..drop_frames * ch);
            self.start = keep_from;
        }
        out
    }
}

/// Stan strumienia sekwencji (wątek renderujący); współdzielony z rendererem, który
/// podmienia w nim układ przy zmianie listy.
pub(crate) struct SeqState {
    layout: Arc<SequenceLayout>,
    pos: u64,
    loader: Loader,
    cur: Option<(ChunkKey, Arc<[f32]>)>,
    /// (segment, fragment) ostatnio zgłoszony wątkowi wczytującemu.
    hint: (usize, u64),
}

impl SeqState {
    pub(crate) fn layout(&self) -> &Arc<SequenceLayout> {
        &self.layout
    }

    pub(crate) fn loader(&self) -> &Loader {
        &self.loader
    }

    /// Nowy układ (ten sam format); pozycja strumienia przesuwa się o `shift`.
    pub(crate) fn apply(&mut self, layout: Arc<SequenceLayout>, shift: i64) {
        self.pos = self.pos.saturating_add_signed(shift).min(layout.len());
        self.layout = layout;
        self.hint = (usize::MAX, 0);
        self.loader.set_layout(self.layout.clone(), self.pos);
    }

    fn update_hint(&mut self, force: bool) {
        let h = self
            .layout
            .locate(self.pos)
            .map_or((0, 0), |l| (l.segment, l.offset / CHUNK_FRAMES));
        if force || h != self.hint {
            self.hint = h;
            self.loader.set_cursor(self.pos);
        }
    }

    fn chunk(&mut self, key: ChunkKey) -> Option<Arc<[f32]>> {
        if let Some((k, d)) = &self.cur {
            if *k == key {
                return Some(d.clone());
            }
        }
        let d = self.loader.get(key, self.pos)?;
        self.cur = Some((key, d.clone()));
        Some(d)
    }

    fn read(&mut self, out: &mut Vec<f32>) -> usize {
        out.clear();
        let ch = usize::from(self.layout.channels());
        let Some(loc) = self.layout.locate(self.pos) else {
            return 0;
        };
        if self.pos >= self.layout.len() {
            return 0;
        }
        let e = self.layout.entries()[loc.segment];
        let n;
        if loc.offset >= e.len {
            n = (e.gap_end() - self.pos).min(MAX_READ);
            out.resize(n as usize * ch, 0.0);
        } else {
            let c = loc.offset / CHUNK_FRAMES;
            let in_chunk = loc.offset - c * CHUNK_FRAMES;
            n = (chunk_frames(&e, c) - in_chunk).min(MAX_READ);
            match self.chunk(key_of(&e, c)) {
                Some(d) if d.len() as u64 >= (in_chunk + n) * ch as u64 => {
                    let s = in_chunk as usize * ch;
                    out.extend_from_slice(&d[s..s + n as usize * ch]);
                }
                _ => out.resize(n as usize * ch, 0.0),
            }
            self.fade(&e, loc.offset, n, ch, out);
        }
        self.pos += n;
        self.update_hint(false);
        n as usize
    }

    /// Wyciszenie 5 ms na granicach segmentu (bez trzasków przy sklejaniu nagrań).
    fn fade(&self, e: &SeqEntry, off: u64, n: u64, ch: usize, out: &mut [f32]) {
        let f = self.layout.fade_frames();
        let gain = |k: u64| {
            let o = off + k;
            let mut g = 1.0f64;
            if e.fade_in && o < f {
                g *= raised_cosine((o as f64 + 0.5) / f as f64);
            }
            let rem = e.len - o;
            if e.fade_out && rem <= f {
                g *= raised_cosine((rem as f64 - 0.5) / f as f64);
            }
            g
        };
        let in_end = if e.fade_in {
            f.saturating_sub(off).min(n)
        } else {
            0
        };
        let out_start = if e.fade_out {
            e.len.saturating_sub(f).saturating_sub(off).min(n)
        } else {
            n
        };
        // Bardzo krótki segment: oba zakresy się nakładają – każda ramka raz.
        for (a, b) in [(0, in_end), (out_start.max(in_end), n)] {
            for k in a..b {
                let g = gain(k);
                if g < 1.0 {
                    for v in &mut out[k as usize * ch..(k as usize + 1) * ch] {
                        *v *= g as f32;
                    }
                }
            }
        }
    }
}

/// Strumień osi sekwencji podawany do zwykłego potoku (harmonogram → tempo → wyjście).
pub(crate) struct SeqStream {
    info: StreamInfo,
    state: Arc<Mutex<SeqState>>,
}

pub(crate) fn lock_state(s: &Mutex<SeqState>) -> MutexGuard<'_, SeqState> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SeqStream {
    /// Strumień i współdzielony stan; uruchamia wątek wczytujący od czasu `start`.
    pub(crate) fn new(layout: Arc<SequenceLayout>, start: u64) -> (Self, Arc<Mutex<SeqState>>) {
        let start = start.min(layout.len());
        let info = StreamInfo {
            format: AudioFormat::Wav,
            backend: Backend::Memory,
            sample_rate: layout.sample_rate(),
            channels: layout.channels(),
            total_frames: Some(layout.len()),
        };
        let loader = Loader::spawn(layout.clone(), start);
        let state = Arc::new(Mutex::new(SeqState {
            layout,
            pos: start,
            loader,
            cur: None,
            hint: (usize::MAX, 0),
        }));
        (
            Self {
                info,
                state: state.clone(),
            },
            state,
        )
    }
}

impl AudioStream for SeqStream {
    fn info(&self) -> &StreamInfo {
        &self.info
    }

    fn read_chunk(&mut self, out: &mut Vec<f32>) -> Result<usize, DecodeError> {
        Ok(lock_state(&self.state).read(out))
    }

    fn seek(&mut self, frame: u64) -> Result<(), DecodeError> {
        let mut st = lock_state(&self.state);
        st.pos = frame.min(st.layout.len());
        st.update_hint(true);
        Ok(())
    }

    fn position(&self) -> u64 {
        lock_state(&self.state).pos
    }
}

fn raised_cosine(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    0.5 - 0.5 * (std::f64::consts::PI * x).cos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::sequence::SeqSegment;
    use crate::MemoryStream;

    #[test]
    fn okno_wczytywania_w_limicie() {
        let s = SharedStream::new(MemoryStream::new(vec![0.0f32; 48_000 * 600], 48_000, 1));
        // 10 segmentów po 60 s mono: 10 × 11,5 MB > limit.
        let segs: Vec<SeqSegment> = (0..10)
            .map(|k| SeqSegment::stream(&s, k * 2_880_000, (k + 1) * 2_880_000, 100))
            .collect();
        let l = SequenceLayout::build(&segs).unwrap();
        let mid = l.entries()[5].start + 100_000;
        let d = desired(&l, mid, CACHE_BYTES);
        let bytes: u64 = d.len() as u64 * CHUNK_FRAMES * 4;
        assert!(bytes <= CACHE_BYTES as u64 + CHUNK_FRAMES * 4, "{bytes}");
        // Pierwszy – fragment pod kursorem; są też fragmenty wcześniejsze.
        assert_eq!(d[0], key_of(&l.entries()[5], 100_000 / CHUNK_FRAMES));
        assert!(d.contains(&key_of(&l.entries()[5], 0)));
        // Powtórzony segment liczy się raz.
        let rep = vec![SeqSegment::stream(&s, 0, 48_000, 0); 3];
        let l = SequenceLayout::build(&rep).unwrap();
        assert_eq!(desired(&l, 0, CACHE_BYTES).len(), 3);
    }
}
