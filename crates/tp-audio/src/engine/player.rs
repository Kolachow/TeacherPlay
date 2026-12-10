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
//!
//! Tryby ([`PlaybackMode`]): plik według harmonogramu, wybrane zakresy (dwuklik na części,
//! zaznaczenie części i pauz – [`Player::play_ranges`]) i sekwencja segmentów z różnych
//! nagrań ([`Player::load_sequence`], dekodowanie w tle w wątku `tp-audio-seqload`).

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tp_core::schedule::{Schedule, TimeBase};

use super::output::{self, OpenError, OutputHandle, OutputKind};
use super::ranges::RangePlan;
use super::reader::MAX_CHANNELS;
use super::resample::Resampler;
use super::rt::{out_state, unpack_pos, Block, BlockWriter, Shared, NO_GEN};
use super::sequence::{SeqPos, SeqSegment, SequenceError, SequenceLayout};
use super::stretch::{clamp_tempo, Renderer, ScheduleSwap};
use crate::decode::{AudioStream, Backend, DecodeError, StreamInfo};
use crate::format::AudioFormat;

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
    /// Pauza – także po dojściu do końca zakresu ([`PlayerEvent::RangeEnded`]).
    Paused,
    Playing,
    /// Odtworzono do końca harmonogramu (albo sekwencji).
    Ended,
}

/// Co gra odtwarzacz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackMode {
    /// Nagranie według harmonogramu (także gdy nic nie wczytano).
    File,
    /// Tylko wybrane zakresy ([`Player::play_ranges`]) – dwuklik na części albo zaznaczenie;
    /// po ostatnim pauza z kursorem na jego końcu. Działa też na osi sekwencji.
    Ranges,
    /// Sekwencja segmentów z różnych nagrań (linia szczegółowa).
    Sequence,
}

/// Który z wybranych zakresów gra ([`Player::play_ranges`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeStatus {
    /// Indeks w [`Player::ranges`] (posortowane, nakładające się złączone).
    pub index: usize,
    /// Liczba zakresów.
    pub count: usize,
    /// Ten zakres (czas harmonogramu, w sekwencji – osi sekwencji).
    pub start: u64,
    pub end: u64,
}

/// Stan sekwencji do UI (kursor na linii szczegółowej i na widmie nagrania).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SequenceStatus {
    /// Indeks segmentu, który gra (albo po którym trwa przerwa).
    pub segment: usize,
    /// Pozycja w źródle tego segmentu (ramki źródła, jego częstotliwość).
    pub source_frame: u64,
    /// Trwa przerwa po segmencie.
    pub in_gap: bool,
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
    /// Zakresy ([`Player::play_ranges`]) odegrane do końca: stan [`PlaybackState::Paused`],
    /// pozycja = `end` (koniec ostatniego zakresu), tryb wraca do pliku/sekwencji (zwykłe
    /// PLAY gra dalej od `end`). `start` – początek pierwszego zakresu.
    RangeEnded {
        start: u64,
        end: u64,
    },
    /// Sekwencja odegrana do końca (stan [`PlaybackState::Ended`]; PLAY – od początku).
    SequenceEnded,
}

