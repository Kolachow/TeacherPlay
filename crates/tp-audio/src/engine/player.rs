//! Odtwarzacz: publiczne API dla UI i wątek renderujący.
//!
//! Wątki:
//! - wątek UI – [`Player`] (polecenia, odczyt stanu; nic nie blokuje),
//! - `tp-audio-render` – dekodowanie, harmonogram, tempo, kolejka bloków, obsługa
//!   urządzenia (otwieranie, utrata, brak, uśpienie strumienia przy długiej pauzie),
//! - wątek urządzenia (cpal/WASAPI) – tylko [`super::rt::RtOutput::process`].
//!
//! Player → wątek renderujący: kanał `mpsc` (wątek renderujący nie jest czasu
//! rzeczywistego). Pauza i tempo idą atomikami prosto do callbacku/renderera.
//! Wątek renderujący → callback: kolejka SPSC bez blokad i alokacji.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tp_core::schedule::{Schedule, TimeBase};

use super::output::{self, OpenError, OutputHandle, OutputKind};
use super::reader::MAX_CHANNELS;
use super::resample::Resampler;
use super::rt::{out_state, Block, BlockWriter, Shared, NO_GEN};
use super::stretch::{clamp_tempo, Renderer, ScheduleSwap};
use crate::decode::{AudioStream, DecodeError, StreamInfo};

/// Ustawienia odtwarzacza.
#[derive(Clone, Debug)]
pub struct PlayerConfig {
    pub output: OutputKind,
    /// Ile dźwięku (ms) wątek renderujący trzyma przygotowane w kolejce. Zmiana tempa
    /// słychać po mniej więcej tym czasie; przeskok nie czeka na kolejkę.
    pub lead_ms: u32,
    /// Ile dźwięku (ms) wątek renderujący przygotowuje od razu po przeskoku.
    pub first_chunk_ms: u32,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            output: OutputKind::Default,
            lead_ms: 60,
            first_chunk_ms: 30,
        }
    }
}

/// Stan odtwarzania.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    /// Nic nie wczytano.
    Empty,
    Paused,
    Playing,
    /// Odtworzono do końca harmonogramu.
    Ended,
}

/// Stan wyjścia audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputStatus {
    /// Wyjście jeszcze nie otwarte (nic nie wczytano).
    Closed,
    Ready {
        sample_rate: u32,
        channels: u16,
    },
    /// Brak urządzenia wyjściowego – odtwarzacz czeka i próbuje co sekundę.
    NoDevice,
    /// Błąd urządzenia – ponowna próba za chwilę.
    Error,
}

/// Zdarzenia dla UI (np. komunikat o urządzeniu).
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    OutputOpened {
        name: String,
        sample_rate: u32,
        channels: u16,
        /// Urządzenie nie przyjęło częstotliwości pliku – działa awaryjny resampler.
        resampled: bool,
    },
    /// Urządzenie zniknęło albo zmieniło się domyślne – trwa ponowne otwieranie.
    OutputLost,
    NoDevice,
    OutputError(String),
    /// Błąd dekodera; fragment odtworzono jako ciszę.
    DecodeError(String),
    /// Przeskok (seek, „Pomiń pauzę” itd.) słychać; `latency` = od polecenia do pierwszej
    /// próbki w buforze urządzenia (bez opóźnienia samego bufora, patrz `device_latency`).
    SeekCompleted {
        latency: Duration,
    },
}

/// Migawka stanu do UI.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerStatus {
    pub state: PlaybackState,
    /// Pozycja w czasie harmonogramu (ramki źródła).
    pub position: u64,
    /// Pozycja w oryginalnym nagraniu (kursor na widmie).
    pub source_position: u64,
    /// Długość harmonogramu w ramkach.
    pub duration: u64,
    pub sample_rate: u32,
    pub tempo: f64,
    pub output: OutputStatus,
    /// Opóźnienie ostatniego przeskoku: polecenie → pierwsza próbka w buforze urządzenia.
    pub last_seek_latency: Option<Duration>,
    /// Opóźnienie bufora urządzenia (callback → głośnik) według sterownika.
    pub device_latency: Option<Duration>,
    /// Ile razy zabrakło danych (trzaski).
    pub underruns: u32,
}

