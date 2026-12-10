//! Wyjście audio: domyślne urządzenie Windows (cpal/WASAPI) albo urządzenie wirtualne
//! (testy bez karty dźwiękowej).
//!
//! Strumień otwieramy z częstotliwością pliku (cpal włącza AUTOCONVERTPCM, więc Windows
//! sam przelicza ją na format miksera). Liczba kanałów = kanały urządzenia. Gdy domyślne
//! urządzenie się zmieni albo zniknie, cpal zgłasza błąd strumienia – wątek renderujący
//! otwiera wtedy wyjście od nowa (albo czeka na urządzenie, gdy go nie ma).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::rt::{rt_pair, BlockWriter, RtOutput, Shared};

/// Rodzaj wyjścia odtwarzacza.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OutputKind {
    /// Domyślne urządzenie systemu (WASAPI); śledzi jego zmianę i brak.
    #[default]
    Default,
    /// Urządzenie wirtualne: wątek wołający callback co `period_frames` ramek, bez karty
    /// dźwiękowej (testy opóźnień i harmonogramu). `sample_rate: None` = jak plik.
    /// `clock` – licznik ramek oddanych przez urządzenie (zegar urządzenia dla testów).
    Virtual {
        channels: u16,
        sample_rate: Option<u32>,
        period_frames: u32,
        clock: VirtualClock,
    },
}

/// Zegar urządzenia wirtualnego: liczba ramek, które urządzenie pobrało z callbacku – jak
/// zegar karty dźwiękowej. Testy mierzą nim prędkość odtwarzania zamiast zegarem ściennym:
/// wątek urządzenia wywłaszczony przy obciążonym procesorze gubi czas ścienny (przegląd
/// Fazy 7, D1), a pozycja przyrasta zawsze względem ramek urządzenia.
///
/// Kopie dzielą jeden licznik (także po ponownym otwarciu wyjścia). Wartość wewnętrzna to
/// `2 × ramki + 1`, gdy callback właśnie działa (blokada sekwencyjna dla [`Self::sample`]).
#[derive(Clone, Debug, Default)]
pub struct VirtualClock(Arc<ClockInner>);

#[derive(Debug, Default)]
struct ClockInner {
    frames: AtomicU64,
    /// Wołane w wątku urządzenia: `true` przed pętlą callbacku (po przygotowaniu bufora),
    /// `false` po niej – test zliczający alokacje w wątku czasu rzeczywistego.
    hook: Option<fn(bool)>,
}

impl VirtualClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Zegar z funkcją wołaną w wątku urządzenia wirtualnego na początku (`true`) i na końcu
    /// (`false`) jego pętli – tylko dla testów (np. licznik alokacji w wątku audio).
    #[doc(hidden)]
    pub fn with_thread_hook(hook: fn(bool)) -> Self {
        Self(Arc::new(ClockInner {
            frames: AtomicU64::new(0),
            hook: Some(hook),
        }))
    }

    /// Ramki pobrane przez urządzenie (bez wywołania, które właśnie trwa).
    pub fn frames(&self) -> u64 {
        self.0.frames.load(Ordering::Acquire) / 2
    }

    /// Wynik `read` razem z liczbą ramek z tej samej chwili: `read` jest powtarzane, dopóki
    /// w trakcie nie działał callback (np. odczyt pozycji odtwarzania).
    pub fn sample<T>(&self, mut read: impl FnMut() -> T) -> (u64, T) {
        loop {
            let before = self.0.frames.load(Ordering::Acquire);
            if before.is_multiple_of(2) {
                let value = read();
                if self.0.frames.load(Ordering::Acquire) == before {
                    return (before / 2, value);
                }
            }
            thread::yield_now();
        }
    }

    fn begin(&self) {
        self.0.frames.fetch_add(1, Ordering::AcqRel);
    }

    fn end(&self, frames: u32) {
        self.0
            .frames
            .fetch_add(2 * u64::from(frames) - 1, Ordering::AcqRel);
    }
}

/// Ten sam licznik (konfiguracje porównywane jak wskaźniki).
impl PartialEq for VirtualClock {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for VirtualClock {}

/// Otwarte wyjście.
pub(crate) struct Opened {
    pub handle: OutputHandle,
    pub writer: BlockWriter,
    pub sample_rate: u32,
    pub channels: usize,
    pub name: String,
}

pub(crate) enum OpenError {
    /// Brak urządzenia wyjściowego.
    NoDevice,
    Failed(String),
}

pub(crate) enum OutputHandle {
    Cpal(cpal::Stream),
    Virtual(VirtualDevice),
}

impl OutputHandle {
    /// Wstrzymuje callback (długa pauza – brak obciążenia CPU i blokady uśpienia systemu).
    pub(crate) fn suspend(&self) {
        match self {
            Self::Cpal(s) => {
                let _ = s.pause();
            }
            Self::Virtual(v) => v.suspended.store(true, Ordering::Relaxed),
        }
    }