/// Migawka stanu do UI.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerStatus {
    pub state: PlaybackState,
    pub mode: PlaybackMode,
    /// Pozycja w czasie harmonogramu (ramki źródła); w sekwencji – na osi sekwencji.
    pub position: u64,
    /// Pozycja w oryginalnym nagraniu (kursor na widmie); w sekwencji – w źródle bieżącego
    /// segmentu (jak `sequence.source_frame`).
    pub source_position: u64,
    /// Chwila odczytu `position` przez urządzenie (callback, który ją zapisał); `None`, gdy
    /// pozycja nie pochodzi z urządzenia (przeskok w toku, nic nie wczytane). UI interpoluje
    /// kursor: `position` + (teraz − `position_at`) × tempo × `sample_rate`.
    pub position_at: Option<Instant>,
    /// Długość harmonogramu (albo sekwencji) w ramkach.
    pub duration: u64,
    /// Częstotliwość ramek `position`/`duration` (w sekwencji – osi sekwencji).
    pub sample_rate: u32,
    /// Który wybrany zakres gra (tylko w trybie zakresów).
    pub range: Option<RangeStatus>,
    /// Stan sekwencji (tylko w trybie sekwencji, `None` dla pustej).
    pub sequence: Option<SequenceStatus>,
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
        renderer: Box<Renderer>,
        epoch: u32,
        gen: u32,
        start: u64,
    },
    Unload {
        gen: u32,
    },
    /// Nowy harmonogram; `plan` – plan zakresów przeniesiony na nowy harmonogram i czas planu,
    /// od którego grać (przeskok).
    SetSchedule {
        schedule: Arc<Schedule>,
        epoch: u32,
        gen: u32,
        plan: Option<(Arc<RangePlan>, u64)>,
    },
    SetSequence {
        layout: Arc<SequenceLayout>,
        epoch: u32,
        gen: u32,
    },
    /// Początek albo koniec trybu zakresów; `pos` w czasie nowej osi (planu albo harmonogramu).
    SetRanges {
        plan: Option<Arc<RangePlan>>,
        epoch: u32,
        gen: u32,
        pos: u64,
    },
    Seek {
        gen: u32,
        pos: u64,
    },
    Play,
    Shutdown,
}

/// Najwięcej zapamiętanych osi czasu (pozycje bloków z kolejki w starszym czasie).
const KEEP_EPOCHS: usize = 4;

/// Oś czasu bloków jednej epoki: harmonogram (w sekwencji – zbudowany z układu), układ
/// sekwencji i plan zakresów. Bloki z kolejki niosą numer epoki i pozycję na jej osi.
#[derive(Clone)]
struct Axis {
    epoch: u32,
    schedule: Arc<Schedule>,
    layout: Option<Arc<SequenceLayout>>,
    plan: Option<Arc<RangePlan>>,
}

impl Axis {
    /// Czas renderera (planu albo harmonogramu) dla czasu harmonogramu `t`.
    fn axis_time(&self, t: u64) -> u64 {
        self.plan
            .as_ref()
            .map_or(t, |p| p.to_plan(t).unwrap_or_else(|| p.next_at_or_after(t)))
    }

    /// Czas harmonogramu dla czasu renderera `u`.
    fn base_time(&self, u: u64) -> u64 {
        self.plan.as_ref().map_or(u, |p| p.to_schedule(u))
    }
}

struct Media {
    info: StreamInfo,
    /// Ostatnie osie czasu; ostatnia = bieżąca.
    axes: Vec<Axis>,
}

impl Media {
    fn cur(&self) -> &Axis {
        self.axes.last().expect("co najmniej jedna oś czasu")
    }

    fn schedule(&self) -> &Arc<Schedule> {
        &self.cur().schedule
    }

    fn layout(&self) -> Option<&Arc<SequenceLayout>> {
        self.cur().layout.as_ref()
    }

    fn plan(&self) -> Option<&Arc<RangePlan>> {
        self.cur().plan.as_ref()
    }

    fn push(&mut self, axis: Axis) {
        self.axes.push(axis);
        if self.axes.len() > KEEP_EPOCHS {
            self.axes.remove(0);
        }
    }

    /// Czas harmonogramu bieżącej osi dla pozycji `pos` bloku z epoki `ep`.
    fn map_position(&self, ep: u16, pos: u64) -> u64 {
        let cur = self.cur();
        let Some(old) = self.axes.iter().rev().find(|a| epoch16(a.epoch) == ep) else {
            return pos;
        };
        let base = old.base_time(pos);
        if old.epoch == cur.epoch || Arc::ptr_eq(&old.schedule, &cur.schedule) {
            return base;
        }
        match (&old.layout, &cur.layout) {
            (Some(o), Some(c)) => o.map_time(c, base),
            _ => cur.schedule.to_schedule(old.schedule.to_source(base)),
        }
    }
}

struct Pending {
    gen: u32,
    target: u64,
    at: Instant,
    /// Mierzyć opóźnienie (przeskok); wczytanie obejmuje też otwieranie urządzenia.
    measure: bool,
}