enum Command {
    Load {
        stream: Box<dyn AudioStream>,
        schedule: Arc<Schedule>,
        epoch: u32,
        gen: u32,
        start: u64,
    },
    Unload {
        gen: u32,
    },
    SetSchedule {
        schedule: Arc<Schedule>,
        epoch: u32,
        gen: u32,
    },
    Seek {
        gen: u32,
        pos: u64,
    },
    Play,
    Shutdown,
}

struct Media {
    info: StreamInfo,
    /// Ostatnie harmonogramy (epoch, harmonogram); ostatni = bieżący.
    schedules: Vec<(u32, Arc<Schedule>)>,
}

impl Media {
    fn schedule(&self) -> &Arc<Schedule> {
        &self
            .schedules
            .last()
            .expect("co najmniej jeden harmonogram")
            .1
    }
}

struct Pending {
    gen: u32,
    target: u64,
    at: Instant,
    /// Mierzyć opóźnienie (przeskok); wczytanie obejmuje też otwieranie urządzenia.
    measure: bool,
}

/// Odtwarzacz jednego nagrania według harmonogramu.
pub struct Player {
    shared: Arc<Shared>,
    tx: Sender<Command>,
    events: Receiver<PlayerEvent>,
    thread: Option<JoinHandle<()>>,
    media: Option<Media>,
    epoch: u32,
    pending: Option<Pending>,
    last_latency: Option<Duration>,
    log: Vec<PlayerEvent>,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    /// Odtwarzacz na domyślnym urządzeniu systemu.
    pub fn new() -> Self {
        Self::with_config(PlayerConfig::default())
    }

    pub fn with_config(config: PlayerConfig) -> Self {
        let shared = Arc::new(Shared::new());
        let (tx, rx) = mpsc::channel();
        let (ev_tx, events) = mpsc::channel();
        let worker = Worker::new(shared.clone(), rx, ev_tx, config);
        let thread = thread::Builder::new()
            .name("tp-audio-render".into())
            .spawn(move || worker.run())
            .expect("nie udało się uruchomić wątku audio");
        Self {
            shared,
            tx,
            events,
            thread: Some(thread),
            media: None,
            epoch: 0,
            pending: None,
            last_latency: None,
            log: Vec::new(),
        }
    }

    /// Otwiera plik i ustawia go w pauzie w czasie `start` harmonogramu.
    pub fn load(
        &mut self,
        path: &Path,
        schedule: Schedule,
        start: u64,
    ) -> Result<StreamInfo, DecodeError> {
        let stream = crate::decode::open(path)?;
        Ok(self.load_stream(stream, schedule, start))
    }

    /// Jak [`Player::load`], ale z gotowym strumieniem (np. [`crate::MemoryStream`]).
    pub fn load_stream(
        &mut self,
        stream: Box<dyn AudioStream>,
        schedule: Schedule,
        start: u64,
    ) -> StreamInfo {
        let info = stream.info().clone();
        let schedule = Arc::new(schedule);
        let start = start.min(schedule.len());
        self.epoch += 1;
        let gen = self.shared.alloc_gen();
        self.media = Some(Media {
            info: info.clone(),
            schedules: vec![(self.epoch, schedule.clone())],
        });
        self.pending = Some(Pending {
            gen,
            target: start,
            at: Instant::now(),
            measure: false,
        });
        self.send(Command::Load {
            stream,
            schedule,
            epoch: self.epoch,
            gen,
            start,
        });
        info
    }

    /// Zamyka nagranie (cisza).
    pub fn unload(&mut self) {
        self.media = None;
        self.pending = None;
        let gen = self.shared.alloc_gen();
        self.send(Command::Unload { gen });
    }

    pub fn is_loaded(&self) -> bool {
        self.media.is_some()
    }

    pub fn info(&self) -> Option<&StreamInfo> {
        self.media.as_ref().map(|m| &m.info)
    }

