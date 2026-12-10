//! Płynny kursor odtwarzania (PLAN.md §13, uwaga 7): położenie interpolowane między
//! odczytami z silnika, tak żeby kursor i licznik czasu przesuwały się w każdej klatce
//! (silnik podaje pozycję co callback urządzenia, ok. 10 ms, a ekran ma 60–144 Hz).
//!
//! Zasada: ostatni odczyt + (teraz − chwila odczytu) × tempo × częstotliwość. Odczyt ma
//! znacznik czasu callbacku (`PlayerStatus::position_at`), więc interpolacja nie zależy od
//! tego, kiedy UI go zobaczyło. Ograniczenia:
//! - nie cofa się (drobne wahania odczytów są ignorowane), chyba że odczyt wyraźnie cofnął
//!   się (przewinięcie wstecz) – wtedy zaczyna od nowa,
//! - nigdy nie wychodzi poza `limit` (koniec zakresu, sekwencji albo nagrania),
//! - nie wyprzedza ostatniego odczytu o więcej niż [`MAX_LEAD_SECS`] (zacięcie urządzenia),
//! - zerowana przy pauzie, końcu, zmianie tempa, trybu albo zakresu ([`Reading::key`]).
//!
//! Kursor na widmie, kursor linii szczegółowej i licznik czasu biorą położenie z jednego
//! miejsca: `TeacherPlayApp` podmienia `PlayerStatus::position` (i pochodne) przed
//! narysowaniem klatki ([`smoothed_status`]).

use std::time::Instant;

use tp_audio::{PlaybackState, PlayerStatus, SequenceLayout};
use tp_core::Schedule;

/// Najwięcej, ile interpolacja może wyprzedzić ostatni odczyt (s osi odtwarzania × tempo).
pub const MAX_LEAD_SECS: f64 = 0.1;

/// Jeden odczyt z silnika.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// Pozycja na osi odtwarzania (ramki: harmonogram albo oś sekwencji).
    pub position: u64,
    /// Chwila odczytu przez urządzenie (`None` – nieznana, przyjmujemy „teraz”).
    pub at: Option<Instant>,
    /// Trwa odtwarzanie (tylko wtedy interpolacja).
    pub playing: bool,
    /// Ramki osi na sekundę przy tempie 1,0.
    pub sample_rate: u32,
    pub tempo: f64,
    /// Górna granica (koniec grającego zakresu, sekwencji albo nagrania).
    pub limit: u64,
    /// Zmiana klucza = nieciągłość (tryb, tempo, zakres) – interpolacja od nowa.
    pub key: u64,
}

impl Reading {
    /// Odczyt ze statusu odtwarzacza (granica: koniec grającego zakresu, inaczej długość).
    pub fn from_status(s: &PlayerStatus) -> Self {
        let limit = s.range.map_or(s.duration, |r| r.end);
        let mode = match s.mode {
            tp_audio::PlaybackMode::File => 1u64,
            tp_audio::PlaybackMode::Ranges => 2,
            tp_audio::PlaybackMode::Sequence => 3,
        };
        let range = s.range.map_or(0, |r| r.index as u64 + 1);
        Self {
            position: s.position,
            at: s.position_at,
            playing: s.state == PlaybackState::Playing,
            sample_rate: s.sample_rate,
            tempo: s.tempo,
            limit,
            key: s.tempo.to_bits() ^ (mode << 60) ^ (range << 40) ^ u64::from(s.sample_rate),
        }
    }

    fn speed(&self) -> f64 {
        f64::from(self.sample_rate) * self.tempo.max(0.0)
    }
}

/// Stan interpolacji (jeden na okno).
#[derive(Clone, Debug, Default)]
pub struct Playhead {
    /// Ostatni odczyt i jego chwila.
    anchor: Option<(u64, Instant)>,
    key: u64,
    /// Ostatnio pokazane położenie.
    shown: f64,
}

impl Playhead {
    pub fn new() -> Self {
        Self::default()
    }

