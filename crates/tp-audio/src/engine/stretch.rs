//! Zmiana tempa bez zmiany wysokości dźwięku i potok renderowania.
//!
//! [`Renderer`] czyta harmonogram ([`super::reader::SchedReader`]) i oddaje dźwięk w
//! tempie 0,25–2,0×. Przy tempie dokładnie 1,0× dźwięk idzie bez przetwarzania (wynik
//! identyczny z plikiem, zero CPU na stretch); przy innym tempie przez Signalsmith Stretch
//! (crate `ssstretch`, licencja MIT). Zmiana tempa w trakcie odtwarzania jest płynna:
//! każda zmiana to przenikanie 20 ms z wyrównaniem fazy przez korelację (jak w WSOLA),
//! żeby nic się nie znosiło. Także między dwoma tempami ≠ 1,0 stretcher jest
//! przygotowywany od nowa w miejscu, które właśnie słychać (P3-W3): Signalsmith po samej
//! zmianie proporcji oddawałby dźwięk przesunięty o `outputLatency × Δtempo` (do 110 ms
//! źródła przy 2,0 → 0,25), a pozycja by tego nie uwzględniała.
//!
//! Wszystko tutaj działa poza wątkiem czasu rzeczywistego (wątek renderujący) i da się
//! testować offline: `render` wypełnia zwykły bufor.

use std::sync::{Arc, Mutex};

use tp_core::schedule::{Item, ItemKind, Schedule};

use super::ranges::RangePlan;
use super::reader::{SchedReader, MAX_CHANNELS};
use super::seqload::{lock_state, SeqState, SeqStream};
use super::sequence::SequenceLayout;
use crate::decode::{AudioStream, DecodeError, MAX_SAMPLE_RATE, MIN_SAMPLE_RATE};

/// Najwolniejsze tempo (PLAN.md §2, decyzja 4).
pub const MIN_TEMPO: f64 = 0.25;
/// Najszybsze tempo.
pub const MAX_TEMPO: f64 = 2.0;

/// Długość przenikania przy przejściu do/z tempa 1,0×.
const XFADE_SECS: f64 = 0.020;
/// Wyciszenie wyjścia przed końcem planu zakresów (ramki wyjścia, niezależnie od tempa).
const END_FADE_SECS: f64 = 0.005;
/// Zakres szukania wyrównania fazy przy przejściu 1,0× ↔ stretch.
const ALIGN_SECS: f64 = 0.008;
/// Ile ramek najwyżej czytamy z harmonogramu naraz.
const READ_CHUNK: usize = 4096;
/// Stałe ziarno generatora losowego stretchera – powtarzalne wyniki testów.
const STRETCH_SEED: i64 = 0x7E_AC4E;

/// Ogranicza tempo do 0,25–2,0× (wartości bardzo bliskie 1,0 traktuje jako 1,0).
pub fn clamp_tempo(tempo: f64) -> f64 {
    if !tempo.is_finite() {
        return 1.0;
    }
    let t = tempo.clamp(MIN_TEMPO, MAX_TEMPO);
    if (t - 1.0).abs() < 1e-9 {
        1.0
    } else {
        t
    }
}

/// `ssstretch::Stretch` jest `!Send` (nieprzezroczysty typ C++ w cxx).
struct SendStretch(ssstretch::Stretch);

// SAFETY: obiekt Signalsmith Stretch to zwykłe dane C++ (bufory, generator losowy) bez
// powiązania z wątkiem i bez współdzielonego stanu; używamy go zawsze przez `&mut`, więc
// naraz tylko z jednego wątku. Przeniesienie między wątkami jest bezpieczne.
unsafe impl Send for SendStretch {}