    /// Wznawia callback; `false` = strumień już nie działa (np. urządzenie zniknęło w
    /// trakcie wstrzymania) – trzeba go otworzyć od nowa.
    pub(crate) fn resume(&self) -> bool {
        match self {
            Self::Cpal(s) => s.play().is_ok(),
            Self::Virtual(v) => {
                v.suspended.store(false, Ordering::Relaxed);
                true
            }
        }
    }
}

/// Otwiera wyjście. `capacity(rate, channels)` – rozmiar kolejki w blokach.
pub(crate) fn open(
    kind: &OutputKind,
    preferred_rate: u32,
    shared: &Arc<Shared>,
    capacity: impl Fn(u32, usize) -> usize,
) -> Result<Opened, OpenError> {
    match kind {
        OutputKind::Default => open_cpal(preferred_rate, shared, capacity),
        OutputKind::Virtual {
            channels,
            sample_rate,
            period_frames,
            clock,
        } => {
            if shared.debug_no_device.load(Ordering::Relaxed) {
                return Err(OpenError::NoDevice);
            }
            let rate = sample_rate.unwrap_or(preferred_rate).max(1);
            let channels = usize::from((*channels).max(1));
            let (writer, rt) = rt_pair(shared.clone(), channels, rate, capacity(rate, channels));
            let handle =
                VirtualDevice::spawn(rt, channels, rate, (*period_frames).max(1), clock.clone());
            Ok(Opened {
                handle: OutputHandle::Virtual(handle),
                writer,
                sample_rate: rate,
                channels,
                name: "virtual".into(),
            })
        }
    }
}

fn open_cpal(
    preferred_rate: u32,
    shared: &Arc<Shared>,
    capacity: impl Fn(u32, usize) -> usize,
) -> Result<Opened, OpenError> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or(OpenError::NoDevice)?;
    let name = device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| "?".into());
    let default = device
        .default_output_config()
        .map_err(|e| OpenError::Failed(e.to_string()))?;
    let channels = default.channels().max(1);

    let mut rates = vec![preferred_rate];
    if default.sample_rate() != preferred_rate {
        rates.push(default.sample_rate());
    }
    let mut last_err = String::new();
    for rate in rates {
        let ch = usize::from(channels);
        let (writer, mut rt) = rt_pair(shared.clone(), ch, rate, capacity(rate, ch));
        let config = cpal::StreamConfig {
            channels,
            sample_rate: rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let err_shared = shared.clone();
        let built = device.build_output_stream::<f32, _, _>(
            config,
            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let ts = info.timestamp();
                rt.process(data, Some(ts.playback.duration_since(ts.callback)));
            },
            move |err: cpal::Error| on_stream_error(&err_shared, &err),
            None,
        );
        match built {
            Ok(stream) => {
                if let Err(e) = stream.play() {
                    last_err = e.to_string();
                    continue;
                }
                return Ok(Opened {
                    handle: OutputHandle::Cpal(stream),
                    writer,
                    sample_rate: rate,
                    channels: ch,
                    name,
                });
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(OpenError::Failed(last_err))
}

/// Callback błędów cpal (wątek audio): tylko atomiki.
fn on_stream_error(shared: &Shared, err: &cpal::Error) {
    match err.kind() {
        cpal::ErrorKind::Xrun => {
            shared.underruns.fetch_add(1, Ordering::Relaxed);
        }
        // Informacyjne – strumień działa dalej.
        cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged => {}
        _ => shared.stream_error.store(1, Ordering::Release),
    }
}

/// Wirtualne urządzenie: wątek wołający callback w stałym rytmie.
pub(crate) struct VirtualDevice {
    stop: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl VirtualDevice {
    fn spawn(
        mut rt: RtOutput,
        channels: usize,
        rate: u32,
        period_frames: u32,
        clock: VirtualClock,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let suspended = Arc::new(AtomicBool::new(false));
        let (stop2, susp2) = (stop.clone(), suspended.clone());
        let thread = thread::Builder::new()
            .name("tp-audio-virtual".into())
            .spawn(move || {
                let mut buf = vec![0.0f32; period_frames as usize * channels];
                let period = Duration::from_secs_f64(f64::from(period_frames) / f64::from(rate));
                let mut next = Instant::now();
                let hook = clock.0.hook;
                if let Some(h) = hook {
                    h(true);
                }
                while !stop2.load(Ordering::Relaxed) {
                    if !susp2.load(Ordering::Relaxed) {
                        clock.begin();
                        rt.process(&mut buf, Some(period));
                        clock.end(period_frames);
                    }
                    next += period;
                    let now = Instant::now();
                    if next > now {
                        thread::sleep(next - now);
                    } else {
                        next = now;
                    }
                }
                if let Some(h) = hook {
                    h(false);
                }
            })
            .ok();
        Self {
            stop,
            suspended,
            thread,
        }
    }
}

impl Drop for VirtualDevice {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