    /// Położenie do pokazania w chwili `now`.
    pub fn update(&mut self, r: &Reading, now: Instant) -> u64 {
        let speed = r.speed();
        if !r.playing || speed <= 0.0 {
            self.anchor = None;
            self.shown = r.position as f64;
            return r.position;
        }
        let at = r.at.filter(|&a| a <= now).unwrap_or(now);
        let lead = speed * MAX_LEAD_SECS;
        let position = r.position as f64;
        // Od nowa: pierwszy odczyt, nieciągłość (tempo, tryb, zakres) albo odczyt wyraźnie
        // za pokazanym położeniem (przewinięcie wstecz).
        let restart =
            self.anchor.is_none() || self.key != r.key || position + 2.0 * lead < self.shown;
        if restart {
            self.key = r.key;
            self.shown = position;
            self.anchor = Some((r.position, at));
        } else if self.anchor.map(|(p, _)| p) != Some(r.position) {
            self.anchor = Some((r.position, at));
        }
        let (p, t) = self.anchor.expect("ustawione wyżej");
        let p = p as f64;
        let predicted = (p + now.saturating_duration_since(t).as_secs_f64() * speed).min(p + lead);
        let limit = r.limit.max(r.position) as f64;
        // Nie cofa się (odczyt „spóźniony” wobec interpolacji – kursor czeka) i nie wychodzi
        // poza koniec zakresu.
        self.shown = self.shown.max(predicted).min(limit);
        (self.shown + 1e-6).floor() as u64
    }
}