impl std::ops::Deref for SendStretch {
    type Target = ssstretch::Stretch;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SendStretch {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Signalsmith Stretch z wyrównaniem wyjścia do czasu wejścia.
struct Stretcher {
    inner: SendStretch,
    channels: usize,
    block: usize,
    interval: usize,
    in_lat: usize,
    out_lat: usize,
    pre: Vec<Vec<f32>>,
    discard: Vec<Vec<f32>>,
}

impl Stretcher {
    fn new(channels: usize, sample_rate: u32) -> Self {
        let mut inner = SendStretch(ssstretch::Stretch::with_seed(STRETCH_SEED));
        // presetDefault: okno 120 ms, krok 30 ms – rozmiary zależą od częstotliwości.
        // Częstotliwość 0–1 Hz wywraca kod C++, a ogromna zawiesza przygotowanie buforów
        // (P3-W1). `decode::open` odrzuca takie pliki, ale strumień może przyjść też z innego
        // źródła – dlatego ograniczamy ją także tutaj (kanały: 1–2 z `SchedReader`).
        let rate = sample_rate.clamp(MIN_SAMPLE_RATE, MAX_SAMPLE_RATE);
        let channels = channels.clamp(1, MAX_CHANNELS);
        inner.preset_default(channels as i32, rate as f32);
        let block = inner.block_samples().max(1) as usize;
        let interval = inner.interval_samples().max(1) as usize;
        let in_lat = inner.input_latency().max(0) as usize;
        let out_lat = inner.output_latency().max(0) as usize;
        Self {
            inner,
            channels,
            block,
            interval,
            in_lat,
            out_lat,
            pre: vec![vec![0.0; block + interval]; channels],
            discard: vec![vec![0.0; out_lat.max(1)]; channels],
        }
    }

    /// Ile ramek historii przed kursorem trzeba trzymać, by móc przestawić stretcher.
    fn history(&self) -> u64 {
        (2 * (self.block + self.interval)) as u64
    }

    /// Przygotowuje stretcher tak, by następna ramka wyjścia odpowiadała czasowi `t`
    /// (pre-roll + odrzucenie `outputLatency` ramek). Zwraca kursor wejścia.
    fn prime(&mut self, fifo: &mut Fifo, reader: &mut SchedReader, t: u64, tempo: f64) -> u64 {
        self.inner.reset();
        let seek_end = t + self.in_lat as u64;
        let n_in = (self.out_lat as f64 * tempo).round() as usize;
        fifo.ensure(reader, seek_end + n_in as u64);

        let pre_len = self.block + self.interval;
        for (c, pre) in self.pre.iter_mut().enumerate() {
            fifo.copy_into(c, seek_end as i64 - pre_len as i64, &mut pre[..pre_len]);
        }
        let mut ptrs = [std::ptr::null::<f32>(); MAX_CHANNELS];
        for (p, pre) in ptrs.iter_mut().zip(&self.pre) {
            *p = pre.as_ptr();
        }
        // SAFETY: `ptrs[..channels]` wskazują na bufory o długości `pre_len`.
        unsafe {
            self.inner
                .seek(&ptrs[..self.channels], pre_len as i32, tempo);
        }

        let mut discard = std::mem::take(&mut self.discard);
        let inputs = fifo.slices(self.channels, seek_end, n_in);
        let out_lat = self.out_lat;
        self.process(&inputs, n_in, &mut discard, 0, out_lat);
        self.discard = discard;
        seek_end + n_in as u64
    }

    /// `n_in` ramek wejścia → `out[c][at..at + n_out]`.
    fn process(
        &mut self,
        input: &[&[f32]; MAX_CHANNELS],
        n_in: usize,
        out: &mut [Vec<f32>],
        at: usize,
        n_out: usize,
    ) {
        let mut ip = [std::ptr::null::<f32>(); MAX_CHANNELS];
        let mut op = [std::ptr::null_mut::<f32>(); MAX_CHANNELS];
        for c in 0..self.channels {
            assert!(input[c].len() >= n_in, "za mało wejścia");
            assert!(out[c].len() >= at + n_out, "za mały bufor wyjścia");
            ip[c] = input[c].as_ptr();
            op[c] = out[c][at..].as_mut_ptr();
        }
        // SAFETY: wskaźniki wejścia mają ≥ n_in próbek, wyjścia ≥ n_out (sprawdzone wyżej);
        // Signalsmith czyta wejście tylko z [0, n_in), pisze wyjście tylko do [0, n_out).
        unsafe {
            self.inner.process(
                &ip[..self.channels],
                n_in as i32,
                &mut op[..self.channels],
                n_out as i32,
            );
        }
    }
}

/// Bufor wejścia (planarny) indeksowany czasem harmonogramu: historia + to, co przeczytano
/// z wyprzedzeniem.
struct Fifo {
    data: Vec<Vec<f32>>,
    head: usize,
    start: u64,
}

impl Fifo {
    fn new(channels: usize) -> Self {
        Self {
            data: vec![Vec::new(); channels],
            head: 0,
            start: 0,
        }
    }

    fn reset(&mut self, t: u64) {
        for v in &mut self.data {
            v.clear();
        }
        self.head = 0;
        self.start = t;
    }

    fn len(&self) -> usize {
        self.data[0].len() - self.head
    }

    fn end(&self) -> u64 {
        self.start + self.len() as u64
    }

    /// Czyta z harmonogramu, aż bufor sięgnie czasu `until` (za końcem – zera).
    fn ensure(&mut self, reader: &mut SchedReader, until: u64) {
        debug_assert_eq!(reader.position().max(self.end()), self.end());
        while self.end() < until {
            let need = ((until - self.end()) as usize).min(READ_CHUNK);
            let old = self.data[0].len();
            for v in &mut self.data {
                v.resize(old + need, 0.0);
            }
            reader.read(&mut self.data, old, need);
        }
    }

    fn slices(&self, channels: usize, t: u64, n: usize) -> [&[f32]; MAX_CHANNELS] {
        let i = self.head + (t - self.start) as usize;
        let ch0 = &self.data[0][i..i + n];
        let ch1 = &self.data[channels.min(MAX_CHANNELS) - 1][i..i + n];
        [ch0, ch1]
    }

    /// Kopiuje ramki od czasu `t` (może być ujemny lub poza buforem – wtedy zera).
    fn copy_into(&self, c: usize, t: i64, out: &mut [f32]) {
        let start = self.start as i64;
        let end = self.end() as i64;
        let lo = t.clamp(start, end);
        let hi = (t + out.len() as i64).clamp(start, end);
        out.fill(0.0);
        if hi > lo {
            let dst = (lo - t) as usize;
            let src = self.head + (lo - start) as usize;
            let n = (hi - lo) as usize;
            out[dst..dst + n].copy_from_slice(&self.data[c][src..src + n]);
        }
    }

    /// Zapomina dane sprzed czasu `t` (z rzadkim przesunięciem pamięci).
    fn trim_before(&mut self, t: u64) {
        if t <= self.start {
            return;
        }
        let drop = ((t - self.start) as usize).min(self.len());
        self.head += drop;
        self.start += drop as u64;
        if self.head >= 1 << 16 && self.head * 2 >= self.data[0].len() {
            let head = self.head;
            for v in &mut self.data {
                v.drain(..head);
            }
            self.head = 0;
        }
    }

    /// Przesuwa oś czasu bufora (zmiana harmonogramu bez przerwy).
    fn shift(&mut self, d: i64) {
        self.start = self.start.saturating_add_signed(d);
    }
}

#[derive(Clone, Copy, Debug)]
enum Path {
    /// Tempo 1,0×: ramki prosto z bufora.
    Bypass { cursor: u64 },
    /// Stretcher; `cursor` = czas następnej ramki wejścia, `acc` = ułamek ramki.
    Stretch { cursor: u64, acc: f64 },
}

impl Path {
    fn cursor(&self) -> u64 {
        match *self {
            Path::Bypass { cursor } | Path::Stretch { cursor, .. } => cursor,
        }
    }

    fn shift(&mut self, d: i64) {
        match self {
            Path::Bypass { cursor } | Path::Stretch { cursor, .. } => {
                *cursor = cursor.saturating_add_signed(d);
            }
        }
    }
}

/// Wynik jednego wywołania [`Renderer::render`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderChunk {
    /// Ramki wpisane do bufora.
    pub frames: usize,
    /// Czas harmonogramu (ramki źródła) pierwszej ramki.
    pub pos: f64,
    /// Przyrost czasu harmonogramu na ramkę wyjścia (= tempo).
    pub step: f64,
    /// To był ostatni kawałek harmonogramu.
    pub end: bool,
}

/// Wynik podmiany harmonogramu w trakcie odtwarzania.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleSwap {
    /// Odcinek, który gra i jest już przygotowany, jest taki sam – bez przerwy.
    Seamless,
    /// Zmiana dotyczy bieżącego miejsca – przeskok do podanego czasu nowego harmonogramu.
    Seeked(u64),
}