    /// Bieżący harmonogram.
    pub fn schedule(&self) -> Option<&Arc<Schedule>> {
        self.media.as_ref().map(Media::schedule)
    }

    /// Podmienia harmonogram (zmiana długości/pominięcia pauzy, nowy próg ciszy). Jeśli
    /// zmiana nie dotyczy miejsca, które właśnie gra, odtwarzanie idzie dalej bez przerwy.
    pub fn set_schedule(&mut self, schedule: Schedule) {
        let Some(media) = self.media.as_mut() else {
            return;
        };
        let schedule = Arc::new(schedule);
        let old = media.schedule().clone();
        if let Some(p) = self.pending.as_mut() {
            p.target = schedule.to_schedule(old.to_source(p.target));
        }
        self.epoch += 1;
        media.schedules.push((self.epoch, schedule.clone()));
        if media.schedules.len() > 4 {
            media.schedules.remove(0);
        }
        let gen = self.shared.alloc_gen();
        self.send(Command::SetSchedule {
            schedule,
            epoch: self.epoch,
            gen,
        });
    }

    pub fn play(&mut self) {
        if self.media.is_none() {
            return;
        }
        if self.state() == PlaybackState::Ended {
            self.seek(0);
        }
        self.shared.playing.store(true, Ordering::Release);
        self.send(Command::Play);
    }

    pub fn pause(&mut self) {
        self.shared.playing.store(false, Ordering::Release);
    }