/// Status z położeniem `position` (interpolowanym) i pochodnymi: `source_position`
/// (kursor na widmie) i `sequence` (kursor linii szczegółowej). Licznik czasu, kursor
/// widma i kursor linii czytają ten sam status – zawsze to samo położenie w klatce.
pub fn smoothed_status(
    status: &PlayerStatus,
    position: u64,
    schedule: Option<&Schedule>,
    sequence: Option<&SequenceLayout>,
) -> PlayerStatus {
    let mut s = status.clone();
    if position == status.position {
        return s;
    }
    s.position = position;
    match sequence {
        Some(layout) => {
            if let Some(loc) = layout.locate(position) {
                s.source_position = loc.source_frame;
                s.sequence = Some(tp_audio::SequenceStatus {
                    segment: loc.segment,
                    source_frame: loc.source_frame,
                    in_gap: loc.in_gap,
                });
            }
        }
        None => {
            if let Some(sch) = schedule {
                s.source_position = sch.to_source(position);
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SR: u32 = 1000;

    fn reading(position: u64, at: Instant) -> Reading {
        Reading {
            position,
            at: Some(at),
            playing: true,
            sample_rate: SR,
            tempo: 1.0,
            limit: 100_000,
            key: 7,
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Odczyty co 10 ms, klatki co 7 ms (144 Hz): położenie rośnie w każdej klatce
    /// równomiernie, bez cofania i bez skoków większych niż jedna klatka.
    #[test]
    fn interpolacja_miedzy_odczytami_w_kazdej_klatce() {
        let t0 = Instant::now();
        let mut ph = Playhead::new();
        let mut last = None::<u64>;
        for frame in 0..200u64 {
            let now = t0 + ms(frame * 7);
            // Ostatni callback przed `now` (co 10 ms); pozycja w nim = czas callbacku.
            let cb = (frame * 7) / 10 * 10;
            let shown = ph.update(&reading(cb, t0 + ms(cb)), now);
            assert_eq!(shown, frame * 7, "klatka {frame}");
            if let Some(prev) = last {
                assert!(shown > prev && shown - prev <= 7, "{prev} → {shown}");
            }
            last = Some(shown);
        }
    }

    /// Drobne wahania odczytu w tył nie cofają kursora; przewinięcie wstecz – tak.
    #[test]
    fn bez_cofania_poza_przewinieciem() {
        let t0 = Instant::now();
        let mut ph = Playhead::new();
        assert_eq!(ph.update(&reading(1000, t0), t0 + ms(30)), 1030);
        // Odczyt o 20 ms „za wcześnie” (opóźnienie urządzenia) – bez cofania.
        assert_eq!(ph.update(&reading(1010, t0 + ms(30)), t0 + ms(30)), 1030);
        assert_eq!(
            ph.update(&reading(1010, t0 + ms(30)), t0 + ms(40)),
            1030,
            "czeka"
        );
        assert_eq!(ph.update(&reading(1010, t0 + ms(30)), t0 + ms(60)), 1040);
        // Przewinięcie wstecz o 5 s.
        assert_eq!(ph.update(&reading(5, t0 + ms(61)), t0 + ms(61)), 5);
        assert_eq!(ph.update(&reading(5, t0 + ms(61)), t0 + ms(71)), 15);
        // Przewinięcie w przód.
        assert_eq!(ph.update(&reading(9000, t0 + ms(72)), t0 + ms(72)), 9000);
    }

    /// Nie wychodzi poza koniec zakresu ani nie wyprzedza odczytu o więcej niż 0,1 s.
    #[test]
    fn granica_zakresu_i_wyprzedzenie() {
        let t0 = Instant::now();
        let mut ph = Playhead::new();
        let mut r = reading(990, t0);
        r.limit = 1000;
        assert_eq!(ph.update(&r, t0 + ms(5)), 995);
        assert_eq!(ph.update(&r, t0 + ms(50)), 1000, "koniec zakresu");
        // Urządzenie stoi (brak nowych odczytów): najwyżej 100 ms ponad odczyt.
        let mut ph = Playhead::new();
        let r = reading(2000, t0);
        assert_eq!(ph.update(&r, t0 + ms(500)), 2100);
    }

    /// Pauza, zmiana tempa i trybu/zakresu zerują interpolację; tempo skaluje przyrost.
    #[test]
    fn zerowanie_przy_pauzie_tempie_i_zmianie_trybu() {
        let t0 = Instant::now();
        let mut ph = Playhead::new();
        assert_eq!(ph.update(&reading(100, t0), t0 + ms(10)), 110);
        let mut paused = reading(100, t0);
        paused.playing = false;
        assert_eq!(ph.update(&paused, t0 + ms(50)), 100, "pauza = odczyt");
        // Tempo 0,5: połowa przyrostu; nowy klucz = od nowa (bez starego „pokazanego”).
        let mut slow = reading(100, t0 + ms(60));
        slow.tempo = 0.5;
        slow.key = 8;
        assert_eq!(ph.update(&slow, t0 + ms(80)), 110);
        // Następny zakres (inny klucz) zaczyna się wcześniej na osi niż pokazane – od nowa.
        let mut next = reading(50, t0 + ms(90));
        next.key = 9;
        assert_eq!(ph.update(&next, t0 + ms(90)), 50);
        // Brak znacznika czasu: odczyt traktowany jako „teraz”.
        let mut ph = Playhead::new();
        let mut r = reading(300, t0);
        r.at = None;
        assert_eq!(ph.update(&r, t0 + ms(20)), 300);
        assert_eq!(ph.update(&r, t0 + ms(40)), 300 + 20);
    }

    /// Licznik czasu i kursor z jednego źródła: pozycja w statusie po wygładzeniu daje
    /// dokładnie ten kursor na widmie (`source_position` = `to_source(position)`).
    #[test]
    fn licznik_i_kursor_z_jednego_polozenia() {
        use tp_core::{PauseAction, PauseOverride, Segment, SegmentKind};
        let segs = [
            Segment {
                kind: SegmentKind::Sound,
                start: 0,
                end: 4_000,
            },
            Segment {
                kind: SegmentKind::Pause,
                start: 4_000,
                end: 6_000,
            },
            Segment {
                kind: SegmentKind::Sound,
                start: 6_000,
                end: 9_000,
            },
        ];
        let o = [PauseOverride::for_segment(&segs[1], PauseAction::Skip)];
        let sch = Schedule::from_segments(&segs, SR, 9_000, &o);
        let status = PlayerStatus {
            state: PlaybackState::Playing,
            mode: tp_audio::PlaybackMode::File,
            position: 3_990,
            source_position: sch.to_source(3_990),
            position_at: None,
            duration: sch.len(),
            sample_rate: SR,
            range: None,
            sequence: None,
            tempo: 1.0,
            output: tp_audio::OutputStatus::Closed,
            last_seek_latency: None,
            device_latency: None,
            underruns: 0,
        };
        // Za pominiętą pauzą: oś harmonogramu 4 050 = źródło 6 050.
        let s = smoothed_status(&status, 4_050, Some(&sch), None);
        assert_eq!(s.position, 4_050);
        assert_eq!(s.source_position, 6_050);
        assert_eq!(s.source_position, sch.to_source(s.position));
        let same = smoothed_status(&status, 3_990, Some(&sch), None);
        assert_eq!(same, status);
    }
}