/// Potok: harmonogram → (bypass | time-stretch) → bufor planarny w częstotliwości źródła.
pub struct Renderer {
    reader: SchedReader,
    fifo: Fifo,
    stretcher: Stretcher,
    channels: usize,
    path: Path,
    out_pos: f64,
    /// Tempo bieżącej ścieżki.
    active_tempo: f64,
    /// Tempo zamówione (stosowane przy najbliższym `render`).
    target: f64,
    /// Wygasająca (stara) ścieżka na czas przenikania.
    xbuf: Vec<Vec<f32>>,
    xfade_len: usize,
    xfade_pos: Option<usize>,
    /// Początek nowej ścieżki (stretch) wyrenderowany z góry: przenikanie zaczyna się od
    /// miejsca, które fazą najlepiej pasuje do wygasającej ścieżki 1,0×.
    pending: Vec<Vec<f32>>,
    pending_pos: Option<usize>,
    align_range: usize,
    /// Plan zakresów: oś renderera to wtedy czas planu ([`RangePlan`]).
    plan: Option<Arc<RangePlan>>,
    end_fade: usize,
    /// Stan strumienia sekwencji (gdy renderer gra sekwencję).
    seq: Option<Arc<Mutex<SeqState>>>,
}

impl Renderer {
    pub fn new(stream: Box<dyn AudioStream>, schedule: Arc<Schedule>) -> Self {
        let reader = SchedReader::new(stream, schedule);
        let channels = reader.channels();
        let sr = reader.sample_rate();
        let xfade_len = ((XFADE_SECS * f64::from(sr)) as usize).max(16);
        let align_range = ((ALIGN_SECS * f64::from(sr)) as usize).max(1);
        let mut r = Self {
            fifo: Fifo::new(channels),
            stretcher: Stretcher::new(channels, sr),
            reader,
            channels,
            path: Path::Bypass { cursor: 0 },
            out_pos: 0.0,
            active_tempo: 1.0,
            target: 1.0,
            xbuf: vec![vec![0.0; xfade_len]; channels],
            xfade_len,
            xfade_pos: None,
            pending: vec![vec![0.0; xfade_len + align_range]; channels],
            pending_pos: None,
            align_range,
            plan: None,
            end_fade: ((END_FADE_SECS * f64::from(sr)) as usize).max(4),
            seq: None,
        };
        r.seek(0);
        r
    }