    pub fn toggle(&mut self) {
        if self.state() == PlaybackState::Playing {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Ustawia tempo (0,25–2,0×, bez zmiany wysokości). Zwraca ustawioną wartość.
    pub fn set_tempo(&mut self, tempo: f64) -> f64 {
        let t = clamp_tempo(tempo);
        self.shared.set_tempo(t);
        t
    }

    pub fn tempo(&self) -> f64 {
        self.shared.tempo()
    }

    /// Przeskok do czasu `t` harmonogramu.
    pub fn seek(&mut self, t: u64) {
        let Some(media) = &self.media else {
            return;
        };
        let pos = t.min(media.schedule().len());
        let gen = self.shared.alloc_gen();
        self.pending = Some(Pending {
            gen,
            target: pos,
            at: Instant::now(),
            measure: true,
        });
        self.send(Command::Seek { gen, pos });
    }

    /// Przeskok do miejsca oryginalnego nagrania (klik na widmie).
    pub fn seek_source(&mut self, frame: u64) {
        if let Some(s) = self.schedule().cloned() {
            self.seek(s.to_schedule(frame));
        }
    }

    /// „Pomiń pauzę” – tylko w trakcie pauzy. Zwraca, czy był przeskok.
    pub fn skip_pause(&mut self) -> bool {
        let Some(s) = self.schedule().cloned() else {
            return false;
        };
        match s.skip_pause_target(self.position()) {
            Some(t) => {
                self.seek(t);
                true
            }
            None => false,
        }
    }

    /// „Pomiń ścieżkę” – początek następnego fragmentu z dźwiękiem.
    pub fn skip_sound(&mut self) {
        if let Some(s) = self.schedule().cloned() {
            self.seek(s.next_sound_target(self.position()));
        }
    }

    /// Poprzedni fragment z dźwiękiem (albo początek bieżącego, jeśli gra dłużej niż
    /// `grace_secs`).
    pub fn prev_sound(&mut self, grace_secs: f64) {
        if let Some(s) = self.schedule().cloned() {
            let grace = (grace_secs.max(0.0) * f64::from(s.sample_rate())) as u64;
            self.seek(s.prev_sound_target(self.position(), grace));
        }
    }

    /// Przewinięcie o `secs` (ujemne = wstecz) w czasie harmonogramu albo oryginału.
    pub fn jump(&mut self, secs: f64, base: TimeBase) {
        if let Some(s) = self.schedule().cloned() {
            self.seek(s.jump(self.position(), secs, base));
        }
    }

    /// Pozycja w czasie harmonogramu (to, co słychać; po przeskoku – jego cel).
    pub fn position(&self) -> u64 {
        let Some(media) = &self.media else {
            return 0;
        };
        let cur = media.schedule();
        if let Some(p) = &self.pending {
            if self.shared.cur_gen.load(Ordering::Acquire) < p.gen {
                return p.target.min(cur.len());
            }
        }
        let (ep, pos) = self.shared.position();
        let (cur_epoch, _) = media.schedules.last().expect("harmonogram");
        if ep == epoch16(*cur_epoch) {
            return pos.min(cur.len());
        }
        match media.schedules.iter().find(|(e, _)| epoch16(*e) == ep) {
            Some((_, old)) => cur.to_schedule(old.to_source(pos)),
            None => pos.min(cur.len()),
        }
    }

    /// Pozycja w oryginalnym nagraniu.
    pub fn source_position(&self) -> u64 {
        self.schedule().map_or(0, |s| s.to_source(self.position()))
    }

    pub fn state(&self) -> PlaybackState {
        if self.media.is_none() {
            return PlaybackState::Empty;
        }
        let cur = self.shared.cur_gen.load(Ordering::Acquire);
        let pending = self.pending.as_ref().is_some_and(|p| cur < p.gen);
        if !pending && cur != NO_GEN && self.shared.ended_gen.load(Ordering::Acquire) == cur {
            return PlaybackState::Ended;
        }
        if self.shared.playing.load(Ordering::Acquire) {
            PlaybackState::Playing
        } else {
            PlaybackState::Paused
        }
    }

    /// Migawka stanu (odbiera też zdarzenia z wątku audio).
    pub fn status(&mut self) -> PlayerStatus {
        self.pump();
        let (duration, sample_rate) = self
            .schedule()
            .map_or((0, 0), |s| (s.len(), s.sample_rate()));
        let dev_ns = self.shared.device_latency_ns.load(Ordering::Relaxed);
        PlayerStatus {
            state: self.state(),
            position: self.position(),
            source_position: self.source_position(),
            duration,
            sample_rate,
            tempo: self.tempo(),
            output: self.output_status(),
            last_seek_latency: self.last_latency,
            device_latency: (dev_ns > 0).then(|| Duration::from_nanos(dev_ns)),
            underruns: self.shared.underruns.load(Ordering::Relaxed),
        }
    }

    /// Zdarzenia od ostatniego wywołania.
    pub fn take_events(&mut self) -> Vec<PlayerEvent> {
        self.pump();
        std::mem::take(&mut self.log)
    }

    fn output_status(&self) -> OutputStatus {
        match self.shared.output_state.load(Ordering::Acquire) {
            out_state::OK => OutputStatus::Ready {
                sample_rate: self.shared.output_rate.load(Ordering::Relaxed),
                channels: self.shared.output_channels.load(Ordering::Relaxed) as u16,
            },
            out_state::NO_DEVICE => OutputStatus::NoDevice,
            out_state::ERROR => OutputStatus::Error,
            _ => OutputStatus::Closed,
        }
    }

    /// Odbiera zdarzenia z wątku i rozlicza zakończone przeskoki (pomiar opóźnienia).
    fn pump(&mut self) {
        while let Ok(e) = self.events.try_recv() {
            self.log.push(e);
        }
        if let Some(p) = &self.pending {
            let cur = self.shared.cur_gen.load(Ordering::Acquire);
            if cur >= p.gen {
                if cur == p.gen && p.measure {
                    let started = self.shared.gen_started_ns.load(Ordering::Relaxed);
                    let cmd = self.shared.nanos_since_start(p.at);
                    let latency = Duration::from_nanos(started.saturating_sub(cmd));
                    self.last_latency = Some(latency);
                    self.log.push(PlayerEvent::SeekCompleted { latency });
                }
                self.pending = None;
            }
        }
    }

    fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    /// Test: udaje błąd strumienia (np. odłączenie słuchawek).
    #[doc(hidden)]
    pub fn debug_simulate_output_error(&self) {
        self.shared.stream_error.store(1, Ordering::Release);
    }

    /// Test: urządzenie wirtualne udaje brak urządzenia przy otwieraniu.
    #[doc(hidden)]
    pub fn debug_set_no_device(&self, no_device: bool) {
        self.shared
            .debug_no_device
            .store(no_device, Ordering::Release);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn epoch16(e: u32) -> u16 {
    (e & 0xFFFF) as u16
}

fn ms_frames(ms: u32, rate: u32) -> usize {
    (u64::from(ms) * u64::from(rate) / 1000) as usize
}

const POLL: Duration = Duration::from_millis(2);
const IDLE_WAIT: Duration = Duration::from_millis(100);
const RETRY_NO_DEVICE: Duration = Duration::from_secs(1);
const RETRY_ERROR: Duration = Duration::from_secs(2);
const SUSPEND_AFTER: Duration = Duration::from_secs(2);

struct Out {
    handle: OutputHandle,
    writer: BlockWriter,
    rate: u32,
    channels: usize,
    /// Częstotliwość, o którą prosiliśmy przy otwieraniu (pliku).
    requested: u32,
}

/// Wątek renderujący.
struct Worker {
    shared: Arc<Shared>,
    rx: Receiver<Command>,
    ev: Sender<PlayerEvent>,
    cfg: PlayerConfig,
    out: Option<Out>,
    retry_at: Option<Instant>,
    renderer: Option<Renderer>,
    gen: u32,
    epoch: u32,
    rendered_end: bool,
    /// Po przeskoku: tyle ramek wyrenderuj od razu, niezależnie od kolejki.
    force: usize,
    /// Gdzie wznowić po ponownym otwarciu urządzenia.
    resume_from: Option<u64>,
    planar: Vec<Vec<f32>>,
    resampled: Vec<Vec<f32>>,
    resampler: Option<Resampler>,
    /// Koniec ostatniego kawałka podanego do resamplera (czas, tempo).
    rs_last: (f64, f64),
    idle_since: Option<Instant>,
    suspended: bool,
}

impl Worker {
    fn new(
        shared: Arc<Shared>,
        rx: Receiver<Command>,
        ev: Sender<PlayerEvent>,
        cfg: PlayerConfig,
    ) -> Self {
        Self {
            shared,
            rx,
            ev,
            cfg,
            out: None,
            retry_at: None,
            renderer: None,
            gen: NO_GEN,
            epoch: 0,
            rendered_end: true,
            force: 0,
            resume_from: None,
            planar: vec![Vec::new(); MAX_CHANNELS],
            resampled: vec![Vec::new(); MAX_CHANNELS],
            resampler: None,
            rs_last: (0.0, 1.0),
            idle_since: None,
            suspended: false,
        }
    }

    fn run(mut self) {
        boost_thread_priority();
        loop {
            let first = if self.busy() {
                match self.rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else if self.dormant() {
                // Nic nie gra i strumień wstrzymany: śpij do polecenia (0% CPU).
                match self.rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            } else {
                match self.rx.recv_timeout(IDLE_WAIT) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(cmd) = first {
                if !self.handle(cmd) {
                    return;
                }
                while let Ok(cmd) = self.rx.try_recv() {
                    if !self.handle(cmd) {
                        return;
                    }
                }
            }
            self.service_output();
            self.fill();
            self.manage_suspend();
            if self.busy() {
                thread::sleep(POLL);
            }
        }
    }

    /// Jest co renderować albo kolejka szybko się opróżnia.
    fn busy(&self) -> bool {
        let (Some(out), Some(_)) = (&self.out, &self.renderer) else {
            return false;
        };
        if self.rendered_end || self.suspended {
            return false;
        }
        let playing = self.shared.playing.load(Ordering::Relaxed);
        playing || self.force > 0 || out.writer.free_blocks() > 0 && !self.lead_reached(out)
    }

    /// Nie ma na co czekać poza poleceniem: strumień wstrzymany albo nic nie wczytano.
    fn dormant(&self) -> bool {
        self.suspended || (self.renderer.is_none() && self.out.is_none())
    }

    fn lead_reached(&self, out: &Out) -> bool {
        out.writer.queued_blocks() * out.writer.frames_per_block()
            >= ms_frames(self.cfg.lead_ms, out.rate)
    }

    /// `false` = zakończ wątek.
    fn handle(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Load {
                stream,
                schedule,
                epoch,
                gen,
                start,
            } => {
                let mut r = Renderer::new(stream, schedule);
                r.set_tempo(self.shared.tempo());
                r.seek(start);
                let rate = r.sample_rate();
                self.renderer = Some(r);
                self.epoch = epoch;
                self.begin_gen(gen);
                self.resume_from = None;
                // Inna częstotliwość niż obecne wyjście – otwórz je od nowa.
                if self.out.as_ref().is_some_and(|o| o.requested != rate) {
                    self.close_output();
                    self.retry_at = None;
                }
                self.setup_resampler();
                self.prepare_buffers();
            }
            Command::Unload { gen } => {
                self.renderer = None;
                self.gen = gen;
                self.rendered_end = true;
                if let Some(out) = self.out.as_mut() {
                    // Pusty blok końca nowej generacji: callback wycisza to, co gra.
                    let mut b = Block::new();
                    b.gen = gen;
                    b.epoch = self.epoch;
                    b.end = true;
                    out.writer.push(b);
                }
            }
            Command::SetSchedule {
                schedule,
                epoch,
                gen,
            } => {
                let playing_pos = self.playing_position();
                if let Some(r) = self.renderer.as_mut() {
                    match r.set_schedule(schedule, playing_pos) {
                        ScheduleSwap::Seamless => {
                            self.rendered_end = r.is_finished();
                            self.epoch = epoch;
                        }
                        ScheduleSwap::Seeked(_) => {
                            self.epoch = epoch;
                            self.begin_gen(gen);
                        }
                    }
                }
            }
            Command::Seek { gen, pos } => {
                if let Some(r) = self.renderer.as_mut() {
                    r.set_tempo(self.shared.tempo());
                    r.seek(pos);
                    self.begin_gen(gen);
                }
            }
            Command::Play => self.wake_output(),
            Command::Shutdown => return false,
        }
        true
    }

    fn begin_gen(&mut self, gen: u32) {
        self.gen = gen;
        self.rendered_end = false;
        // Przeskok w długiej pauzie: wznów strumień, żeby nowe miejsce od razu „zaskoczyło”
        // (po SUSPEND_AFTER bezczynności zostanie znów wstrzymany).
        self.wake_output();
        self.force = self
            .out
            .as_ref()
            .map_or(0, |o| ms_frames(self.cfg.first_chunk_ms, o.rate));
        if let Some(rs) = self.resampler.as_mut() {
            rs.reset();
        }
        if let Some(r) = &self.renderer {
            self.rs_last = (r.position(), r.tempo());
        }
    }

    /// Pozycja, którą słychać (jeśli dotyczy bieżącej generacji i harmonogramu).
    fn playing_position(&self) -> Option<u64> {
        let (ep, pos) = self.shared.position();
        let same_gen = self.shared.cur_gen.load(Ordering::Acquire) == self.gen;
        (same_gen && ep == epoch16(self.epoch)).then_some(pos)
    }

    /// Wznawia wstrzymany strumień urządzenia i zeruje licznik bezczynności.
    fn wake_output(&mut self) {
        self.idle_since = None;
        if self.suspended {
            self.suspended = false;
            if let Some(out) = &self.out {
                if !out.handle.resume() {
                    // Obsłuży to `service_output` (ponowne otwarcie, wznowienie w tym miejscu).
                    self.shared.stream_error.store(1, Ordering::Release);
                }
            }
        }
    }

    fn set_out_state(&self, state: u8) {
        self.shared.output_state.store(state, Ordering::Release);
    }

    fn close_output(&mut self) {
        self.out = None;
        self.suspended = false;
        self.resampler = None;
        self.set_out_state(out_state::NONE);
    }

    /// Awaryjny resampler, gdy urządzenie gra w innej częstotliwości niż plik.
    fn setup_resampler(&mut self) {
        self.resampler = match (&self.out, &self.renderer) {
            (Some(o), Some(r)) if o.rate != r.sample_rate() => {
                Some(Resampler::new(r.channels(), r.sample_rate(), o.rate))
            }
            _ => None,
        };
    }

    fn prepare_buffers(&mut self) {
        let fpb = self
            .out
            .as_ref()
            .map_or(1024, |o| o.writer.frames_per_block());
        let step = self.resampler.as_ref().map_or(1.0, Resampler::step);
        let cap = (fpb as f64 * step).ceil() as usize + 8;
        for v in self.planar.iter_mut().chain(self.resampled.iter_mut()) {
            if v.len() < cap.max(fpb) {
                v.resize(cap.max(fpb), 0.0);
            }
        }
    }

    /// Błędy strumienia, ponowne otwieranie, brak urządzenia.
    fn service_output(&mut self) {
        if self.shared.stream_error.swap(0, Ordering::AcqRel) != 0 && self.out.is_some() {
            self.resume_from = self
                .playing_position()
                .or_else(|| self.renderer.as_ref().map(|r| r.position() as u64));
            self.close_output();
            self.set_out_state(out_state::ERROR);
            let _ = self.ev.send(PlayerEvent::OutputLost);
            self.retry_at = None;
        }
        if self.out.is_some() {
            return;
        }
        let Some(rate) = self.renderer.as_ref().map(Renderer::sample_rate) else {
            return; // wyjście otwieramy dopiero, gdy jest co grać
        };
        if self.retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let lead = self.cfg.lead_ms + self.cfg.first_chunk_ms;
        let capacity = |r: u32, ch: usize| {
            let fpb = (super::rt::BLOCK_SAMPLES / ch.max(1)).max(1);
            ms_frames(lead, r).div_ceil(fpb) * 2 + 4
        };
        match output::open(&self.cfg.output, rate, &self.shared, capacity) {
            Ok(o) => {
                self.shared
                    .output_rate
                    .store(o.sample_rate, Ordering::Relaxed);
                self.shared
                    .output_channels
                    .store(o.channels as u32, Ordering::Relaxed);
                self.set_out_state(out_state::OK);
                let resampled = o.sample_rate != rate;
                let _ = self.ev.send(PlayerEvent::OutputOpened {
                    name: o.name.clone(),
                    sample_rate: o.sample_rate,
                    channels: o.channels as u16,
                    resampled,
                });
                self.out = Some(Out {
                    handle: o.handle,
                    writer: o.writer,
                    rate: o.sample_rate,
                    channels: o.channels,
                    requested: rate,
                });
                self.suspended = false;
                self.retry_at = None;
                self.setup_resampler();
                self.prepare_buffers();
                if let Some(pos) = self.resume_from.take() {
                    if let Some(r) = self.renderer.as_mut() {
                        r.seek(pos);
                    }
                    let gen = self.shared.alloc_gen();
                    self.begin_gen(gen);
                } else {
                    let gen = self.gen;
                    self.begin_gen(gen);
                }
            }
            Err(OpenError::NoDevice) => {
                if self.shared.output_state.load(Ordering::Relaxed) != out_state::NO_DEVICE {
                    let _ = self.ev.send(PlayerEvent::NoDevice);
                }
                self.set_out_state(out_state::NO_DEVICE);
                self.retry_at = Some(Instant::now() + RETRY_NO_DEVICE);
            }
            Err(OpenError::Failed(msg)) => {
                if self.shared.output_state.load(Ordering::Relaxed) != out_state::ERROR {
                    let _ = self.ev.send(PlayerEvent::OutputError(msg));
                }
                self.set_out_state(out_state::ERROR);
                self.retry_at = Some(Instant::now() + RETRY_ERROR);
            }
        }
    }

    /// Dopełnia kolejkę bloków do zadanego wyprzedzenia.
    fn fill(&mut self) {
        if self.rendered_end {
            return;
        }
        let (Some(out), Some(r)) = (self.out.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        let fpb = out.writer.frames_per_block();
        let lead = ms_frames(self.cfg.lead_ms, out.rate);
        let pch = r.channels();
        loop {
            if out.writer.free_blocks() == 0 {
                break;
            }
            if out.writer.queued_blocks() * fpb >= lead && self.force == 0 {
                break;
            }
            r.set_tempo(self.shared.tempo());
            let mut block = Block::new();
            block.gen = self.gen;
            block.epoch = self.epoch;
            let (frames, end) = match self.resampler.as_mut() {
                None => {
                    let c = r.render(&mut self.planar, fpb);
                    interleave(&self.planar, pch, c.frames, &mut block.data, out.channels);
                    block.pos = c.pos;
                    block.step = c.step;
                    (c.frames, c.end || c.frames == 0)
                }
                Some(rs) => {
                    let need = rs.input_needed(fpb);
                    let mut fed = 0;
                    let mut src_end = r.is_finished();
                    while fed < need && !src_end {
                        let max = (need - fed).min(self.planar[0].len());
                        let c = r.render(&mut self.planar, max);
                        if c.frames == 0 {
                            src_end = true;
                            break;
                        }
                        rs.push(&self.planar, c.frames);
                        fed += c.frames;
                        self.rs_last = (c.pos + c.frames as f64 * c.step, c.step);
                        src_end = c.end;
                    }
                    let produced = rs.pull(&mut self.resampled, fpb);
                    interleave(
                        &self.resampled,
                        pch,
                        produced,
                        &mut block.data,
                        out.channels,
                    );
                    let (last_end, tempo) = self.rs_last;
                    block.step = rs.step() * tempo;
                    block.pos =
                        last_end - (rs.pending_input() + produced as f64 * rs.step()) * tempo;
                    (produced, src_end && produced < fpb)
                }
            };
            block.frames = frames as u32;
            block.end = end;
            if frames == 0 && !end {
                break;
            }
            out.writer.push(block);
            self.force = self.force.saturating_sub(frames);
            if end {
                self.rendered_end = true;
                break;
            }
        }
        if let Some(e) = r.take_error() {
            let _ = self.ev.send(PlayerEvent::DecodeError(e.to_string()));
        }
    }

    /// Długa pauza (albo koniec): wstrzymaj strumień urządzenia.
    fn manage_suspend(&mut self) {
        let Some(out) = &self.out else {
            self.idle_since = None;
            return;
        };
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let cur = self.shared.cur_gen.load(Ordering::Relaxed);
        let ended = cur != NO_GEN && self.shared.ended_gen.load(Ordering::Relaxed) == cur;
        let quiet = self.shared.silent.load(Ordering::Relaxed);
        let idle = quiet && (!playing || ended || self.renderer.is_none());
        if !idle {
            self.wake_output();
            return;
        }
        let since = *self.idle_since.get_or_insert_with(Instant::now);
        if !self.suspended && since.elapsed() >= SUSPEND_AFTER {
            out.handle.suspend();
            self.suspended = true;
        }
    }
}

/// Kanały przetwarzania (1–2, planarnie) → kanały urządzenia (przeplatane).
fn interleave(planar: &[Vec<f32>], pch: usize, n: usize, data: &mut [f32], och: usize) {
    for (k, frame) in data.chunks_exact_mut(och).take(n).enumerate() {
        match (pch, och) {
            (1, _) => {
                let m = planar[0][k];
                frame[0] = m;
                if och > 1 {
                    frame[1] = m;
                }
            }
            (_, 1) => frame[0] = 0.5 * (planar[0][k] + planar[1][k]),
            _ => {
                frame[0] = planar[0][k];
                frame[1] = planar[1][k];
            }
        }
        // Kanały powyżej stereo zostają zerami (Block::new()).
    }
}

#[cfg(windows)]
fn boost_thread_priority() {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    };
    // SAFETY: pseudo-uchwyt bieżącego wątku; brak innych wymagań.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

#[cfg(not(windows))]
fn boost_thread_priority() {}