/// Odtwarzacz: nagranie według harmonogramu, zakres albo sekwencja segmentów.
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
    /// Zdarzenie końca sekwencji już wysłane (do następnego przeskoku).
    seq_end_reported: bool,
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
            seq_end_reported: false,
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
        let renderer = Renderer::new(stream, schedule.clone());
        self.begin_load(info.clone(), schedule, None, renderer, start);
        info
    }

    /// Wczytuje sekwencję segmentów z różnych nagrań (linia szczegółowa) i ustawia ją w
    /// pauzie w miejscu `start`. Pliki są otwierane tutaj (błąd od razu, z numerem
    /// segmentu), dekodowane w tle w wątku `tp-audio-seqload` – najpierw fragment przy
    /// `start`.
    ///
    /// Od tej chwili pozycja, długość, [`Player::seek`], „Pomiń pauzę” (przerwa po
    /// segmencie), „Pomiń ścieżkę”/„Poprzedni” (następny/poprzedni segment), ±N s i zakresy
    /// działają na osi sekwencji ([`SequenceLayout`]).
    pub fn load_sequence(
        &mut self,
        segments: &[SeqSegment],
        start: SeqPos,
    ) -> Result<Arc<SequenceLayout>, SequenceError> {
        let layout = SequenceLayout::build(segments)?;
        self.load_layout(layout.clone(), start);
        Ok(layout)
    }

    /// Zmienia listę segmentów w trakcie (dodanie, usunięcie, zmiana kolejności, inne
    /// przerwy). Jeśli zmiana nie dotyczy miejsca, które właśnie gra, dźwięk idzie dalej bez
    /// przerwy (pozycja przesuwa się razem z grającym segmentem); w przeciwnym razie krótki
    /// przeskok w to samo miejsce grającego segmentu, a gdy go usunięto – na początek
    /// następnego. Stan (gra/pauza) zostaje; tryb zakresów się kończy. Bez wczytanej
    /// sekwencji działa jak `load_sequence(segments, SeqPos::Time(0))`.
    pub fn set_sequence(
        &mut self,
        segments: &[SeqSegment],
    ) -> Result<Arc<SequenceLayout>, SequenceError> {
        let Some(cur) = self.sequence().cloned() else {
            return self.load_sequence(segments, SeqPos::Time(0));
        };
        let layout = cur.rebuild(segments)?;
        if self.state() == PlaybackState::Ended {
            self.pause();
        }
        if !cur.same_format(&layout) {
            // Nowe nagranie wymaga wyższej częstotliwości albo stereo: nowy strumień, to samo
            // miejsce (i to samo granie/pauza).
            let t = cur.map_time(&layout, self.position());
            self.load_layout(layout.clone(), SeqPos::Time(t));
            return Ok(layout);
        }
        if let Some(p) = self.pending.as_mut() {
            p.target = cur.map_time(&layout, p.target);
        }
        self.epoch += 1;
        let epoch = self.epoch;
        if let Some(media) = self.media.as_mut() {
            media.push(Axis {
                epoch,
                schedule: Arc::new(layout.schedule()),
                layout: Some(layout.clone()),
                plan: None,
            });
            media.info.total_frames = Some(layout.len());
        }
        self.seq_end_reported = false;
        let gen = self.shared.alloc_gen();
        self.send(Command::SetSequence {
            layout: layout.clone(),
            epoch,
            gen,
        });
        Ok(layout)
    }

    /// Bieżący układ sekwencji (`None` – nie gra sekwencja).
    pub fn sequence(&self) -> Option<&Arc<SequenceLayout>> {
        self.media.as_ref().and_then(Media::layout)
    }

    /// Przeskok w sekwencji (np. PLAY od znacznika na linii szczegółowej).
    pub fn seek_seq(&mut self, pos: SeqPos) {
        if let Some(t) = self.sequence().map(|l| l.time_of(pos)) {
            self.seek(t);
        }
    }

    fn load_layout(&mut self, layout: Arc<SequenceLayout>, start: SeqPos) {
        let t = layout.time_of(start);
        let renderer = Renderer::for_sequence(&layout, t);
        let info = StreamInfo {
            format: AudioFormat::Wav,
            backend: Backend::Memory,
            sample_rate: layout.sample_rate(),
            channels: layout.channels(),
            total_frames: Some(layout.len()),
        };
        let schedule = renderer.schedule().clone();
        self.begin_load(info, schedule, Some(layout), renderer, t);
    }

    fn begin_load(
        &mut self,
        info: StreamInfo,
        schedule: Arc<Schedule>,
        layout: Option<Arc<SequenceLayout>>,
        renderer: Renderer,
        start: u64,
    ) {
        let start = start.min(schedule.len());
        self.epoch += 1;
        let gen = self.shared.alloc_gen();
        self.media = Some(Media {
            info,
            axes: vec![Axis {
                epoch: self.epoch,
                schedule,
                layout,
                plan: None,
            }],
        });
        self.seq_end_reported = false;
        self.pending = Some(Pending {
            gen,
            target: start,
            at: Instant::now(),
            measure: false,
        });
        self.send(Command::Load {
            renderer: Box::new(renderer),
            epoch: self.epoch,
            gen,
            start,
        });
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

    /// Bieżący harmonogram (w sekwencji – zbudowany z układu: segmenty i przerwy).
    pub fn schedule(&self) -> Option<&Arc<Schedule>> {
        self.media.as_ref().map(Media::schedule)
    }

    /// Podmienia harmonogram (zmiana długości/pominięcia pauzy, nowy próg ciszy). Jeśli
    /// zmiana nie dotyczy miejsca, które właśnie gra, odtwarzanie idzie dalej bez przerwy.
    /// Zakresy ([`Player::play_ranges`]) przechodzą na nowy harmonogram przez czas oryginału
    /// (z krótkim przeskokiem w to samo miejsce). W trybie sekwencji nic nie robi (harmonogram
    /// wynika z [`Player::set_sequence`]).
    pub fn set_schedule(&mut self, schedule: Schedule) {
        let position = self.position();
        let Some(media) = self.media.as_mut() else {
            return;
        };
        if media.layout().is_some() {
            return;
        }
        let schedule = Arc::new(schedule);
        let old = media.schedule().clone();
        let map = |t: u64| schedule.to_schedule(old.to_source(t));
        let plan = media
            .plan()
            .and_then(|p| p.remap(&old, &schedule))
            .map(Arc::new);
        if let Some(p) = self.pending.as_mut() {
            p.target = map(p.target);
        }
        self.epoch += 1;
        media.push(Axis {
            epoch: self.epoch,
            schedule: schedule.clone(),
            layout: None,
            plan: plan.clone(),
        });
        let gen = self.shared.alloc_gen();
        let plan = plan.map(|p| {
            let u = media.cur().axis_time(map(position));
            (p, u)
        });
        if let Some((_, u)) = &plan {
            let target = media.cur().base_time(*u);
            self.pending = Some(Pending {
                gen,
                target,
                at: Instant::now(),
                measure: false,
            });
        }
        self.send(Command::SetSchedule {
            schedule,
            epoch: self.epoch,
            gen,
            plan,
        });
    }

    pub fn play(&mut self) {
        if self.media.is_none() {
            return;
        }
        self.pump();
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
        self.pump();
        if self.state() == PlaybackState::Playing {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Odtwarza tylko zakres `[start, end)` (czas harmonogramu, w sekwencji – osi
    /// sekwencji), np. dwuklik na części. Jak [`Player::play_ranges`] z jednym zakresem.
    pub fn play_range(&mut self, start: u64, end: u64) -> bool {
        self.play_ranges(&[(start, end)])
    }

    /// [`Player::play_range`] w ramkach oryginalnego nagrania – np. część z detekcji ciszy.
    pub fn play_range_source(&mut self, from: u64, to: u64) -> bool {
        match self.schedule().cloned() {
            Some(s) => self.play_range(s.to_schedule(from), s.to_schedule(to)),
            None => false,
        }
    }

    /// Odtwarza tylko podane zakresy `[start, end)` (czas harmonogramu, w sekwencji – osi
    /// sekwencji) – zaznaczone części i pauzy – od początku pierwszego. Zob.
    /// [`Player::play_ranges_from`].
    pub fn play_ranges(&mut self, ranges: &[(u64, u64)]) -> bool {
        self.play_ranges_from(ranges, 0)
    }

    /// Odtwarza tylko podane zakresy, w kolejności czasu, od pierwszego zaznaczonego miejsca
    /// nie wcześniej niż `from` (gdy za ostatnim – od początku pierwszego zakresu).
    ///
    /// - Zakresy sąsiadujące grają jako jeden ciągły odcinek; między niesąsiadującymi nie ma
    ///   przerwy – następny zaczyna się od razu (wyciszenie i narastanie po 5 ms, bez
    ///   trzasku). Pauzy grają tylko te, które są w zakresach.
    /// - Na końcu ostatniego zakresu: pauza z kursorem dokładnie na jego końcu i zdarzenie
    ///   [`PlayerEvent::RangeEnded`]. Przy każdym tempie 0,25–2,0× nie słychać ani jednej
    ///   próbki zza końca ani z niezaznaczonych miejsc.
    /// - Tempo i pauza działają normalnie; [`Player::seek`] w obrębie zakresów zostaje w
    ///   trybie zakresów, poza nimi go kończy; „Pomiń pauzę” i „Pomiń ścieżkę” przechodzą do
    ///   następnego zaznaczonego miejsca.
    ///
    /// Zakresy są sortowane i przycinane, nakładające się łączone ([`Player::ranges`]).
    /// Zwraca `false`, gdy nic nie zostało (wtedy nic się nie zmienia).
    pub fn play_ranges_from(&mut self, ranges: &[(u64, u64)], from: u64) -> bool {
        let Some(media) = &self.media else {
            return false;
        };
        let Some(plan) = RangePlan::new(ranges, media.schedule().len()) else {
            return false;
        };
        let u = match plan.next_at_or_after(from) {
            u if u >= plan.len() => 0,
            u => u,
        };
        let t = plan.to_schedule(u);
        self.set_plan(Some(Arc::new(plan)), t, true);
        self.shared.playing.store(true, Ordering::Release);
        self.send(Command::Play);
        true
    }

    /// Zakresy trybu zakresów (posortowane, nakładające się złączone); `None` poza nim.
    pub fn ranges(&self) -> Option<&[(u64, u64)]> {
        self.media
            .as_ref()
            .and_then(Media::plan)
            .map(|p| p.ranges())
    }

    /// Kończy tryb zakresów bez zatrzymywania: odtwarzanie pójdzie dalej normalnie od
    /// bieżącego miejsca.
    pub fn clear_ranges(&mut self) {
        if self.ranges().is_some() {
            let t = self.position();
            self.set_plan(None, t, false);
        }
    }

    /// Tryb odtwarzania.
    pub fn mode(&self) -> PlaybackMode {
        match &self.media {
            Some(m) if m.plan().is_some() => PlaybackMode::Ranges,
            Some(m) if m.layout().is_some() => PlaybackMode::Sequence,
            _ => PlaybackMode::File,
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

    /// Przeskok do czasu `t` harmonogramu (w sekwencji – osi sekwencji). W trybie zakresów:
    /// w obrębie zakresów zostaje w nim, poza nimi go kończy.
    pub fn seek(&mut self, t: u64) {
        let Some(media) = &self.media else {
            return;
        };
        let t = t.min(media.schedule().len());
        match media.plan().cloned() {
            Some(p) => match p.to_plan(t).filter(|_| t < p.end()) {
                Some(u) => self.seek_axis(u, t, true),
                None => self.set_plan(None, t, true),
            },
            None => self.seek_axis(t, t, true),
        }
    }

    /// Przeskok do czasu `u` bieżącej osi renderera (`target` – ten sam czas w harmonogramie).
    fn seek_axis(&mut self, u: u64, target: u64, measure: bool) {
        let gen = self.shared.alloc_gen();
        self.pending = Some(Pending {
            gen,
            target,
            at: Instant::now(),
            measure,
        });
        self.seq_end_reported = false;
        self.send(Command::Seek { gen, pos: u });
    }

    /// Nowa oś: ten sam harmonogram z planem zakresów (albo bez) i przeskok do czasu `t`
    /// harmonogramu.
    fn set_plan(&mut self, plan: Option<Arc<RangePlan>>, t: u64, measure: bool) {
        let Some(media) = self.media.as_mut() else {
            return;
        };
        self.epoch += 1;
        let cur = media.cur().clone();
        let axis = Axis {
            epoch: self.epoch,
            plan,
            ..cur
        };
        let pos = axis.axis_time(t);
        let target = axis.base_time(pos);
        media.push(axis.clone());
        let gen = self.shared.alloc_gen();
        self.pending = Some(Pending {
            gen,
            target,
            at: Instant::now(),
            measure,
        });
        self.seq_end_reported = false;
        self.send(Command::SetRanges {
            plan: axis.plan,
            epoch: self.epoch,
            gen,
            pos,
        });
    }

    /// Przeskok do miejsca oryginalnego nagrania (klik na widmie).
    pub fn seek_source(&mut self, frame: u64) {
        if let Some(s) = self.schedule().cloned() {
            self.seek(s.to_schedule(frame));
        }
    }

    /// W trybie zakresów: przeskok do pierwszego zaznaczonego miejsca od `t` (za ostatnim
    /// zakresem – jego koniec, czyli koniec trybu zakresów). Poza nim zwykły przeskok.
    fn seek_selected(&mut self, t: u64) {
        match self.media.as_ref().and_then(Media::plan).cloned() {
            Some(p) => {
                let u = p.next_at_or_after(t);
                self.seek_axis(u, p.to_schedule(u), true);
            }
            None => self.seek(t),
        }
    }

    /// „Pomiń pauzę” – tylko w trakcie pauzy (w sekwencji – przerwy po segmencie; w trybie
    /// zakresów – do następnego zaznaczonego miejsca za pauzą). Zwraca, czy był przeskok.
    pub fn skip_pause(&mut self) -> bool {
        let Some(s) = self.schedule().cloned() else {
            return false;
        };
        match s.skip_pause_target(self.position()) {
            Some(t) => {
                self.seek_selected(t);
                true
            }
            None => false,
        }
    }

    /// „Pomiń ścieżkę” – początek następnego fragmentu z dźwiękiem (w sekwencji – segmentu;
    /// w trybie zakresów – następne zaznaczone miejsce od tego fragmentu).
    pub fn skip_sound(&mut self) {
        if let Some(s) = self.schedule().cloned() {
            self.seek_selected(s.next_sound_target(self.position()));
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

    /// Pozycja w czasie harmonogramu, w sekwencji – osi sekwencji (to, co słychać; po
    /// przeskoku – jego cel). Także w trybie zakresów to czas harmonogramu (kursor na widmie).
    pub fn position(&self) -> u64 {
        self.position_pair().0
    }

    /// Chwila, w której callback urządzenia zapisał bieżącą [`Player::position`]; `None`, gdy
    /// pozycja nie pochodzi z urządzenia (przeskok w toku, nic nie wczytane, brak callbacku).
    pub fn position_at(&self) -> Option<Instant> {
        self.position_pair().1
    }

    /// [`Player::position`] i [`Player::position_at`] z jednego spójnego odczytu (ten sam
    /// zapis callbacku – bez skoku kursora, gdy callback trafi między dwa odczyty).
    fn position_pair(&self) -> (u64, Option<Instant>) {
        let Some(media) = &self.media else {
            return (0, None);
        };
        let len = media.schedule().len();
        if let Some(p) = &self.pending {
            if self.shared.cur_gen.load(Ordering::Acquire) < p.gen {
                return (p.target.min(len), None);
            }
        }
        let (packed, ns) = self.shared.position_stamped();
        let (ep, pos) = unpack_pos(packed);
        let at = (ns > 0).then(|| self.shared.t0 + Duration::from_nanos(ns));
        (media.map_position(ep, pos).min(len), at)
    }

    /// Pozycja w oryginalnym nagraniu (w sekwencji – w źródle bieżącego segmentu).
    pub fn source_position(&self) -> u64 {
        let t = self.position();
        match self.sequence() {
            Some(l) => l.locate(t).map_or(0, |loc| loc.source_frame),
            None => self.schedule().map_or(0, |s| s.to_source(t)),
        }
    }

    pub fn state(&self) -> PlaybackState {
        let Some(media) = &self.media else {
            return PlaybackState::Empty;
        };
        if self.reached_end() {
            // Koniec zakresów to pauza (UI dostaje `RangeEnded` przy najbliższym `status`).
            return if media.plan().is_some() {
                PlaybackState::Paused
            } else {
                PlaybackState::Ended
            };
        }
        if self.shared.playing.load(Ordering::Acquire) {
            PlaybackState::Playing
        } else {
            PlaybackState::Paused
        }
    }

    /// Ostatni blok bieżącej generacji (koniec harmonogramu albo planu zakresów) już zagrał.
    fn reached_end(&self) -> bool {
        let cur = self.shared.cur_gen.load(Ordering::Acquire);
        let pending = self.pending.as_ref().is_some_and(|p| cur < p.gen);
        !pending && cur != NO_GEN && self.shared.ended_gen.load(Ordering::Acquire) == cur
    }

    /// Migawka stanu (odbiera też zdarzenia z wątku audio).
    pub fn status(&mut self) -> PlayerStatus {
        self.pump();
        let (duration, sample_rate) = self
            .schedule()
            .map_or((0, 0), |s| (s.len(), s.sample_rate()));
        let dev_ns = self.shared.device_latency_ns.load(Ordering::Relaxed);
        let (position, position_at) = self.position_pair();
        let loc = self.sequence().and_then(|l| l.locate(position));
        let source_position = match (loc, self.sequence()) {
            (Some(l), _) => l.source_frame,
            (None, Some(_)) => 0,
            (None, None) => self.schedule().map_or(0, |s| s.to_source(position)),
        };
        let range = self.media.as_ref().and_then(Media::plan).map(|p| {
            let index = p
                .to_plan(position)
                .map_or(p.ranges().len() - 1, |u| p.index_at(u));
            let (start, end) = p.ranges()[index];
            RangeStatus {
                index,
                count: p.ranges().len(),
                start,
                end,
            }
        });
        PlayerStatus {
            state: self.state(),
            mode: self.mode(),
            position,
            source_position,
            position_at,
            duration,
            sample_rate,
            range,
            sequence: loc.map(|l| SequenceStatus {
                segment: l.segment,
                source_frame: l.source_frame,
                in_gap: l.in_gap,
            }),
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

    /// Odbiera zdarzenia z wątku, rozlicza zakończone przeskoki (pomiar opóźnienia) oraz
    /// koniec zakresów i sekwencji.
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
        if !self.reached_end() {
            return;
        }
        let Some(media) = &self.media else {
            return;
        };
        let (plan, sequence) = (media.plan().cloned(), media.layout().is_some());
        if let Some(p) = plan {
            // Koniec zakresów: pauza z kursorem na końcu ostatniego; renderer przygotowuje
            // dalszy ciąg bez planu, więc zwykłe PLAY od razu gra dalej.
            self.shared.playing.store(false, Ordering::Release);
            self.set_plan(None, p.end(), false);
            self.log.push(PlayerEvent::RangeEnded {
                start: p.start(),
                end: p.end(),
            });
        } else if sequence && !self.seq_end_reported {
            self.seq_end_reported = true;
            self.log.push(PlayerEvent::SequenceEnded);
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
                renderer,
                epoch,
                gen,
                start,
            } => {
                let mut r = *renderer;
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
                plan: Some((plan, pos)),
            } => {
                if let Some(r) = self.renderer.as_mut() {
                    r.set_tempo(self.shared.tempo());
                    r.replace_schedule(schedule, Some(plan), pos);
                    self.epoch = epoch;
                    self.begin_gen(gen);
                }
            }
            Command::SetSchedule {
                schedule,
                epoch,
                gen,
                plan: None,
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
            Command::SetSequence { layout, epoch, gen } => {
                let playing_pos = self.playing_position();
                if let Some(r) = self.renderer.as_mut() {
                    match r.apply_sequence(layout, playing_pos) {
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
            Command::SetRanges {
                plan,
                epoch,
                gen,
                pos,
            } => {
                if let Some(r) = self.renderer.as_mut() {
                    r.set_tempo(self.shared.tempo());
                    r.set_ranges(plan, pos);
                    self.epoch = epoch;
                    self.begin_gen(gen);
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
        for e in r.take_sequence_errors() {
            let _ = self.ev.send(PlayerEvent::DecodeError(e));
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