    /// Renderer sekwencji segmentów ([`SequenceLayout`]), ustawiony na czas `start` osi
    /// sekwencji. Uruchamia wątek wczytujący segmenty w tle (zaczyna od `start`).
    pub fn for_sequence(layout: &Arc<SequenceLayout>, start: u64) -> Self {
        let (stream, state) = SeqStream::new(layout.clone(), start);
        let mut r = Self::new(Box::new(stream), Arc::new(layout.schedule()));
        r.seq = Some(state);
        r.seek(start);
        r
    }

    /// Bieżący układ sekwencji (`None` – renderer pliku).
    pub fn sequence(&self) -> Option<Arc<SequenceLayout>> {
        self.seq.as_ref().map(|s| lock_state(s).layout().clone())
    }

    /// Czy wątek wczytujący ma już w pamięci całe okno wokół bieżącego miejsca (testy,
    /// pomiary; dla pliku zawsze `true`).
    pub fn sequence_ready(&self) -> bool {
        self.seq
            .as_ref()
            .is_none_or(|s| lock_state(s).loader().is_idle())
    }

    /// Błędy wczytywania segmentów sekwencji od ostatniego wywołania (fragment zagrano ciszą).
    pub fn take_sequence_errors(&mut self) -> Vec<String> {
        self.seq
            .as_ref()
            .map_or_else(Vec::new, |s| lock_state(s).loader().take_errors())
    }

    /// Podmienia listę segmentów sekwencji (ten sam format – [`SequenceLayout::same_format`]).
    /// `playing_pos` – czas osi sekwencji, który właśnie słychać.
    ///
    /// Jeśli od `playing_pos` do końca tego, co już przygotowano, nowa lista gra to samo
    /// (np. dodano segment na końcu, usunięto albo przestawiono segment, który nie gra) –
    /// zmiana jest bez przerwy, a pozycja przesuwa się razem z grającym segmentem. W
    /// przeciwnym razie przeskok do tego samego miejsca grającego segmentu (albo do
    /// następnego, jeśli grający usunięto) – [`SequenceLayout::map_time`].
    pub fn apply_sequence(
        &mut self,
        layout: Arc<SequenceLayout>,
        playing_pos: Option<u64>,
    ) -> ScheduleSwap {
        let Some(st) = self.seq.clone() else {
            return ScheduleSwap::Seamless;
        };
        let old = lock_state(&st).layout().clone();
        debug_assert!(old.same_format(&layout), "inny format sekwencji");
        let now = self.out_pos.round() as u64;
        let schedule = Arc::new(layout.schedule());
        if let Some(plan) = self.plan.take() {
            // Plan zakresów kończy się: przeskok do tego samego miejsca na nowej osi.
            let at = plan.to_schedule(playing_pos.unwrap_or(now));
            let target = old.map_time(&layout, at);
            lock_state(&st).apply(layout, 0);
            self.reader.set_schedule(schedule, 0);
            self.reader.forget_decoded();
            self.seek(target);
            return ScheduleSwap::Seeked(target);
        }
        let a = playing_pos.map_or(now, |p| p.min(now));
        let d = old.map_time(&layout, a) as i64 - a as i64;
        let b = self.fifo.end().max(self.reader.position());
        // Koniec już wyrenderowany (blok końca w kolejce) – tylko przeskok.
        if !self.is_finished() && old.same_content(&layout, a, b, d) {
            lock_state(&st).apply(layout, d);
            self.fifo.trim_before(a);
            self.fifo.shift(d);
            self.path.shift(d);
            self.out_pos = (self.out_pos + d as f64).max(0.0);
            let reader_pos = self.reader.position().saturating_add_signed(d);
            self.reader.set_schedule(schedule, reader_pos);
            self.reader.forget_decoded();
            return ScheduleSwap::Seamless;
        }
        let target = old.map_time(&layout, playing_pos.unwrap_or(now));
        lock_state(&st).apply(layout, 0);
        self.reader.set_schedule(schedule, 0);
        self.reader.forget_decoded();
        self.seek(target);
        ScheduleSwap::Seeked(target)
    }

    /// Gra tylko zakresy planu (`None` – cały harmonogram) i przeskakuje do czasu `t` nowej
    /// osi (czas planu albo harmonogramu). Na końcu planu wyjście wycisza się w ostatnich
    /// 5 ms i kończy dokładnie w punkcie końca, a do time-stretchu nie trafia nic zza niego
    /// (także przy 0,25×).
    pub fn set_ranges(&mut self, plan: Option<Arc<RangePlan>>, t: u64) {
        self.reader.set_plan(plan.as_deref());
        self.plan = plan;
        self.seek(t);
    }

    /// Bieżący plan zakresów.
    pub fn ranges(&self) -> Option<&Arc<RangePlan>> {
        self.plan.as_ref()
    }

    /// Podmienia harmonogram razem z planem zakresów i przeskakuje do czasu `t` nowej osi
    /// (zmiana harmonogramu w trakcie odtwarzania zakresów).
    pub fn replace_schedule(
        &mut self,
        schedule: Arc<Schedule>,
        plan: Option<Arc<RangePlan>>,
        t: u64,
    ) {
        self.reader.set_schedule(schedule, 0);
        self.set_ranges(plan, t);
    }

    /// Pozycja w czasie harmonogramu (przy planie – przeliczona z czasu planu).
    pub fn schedule_position(&self) -> u64 {
        let u = self.out_pos.round() as u64;
        self.plan.as_ref().map_or(u, |p| p.to_schedule(u))
    }

    /// Koniec renderowania: koniec harmonogramu albo planu zakresów.
    fn end_limit(&self) -> u64 {
        self.reader.len()
    }

    /// Kanały wyjścia (1 albo 2).
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Częstotliwość wyjścia = częstotliwość źródła.
    pub fn sample_rate(&self) -> u32 {
        self.reader.sample_rate()
    }

    pub fn schedule(&self) -> &Arc<Schedule> {
        self.reader.schedule()
    }

    /// Czas harmonogramu następnej ramki wyjścia.
    pub fn position(&self) -> f64 {
        self.out_pos
    }

    pub fn is_finished(&self) -> bool {
        self.out_pos >= self.end_limit() as f64
    }

    /// Tempo zamówione (obowiązuje od następnego `render`).
    pub fn tempo(&self) -> f64 {
        self.target
    }

    pub fn set_tempo(&mut self, tempo: f64) {
        self.target = clamp_tempo(tempo);
    }

    /// Opóźnienie stretchera (wejście + wyjście) w ramkach – tylko informacyjnie.
    pub fn stretch_latency_frames(&self) -> usize {
        self.stretcher.in_lat + self.stretcher.out_lat
    }

    /// Błąd dekodera z ostatniego renderowania (fragment zastąpiono ciszą).
    pub fn take_error(&mut self) -> Option<DecodeError> {
        self.reader.take_error()
    }

    /// Przeskok: następna ramka wyjścia odpowiada dokładnie czasowi `t` harmonogramu.
    pub fn seek(&mut self, t: u64) {
        let t = t.min(self.end_limit());
        self.xfade_pos = None;
        self.pending_pos = None;
        let pre = (self.stretcher.block + self.stretcher.interval) as u64;
        self.reader.seek(t.saturating_sub(pre));
        self.fifo.reset(self.reader.position());
        self.out_pos = t as f64;
        if self.target == 1.0 {
            self.path = Path::Bypass { cursor: t };
            self.active_tempo = 1.0;
        } else {
            let cursor = self
                .stretcher
                .prime(&mut self.fifo, &mut self.reader, t, self.target);
            self.path = Path::Stretch { cursor, acc: 0.0 };
            self.active_tempo = self.target;
        }
    }

    /// Podmienia harmonogram (np. po zmianie długości pauzy). `playing_pos` – czas
    /// (starego harmonogramu), który właśnie słychać; `None` = nieznany.
    ///
    /// Jeśli od `playing_pos` do końca tego, co już przygotowano, oba harmonogramy dają ten
    /// sam dźwięk, tylko przesunięty w czasie – zmiana jest bez przerwy. W przeciwnym razie
    /// następuje przeskok do odpowiadającego miejsca nowego harmonogramu.
    ///
    /// Przy planie zakresów plan się kończy (przeskok do odpowiadającego miejsca nowego
    /// harmonogramu); żeby go zachować, użyj [`Self::replace_schedule`].
    pub fn set_schedule(
        &mut self,
        schedule: Arc<Schedule>,
        playing_pos: Option<u64>,
    ) -> ScheduleSwap {
        let old = self.schedule().clone();
        let now = self.out_pos.round() as u64;
        if let Some(plan) = self.plan.take() {
            let at = plan.to_schedule(playing_pos.unwrap_or(now));
            let target = schedule.to_schedule(old.to_source(at));
            self.reader.set_schedule(schedule, 0);
            self.seek(target);
            return ScheduleSwap::Seeked(target);
        }
        let a = playing_pos.map_or(self.fifo.start, |p| p.min(now));
        let b = (self.fifo.end() + self.reader.fade_frames() + 1).min(old.len());
        // Za końcem starego harmonogramu bufor ma zera – nowy musi kończyć się w tym samym miejscu.
        let zero_tail = self.fifo.end() > old.len();
        // Koniec już wyrenderowany (blok końca w kolejce) – tylko przeskok.
        let finished = self.is_finished();
        let swap = same_mapping(&old, &schedule, a, b)
            .filter(|_| !finished)
            .filter(|&d| !zero_tail || schedule.len() as i64 == old.len() as i64 + d);
        if let Some(d) = swap {
            self.fifo.trim_before(a);
            self.fifo.shift(d);
            self.path.shift(d);
            self.out_pos = (self.out_pos + d as f64).max(0.0);
            let reader_pos = self.reader.position().saturating_add_signed(d);
            self.reader.set_schedule(schedule, reader_pos);
            return ScheduleSwap::Seamless;
        }
        let at = playing_pos.unwrap_or(now);
        let target = schedule.to_schedule(old.to_source(at));
        self.reader.set_schedule(schedule, 0);
        self.seek(target);
        ScheduleSwap::Seeked(target)
    }

    /// Renderuje do `out[c][..n]` (n ≤ `max_frames`, każdy `out[c]` musi mieć tyle miejsca).
    /// `frames == 0` tylko na końcu harmonogramu.
    pub fn render(&mut self, out: &mut [Vec<f32>], max_frames: usize) -> RenderChunk {
        let len = self.end_limit() as f64;
        if self.out_pos >= len || max_frames == 0 {
            return RenderChunk {
                frames: 0,
                pos: self.out_pos,
                step: self.active_tempo,
                end: self.out_pos >= len,
            };
        }
        // Nowa zmiana tempa dopiero po zakończeniu poprzedniego przejścia (≤ ok. 30 ms).
        if self.xfade_pos.is_none() && self.pending_pos.is_none() {
            self.maybe_switch_path();
        }
        let step = self.active_tempo;
        let remaining = ((len - self.out_pos) / step).ceil().max(1.0) as usize;
        let mut n = max_frames.min(remaining);

        if let Some(pp) = self.pending_pos {
            let total = self.pending[0].len();
            n = n.min(total - pp);
            for (o, p) in out.iter_mut().zip(&self.pending).take(self.channels) {
                o[..n].copy_from_slice(&p[pp..pp + n]);
            }
            self.pending_pos = (pp + n < total).then_some(pp + n);
        } else {
            produce(
                &mut self.path,
                step,
                &mut self.fifo,
                &mut self.reader,
                &mut self.stretcher,
                out,
                n,
            );
        }
        if let Some(xp) = self.xfade_pos {
            let len = self.xfade_len;
            for k in 0..n.min(len - xp) {
                let w = raised_cosine((xp + k + 1) as f64 / len as f64) as f32;
                for (o, x) in out.iter_mut().zip(&self.xbuf).take(self.channels) {
                    o[k] = o[k] * w + x[xp + k] * (1.0 - w);
                }
            }
            self.xfade_pos = (xp + n < len).then_some(xp + n);
        }
        if self.plan.is_some() {
            // Koniec planu zakresów: wyjście wycisza się do zera dokładnie w punkcie końca
            // (ogona time-stretchu za nim nie renderujemy).
            let fade = self.end_fade as f64;
            for k in 0..n {
                let rem = (len - (self.out_pos + k as f64 * step)) / step;
                if rem < fade {
                    let g = raised_cosine(rem / fade) as f32;
                    for o in out.iter_mut().take(self.channels) {
                        o[k] *= g;
                    }
                }
            }
        }

        let chunk = RenderChunk {
            frames: n,
            pos: self.out_pos,
            step,
            end: self.out_pos + n as f64 * step >= len,
        };
        self.out_pos += n as f64 * step;
        let keep = self.path.cursor().min(self.out_pos as u64);
        self.fifo
            .trim_before(keep.saturating_sub(self.stretcher.history()));
        chunk
    }

    /// Przejście bypass ↔ stretch albo zmiana tempa w ścieżce stretch, gdy zamówione tempo
    /// tego wymaga.
    fn maybe_switch_path(&mut self) {
        match self.path {
            Path::Bypass { cursor } if self.target != 1.0 => {
                // Stara ścieżka (1,0×) gra dalej od `cursor`.
                self.fifo
                    .ensure(&mut self.reader, cursor + self.xfade_len as u64);
                for (c, x) in self.xbuf.iter_mut().enumerate() {
                    self.fifo.copy_into(c, cursor as i64, x);
                }
                self.start_stretch(cursor);
            }
            Path::Stretch { .. } if self.target != 1.0 && self.target != self.active_tempo => {
                // Tempo ≠ 1,0 → inne tempo ≠ 1,0 (P3-W3). Stara ścieżka (dotychczasowe tempo,
                // zgodna z `out_pos`) gra jeszcze przez czas przenikania, potem stretcher
                // startuje od nowa w miejscu, które właśnie słychać – bez przeskoku dźwięku
                // o `outputLatency × Δtempo` i z pozycją zgodną z dźwiękiem.
                let mut old = self.path;
                let mut xbuf = std::mem::take(&mut self.xbuf);
                produce(
                    &mut old,
                    self.active_tempo,
                    &mut self.fifo,
                    &mut self.reader,
                    &mut self.stretcher,
                    &mut xbuf,
                    self.xfade_len,
                );
                self.xbuf = xbuf;
                self.start_stretch(self.out_pos.round() as u64);
            }
            Path::Stretch { .. } if self.target == 1.0 => {
                // Stara ścieżka (stretch) na czas przenikania, potem wybór miejsca w
                // oryginale najlepiej pasującego fazą (korelacja ± kilka ms).
                let mut old = self.path;
                let mut xbuf = std::mem::take(&mut self.xbuf);
                produce(
                    &mut old,
                    self.active_tempo,
                    &mut self.fifo,
                    &mut self.reader,
                    &mut self.stretcher,
                    &mut xbuf,
                    self.xfade_len,
                );
                let p0 = self.out_pos.round() as u64;
                let p = self.best_alignment(p0, &xbuf);
                self.xbuf = xbuf;
                self.path = Path::Bypass { cursor: p };
                self.out_pos = p as f64;
                self.active_tempo = 1.0;
                self.xfade_pos = Some(0);
            }
            Path::Stretch { .. } | Path::Bypass { .. } => {}
        }
    }

    /// Uruchamia stretcher w tempie `target` od czasu `at` harmonogramu; `xbuf` zawiera już
    /// wygasającą starą ścieżkę od tego samego miejsca. Nowa ścieżka jest renderowana z
    /// zapasem `align_range` ramek; przenikanie zaczyna się od przesunięcia `k`, przy którym
    /// fazy obu ścieżek się zgadzają.
    fn start_stretch(&mut self, at: u64) {
        let input = self
            .stretcher
            .prime(&mut self.fifo, &mut self.reader, at, self.target);
        self.path = Path::Stretch {
            cursor: input,
            acc: 0.0,
        };
        self.active_tempo = self.target;
        let total = self.pending[0].len();
        produce(
            &mut self.path,
            self.active_tempo,
            &mut self.fifo,
            &mut self.reader,
            &mut self.stretcher,
            &mut self.pending,
            total,
        );
        let cand: Vec<&[f32]> = self.pending.iter().map(Vec::as_slice).collect();
        let k = best_offset(&self.xbuf, &cand, self.xfade_len, self.align_range, 0);
        self.out_pos = at as f64 + k as f64 * self.active_tempo;
        self.pending_pos = Some(k);
        self.xfade_pos = Some(0);
    }

    /// Czas w oryginale (wokół `p0`), od którego dźwięk najlepiej pasuje do `reference`.
    fn best_alignment(&mut self, p0: u64, reference: &[Vec<f32>]) -> u64 {
        let r = self.align_range as u64;
        let lo = p0.saturating_sub(r).max(self.fifo.start);
        let hi = p0 + r;
        self.fifo
            .ensure(&mut self.reader, hi + self.xfade_len as u64);
        let i = self.fifo.head + (lo - self.fifo.start) as usize;
        let cand: Vec<&[f32]> = self.fifo.data.iter().map(|d| &d[i..]).collect();
        let k = best_offset(
            reference,
            &cand,
            self.xfade_len,
            (hi - lo) as usize,
            (p0.max(lo) - lo) as usize,
        );
        lo + k as u64
    }
}

/// Przesunięcie `k ≤ max_k`, przy którym `cand[c][k..k + len]` najlepiej pasuje fazą do
/// `reference[c][..len]` (korelacja znormalizowana energią kandydata); przy remisie
/// (np. cisza) – najbliższe `prefer`.
fn best_offset(
    reference: &[Vec<f32>],
    cand: &[&[f32]],
    len: usize,
    max_k: usize,
    prefer: usize,
) -> usize {
    let mut best = (f64::MIN, prefer.min(max_k));
    for k in 0..=max_k {
        let (mut dot, mut energy) = (0.0f64, 0.0f64);
        for (r, c) in reference.iter().zip(cand) {
            for (a, b) in c[k..k + len].iter().zip(&r[..len]) {
                dot += f64::from(*a) * f64::from(*b);
                energy += f64::from(*a) * f64::from(*a);
            }
        }
        let score = dot / (energy.sqrt() + 1e-9);
        if score > best.0 + 1e-9
            || (score >= best.0 - 1e-9 && k.abs_diff(prefer) < best.1.abs_diff(prefer))
        {
            best = (score, k);
        }
    }
    best.1
}

/// Produkuje `n` ramek ścieżką `path` do `out[c][..n]`.
fn produce(
    path: &mut Path,
    tempo: f64,
    fifo: &mut Fifo,
    reader: &mut SchedReader,
    stretcher: &mut Stretcher,
    out: &mut [Vec<f32>],
    n: usize,
) {
    match path {
        Path::Bypass { cursor } => {
            fifo.ensure(reader, *cursor + n as u64);
            for (c, o) in out.iter_mut().enumerate().take(stretcher.channels) {
                fifo.copy_into(c, *cursor as i64, &mut o[..n]);
            }
            *cursor += n as u64;
        }
        Path::Stretch { cursor, acc } => {
            let total = *acc + n as f64 * tempo;
            let n_in = total.floor() as usize;
            *acc = total - n_in as f64;
            fifo.ensure(reader, *cursor + n_in as u64);
            let inputs = fifo.slices(stretcher.channels, *cursor, n_in);
            stretcher.process(&inputs, n_in, out, 0, n);
            *cursor += n_in as u64;
        }
    }
}

/// Jeśli w oknie `[a, b)` starego harmonogramu oba harmonogramy grają te same ramki
/// (stałe przesunięcie czasu `d`), zwraca `d`.
fn same_mapping(old: &Schedule, new: &Schedule, a: u64, b: u64) -> Option<i64> {
    let d = new.to_schedule(old.to_source(a)) as i64 - a as i64;
    let mut t = a;
    while t < b {
        let o: &Item = &old.items()[old.item_index_at(t)?];
        let nt = t.checked_add_signed(d)?;
        let n: &Item = &new.items()[new.item_index_at(nt)?];
        let same = match (o.kind, n.kind) {
            (ItemKind::Source { from: of }, ItemKind::Source { from: nf }) => {
                of + (t - o.start) == nf + (nt - n.start)
            }
            (ItemKind::Silence, ItemKind::Silence) => true,
            _ => false,
        };
        if !same {
            return None;
        }
        t += (o.end() - t).min(n.end() - nt);
    }
    Some(d)
}

fn raised_cosine(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    0.5 - 0.5 * (std::f64::consts::PI * x).cos()
}
