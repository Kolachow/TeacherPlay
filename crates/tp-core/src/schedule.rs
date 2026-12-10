//! Harmonogram odtwarzania (PLAN.md §3.3).
//!
//! Zamienia oryginalną oś czasu nagrania (odcinki z detekcji ciszy) i modyfikacje pauz
//! na listę „odcinków odtwarzania”: fragment źródła albo wstawiona cisza. Pominięta pauza
//! nie daje żadnego odcinka. Silnik odtwarzania czyta harmonogram, a nie surowy plik, więc
//! „Pomiń pauzę”, „Pomiń ścieżkę”, przewijanie ±N s i tempo działają spójnie.
//!
//! Jednostki: ramki o częstotliwości źródła. „Czas harmonogramu” to pozycja na osi po
//! modyfikacjach (przy tempie 1,0×); tempo zmienia tylko szybkość przesuwania się po niej.
//!
//! Zasady modyfikacji pauzy (decyzja 3 w PLAN.md §2):
//! - [`PauseAction::Length`]: pauza trwa tyle, ile wpisano. Wydłużenie odtwarza całą
//!   oryginalną pauzę i dokłada ciszę na jej końcu; skrócenie obcina końcówkę pauzy.
//! - [`PauseAction::Skip`]: pauza nie jest odtwarzana.
//!
//! Pozycja w oryginale ([`Schedule::to_source`]) wewnątrz zmienionej pauzy jest liczona
//! proporcjonalnie, więc kursor na widmie przechodzi przez całą pauzę płynnie, a
//! [`Schedule::to_schedule`] jest do niej odwrotne.

use crate::silence::{Segment, SegmentKind, Segmentation};

/// Co zrobić z pauzą przy odtwarzaniu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PauseAction {
    /// Pauza trwa dokładnie tyle milisekund (0 = jak pominięcie).
    Length { ms: u32 },
    /// Pauza jest pomijana (przycisk „×”).
    Skip,
}

/// Modyfikacja jednej pauzy.
///
/// Kotwiczona w czasie (ramka źródła wewnątrz pauzy), a nie w numerze odcinka, bo numery
/// zmieniają się po zmianie progu ciszy. Kotwica poza pauzą jest ignorowana.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PauseOverride {
    /// Ramka źródła wewnątrz pauzy (zwykle jej środek).
    pub at: u64,
    pub action: PauseAction,
}

impl PauseOverride {
    /// Modyfikacja zakotwiczona w środku podanej pauzy.
    pub fn for_segment(segment: &Segment, action: PauseAction) -> Self {
        Self {
            at: segment.start + segment.len_frames() / 2,
            action,
        }
    }
}

/// W jakim czasie liczyć przewijanie ±N s (przełącznik w ustawieniach, PLAN.md §3.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TimeBase {
    /// Czas po modyfikacjach pauz (domyślnie).
    #[default]
    Schedule,
    /// Czas oryginalnego nagrania.
    Original,
}

/// Rodzaj odcinka odtwarzania.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    /// Kolejne ramki źródła od ramki `from`.
    Source { from: u64 },
    /// Wstawiona cisza (wydłużona pauza).
    Silence,
}

/// Odcinek odtwarzania `[start, start + len)` w czasie harmonogramu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    /// Indeks odcinka nagrania (segmentacji), z którego pochodzi.
    pub segment: usize,
    pub kind: ItemKind,
    pub start: u64,
    pub len: u64,
}

impl Item {
    pub fn end(&self) -> u64 {
        self.start + self.len
    }

    /// Ramka źródła odpowiadająca początkowi odcinka (`None` dla wstawionej ciszy).
    pub fn source_from(&self) -> Option<u64> {
        match self.kind {
            ItemKind::Source { from } => Some(from),
            ItemKind::Silence => None,
        }
    }
}

/// Odcinek nagrania z położeniem w harmonogramie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScheduledSegment {
    /// Odcinek w oryginale (ramki źródła).
    pub source: Segment,
    /// Początek w czasie harmonogramu.
    pub start: u64,
    /// Długość w harmonogramie (0 = pominięta pauza).
    pub len: u64,
    /// Zastosowana modyfikacja (tylko pauzy).
    pub action: Option<PauseAction>,
}

impl ScheduledSegment {
    pub fn end(&self) -> u64 {
        self.start + self.len
    }

    pub fn is_pause(&self) -> bool {
        self.source.is_pause()
    }

    /// Pauza pominięta (albo skrócona do zera).
    pub fn is_skipped(&self) -> bool {
        self.len == 0
    }

    /// Długość w harmonogramie różni się od oryginału.
    pub fn is_modified(&self) -> bool {
        self.len != self.source.len_frames()
    }
}

/// Harmonogram odtwarzania jednego nagrania.
#[derive(Clone, Debug, PartialEq)]
pub struct Schedule {
    sample_rate: u32,
    source_frames: u64,
    segments: Vec<ScheduledSegment>,
    items: Vec<Item>,
    len: u64,
}

/// Zamienia milisekundy na ramki (zaokrąglenie do najbliższej).
pub fn ms_to_frames(ms: u32, sample_rate: u32) -> u64 {
    (u64::from(ms) * u64::from(sample_rate) + 500) / 1000
}

/// Zamienia sekundy (także ujemne) na ramki ze znakiem.
pub fn secs_to_frames(secs: f64, sample_rate: u32) -> i64 {
    (secs * f64::from(sample_rate)).round() as i64
}

/// `value * num / den` bez przepełnienia (den > 0).
fn mul_div(value: u64, num: u64, den: u64) -> u64 {
    (u128::from(value) * u128::from(num) / u128::from(den)) as u64
}

impl Schedule {
    /// Harmonogram bez detekcji ciszy: całe nagranie jako jeden fragment z dźwiękiem.
    pub fn identity(source_frames: u64, sample_rate: u32) -> Self {
        let segment = Segment {
            kind: SegmentKind::Sound,
            start: 0,
            end: source_frames,
        };
        Self::from_segments(&[segment], sample_rate, source_frames, &[])
    }

    /// Harmonogram z wyniku detekcji ciszy i modyfikacji pauz.
    pub fn build(segmentation: &Segmentation, overrides: &[PauseOverride]) -> Self {
        Self::from_segments(
            segmentation.segments(),
            segmentation.sample_rate(),
            segmentation.total_frames(),
            overrides,
        )
    }

    /// Harmonogram z dowolnej listy odcinków (posortowanych, rozłącznych). Pusta lista przy
    /// `source_frames > 0` oznacza jeden fragment z dźwiękiem. Gdy kilka modyfikacji
    /// wskazuje tę samą pauzę, obowiązuje ostatnia.
    pub fn from_segments(
        segments: &[Segment],
        sample_rate: u32,
        source_frames: u64,
        overrides: &[PauseOverride],
    ) -> Self {
        let sample_rate = sample_rate.max(1);
        if segments.is_empty() && source_frames > 0 {
            return Self::identity(source_frames, sample_rate);
        }

        let mut actions: Vec<Option<PauseAction>> = vec![None; segments.len()];
        for o in overrides {
            let idx = segments.partition_point(|s| s.end <= o.at);
            if let Some(s) = segments.get(idx) {
                if s.contains(o.at) && s.is_pause() {
                    actions[idx] = Some(o.action);
                }
            }
        }

        let mut items = Vec::with_capacity(segments.len() + 4);
        let mut scheduled = Vec::with_capacity(segments.len());
        let mut t = 0u64;
        for (i, (seg, action)) in segments.iter().zip(actions).enumerate() {
            let src_len = seg.len_frames();
            let len = match action {
                None => src_len,
                Some(PauseAction::Skip) => 0,
                Some(PauseAction::Length { ms }) => ms_to_frames(ms, sample_rate),
            };
            let played = len.min(src_len);
            if played > 0 {
                items.push(Item {
                    segment: i,
                    kind: ItemKind::Source { from: seg.start },
                    start: t,
                    len: played,
                });
            }
            if len > src_len {
                items.push(Item {
                    segment: i,
                    kind: ItemKind::Silence,
                    start: t + played,
                    len: len - src_len,
                });
            }
            scheduled.push(ScheduledSegment {
                source: *seg,
                start: t,
                len,
                action,
            });
            t += len;
        }

        Self {
            sample_rate,
            source_frames,
            segments: scheduled,
            items,
            len: t,
        }
    }

    /// Długość harmonogramu w ramkach (czas po modyfikacjach, tempo 1,0×).
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Długość oryginalnego nagrania w ramkach.
    pub fn source_frames(&self) -> u64 {
        self.source_frames
    }

    /// Długość w sekundach (czas harmonogramu).
    pub fn duration_secs(&self) -> f64 {
        self.len as f64 / f64::from(self.sample_rate)
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn segments(&self) -> &[ScheduledSegment] {
        &self.segments
    }

    /// Indeks odcinka odtwarzania zawierającego czas `t`.
    pub fn item_index_at(&self, t: u64) -> Option<usize> {
        let idx = self.items.partition_point(|it| it.end() <= t);
        (idx < self.items.len() && self.items[idx].start <= t).then_some(idx)
    }

    /// Indeks odcinka nagrania odtwarzanego w czasie `t` (pominięte pauzy nigdy).
    pub fn segment_index_at(&self, t: u64) -> Option<usize> {
        let idx = self.segments.partition_point(|s| s.end() <= t);
        (idx < self.segments.len() && self.segments[idx].start <= t).then_some(idx)
    }

    /// Odcinek nagrania odtwarzany w czasie `t`.
    pub fn segment_at(&self, t: u64) -> Option<&ScheduledSegment> {
        self.segment_index_at(t).map(|i| &self.segments[i])
    }

    /// Pozycja w oryginalnym nagraniu dla czasu harmonogramu (do kursora na widmie i
    /// zapisu stanu). W zmienionej pauzie proporcjonalnie do jej długości.
    pub fn to_source(&self, t: u64) -> u64 {
        if t >= self.len {
            return self.source_frames;
        }
        let Some(i) = self.segment_index_at(t) else {
            return self.source_frames;
        };
        let s = &self.segments[i];
        let off = t - s.start;
        let src_len = s.source.len_frames();
        if s.len == src_len {
            s.source.start + off
        } else {
            s.source.start + mul_div(off, src_len, s.len)
        }
    }

    /// Czas harmonogramu dla pozycji w oryginale (np. klik na widmie). Ramka w pominiętej
    /// pauzie daje początek następnego odcinka.
    pub fn to_schedule(&self, source_frame: u64) -> u64 {
        if source_frame >= self.source_frames {
            return self.len;
        }
        let idx = self
            .segments
            .partition_point(|s| s.source.end <= source_frame);
        match self.segments.get(idx) {
            Some(s) if s.source.start <= source_frame => {
                let off = source_frame - s.source.start;
                let src_len = s.source.len_frames();
                if s.len == src_len {
                    s.start + off
                } else {
                    s.start + mul_div(off, s.len, src_len)
                }
            }
            // Luka między odcinkami: najbliższy następny odcinek.
            Some(s) => s.start,
            None => self.len,
        }
    }

    /// „Pomiń pauzę”: koniec bieżącej pauzy, jeśli `t` wypada w pauzie.
    pub fn skip_pause_target(&self, t: u64) -> Option<u64> {
        let s = self.segment_at(t)?;
        s.is_pause().then(|| s.end())
    }

    /// „Pomiń ścieżkę”: początek następnego fragmentu z dźwiękiem (pomija bieżący
    /// fragment i pauzę po nim). Gdy go nie ma – koniec harmonogramu.
    pub fn next_sound_target(&self, t: u64) -> u64 {
        let Some(i) = self.segment_index_at(t) else {
            return self.len;
        };
        self.segments[i + 1..]
            .iter()
            .find(|s| !s.is_pause() && s.len > 0)
            .map_or(self.len, |s| s.start)
    }

    /// „Poprzedni fragment”: początek fragmentu z dźwiękiem, który właśnie gra (albo
    /// ostatnio grał przed pauzą), jeśli od jego początku minęło więcej niż `grace` ramek;
    /// w przeciwnym razie początek fragmentu wcześniejszego (albo 0).
    pub fn prev_sound_target(&self, t: u64, grace: u64) -> u64 {
        let t = t.min(self.len);
        let mut sounds = self
            .segments
            .iter()
            .filter(|s| !s.is_pause() && s.len > 0 && s.start <= t)
            .rev();
        match sounds.next() {
            Some(cur) if t - cur.start > grace => cur.start,
            Some(_) => sounds.next().map_or(0, |s| s.start),
            None => 0,
        }
    }

    /// Przewinięcie o `delta_secs` (ujemne = wstecz) w czasie harmonogramu albo oryginału.
    pub fn jump(&self, t: u64, delta_secs: f64, base: TimeBase) -> u64 {
        let delta = secs_to_frames(delta_secs, self.sample_rate);
        match base {
            TimeBase::Schedule => t.saturating_add_signed(delta).min(self.len),
            TimeBase::Original => {
                let src = self
                    .to_source(t)
                    .saturating_add_signed(delta)
                    .min(self.source_frames);
                self.to_schedule(src)
            }
        }
    }

    /// Najbliższy znacznik (np. „Część 2”, ramki źródła) wyraźnie po czasie `t`
    /// (co najmniej 10 ms później, żeby nie utknąć na bieżącym).
    pub fn next_marker_target(&self, t: u64, markers: &[u64]) -> Option<u64> {
        let min_gap = u64::from(self.sample_rate / 100);
        markers
            .iter()
            .map(|&m| self.to_schedule(m))
            .filter(|&m| m > t + min_gap)
            .min()
    }

    /// Znacznik przed czasem `t`: ostatni, od którego minęło więcej niż `grace` ramek.
    pub fn prev_marker_target(&self, t: u64, markers: &[u64], grace: u64) -> Option<u64> {
        markers
            .iter()
            .map(|&m| self.to_schedule(m))
            .filter(|&m| m + grace < t)
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 1000; // 1 ramka = 1 ms – czytelne liczby w testach

    fn seg(kind: SegmentKind, start: u64, end: u64) -> Segment {
        Segment { kind, start, end }
    }

    /// Dźwięk 0–1000, pauza 1000–2000, dźwięk 2000–3000, pauza 3000–3500, dźwięk 3500–4000.
    fn segments() -> Vec<Segment> {
        use SegmentKind::*;
        vec![
            seg(Sound, 0, 1000),
            seg(Pause, 1000, 2000),
            seg(Sound, 2000, 3000),
            seg(Pause, 3000, 3500),
            seg(Sound, 3500, 4000),
        ]
    }

    fn sched(overrides: &[PauseOverride]) -> Schedule {
        Schedule::from_segments(&segments(), SR, 4000, overrides)
    }

    #[test]
    fn identity_jeden_odcinek() {
        let s = Schedule::identity(5000, 44_100);
        assert_eq!(s.len(), 5000);
        assert_eq!(s.items().len(), 1);
        assert_eq!(s.items()[0].kind, ItemKind::Source { from: 0 });
        for t in [0, 1, 2500, 4999] {
            assert_eq!(s.to_source(t), t);
            assert_eq!(s.to_schedule(t), t);
        }
        assert_eq!(s.to_source(5000), 5000);
        assert!(Schedule::identity(0, 44_100).is_empty());
        // Pusta lista odcinków = całe nagranie.
        assert_eq!(Schedule::from_segments(&[], SR, 300, &[]).len(), 300);
    }

    #[test]
    fn bez_modyfikacji_harmonogram_rowny_oryginalowi() {
        let s = sched(&[]);
        assert_eq!(s.len(), 4000);
        assert_eq!(s.items().len(), 5);
        for t in (0..4000).step_by(37) {
            assert_eq!(s.to_source(t), t);
            assert_eq!(s.to_schedule(t), t);
        }
    }

    #[test]
    fn pominiecie_wydluzenie_i_skrocenie_pauz() {
        let segs = segments();
        let s = sched(&[
            PauseOverride::for_segment(&segs[1], PauseAction::Length { ms: 2500 }),
            PauseOverride::for_segment(&segs[3], PauseAction::Skip),
        ]);
        // 1000 + 2500 + 1000 + 0 + 500
        assert_eq!(s.len(), 5000);
        let items = s.items();
        assert_eq!(items.len(), 5);
        assert_eq!(items[1].kind, ItemKind::Source { from: 1000 });
        assert_eq!((items[1].start, items[1].len), (1000, 1000));
        assert_eq!(items[2].kind, ItemKind::Silence);
        assert_eq!((items[2].start, items[2].len), (2000, 1500));
        assert_eq!(items[3].kind, ItemKind::Source { from: 2000 });
        assert_eq!(items[3].start, 3500);
        // Po fragmencie 2000–3000 od razu fragment 3500 (pauza pominięta).
        assert_eq!(items[4].kind, ItemKind::Source { from: 3500 });
        assert_eq!(items[4].start, 4500);
        assert!(s.segments()[3].is_skipped());
        assert!(s.segments()[1].is_modified());

        let short = sched(&[PauseOverride::for_segment(
            &segs[1],
            PauseAction::Length { ms: 300 },
        )]);
        assert_eq!(short.len(), 3300);
        assert_eq!(short.items()[1].len, 300);
        assert_eq!(short.items()[2].kind, ItemKind::Source { from: 2000 });
        assert_eq!(short.items()[2].start, 1300);

        // Długość 0 = pominięcie.
        let zero = sched(&[PauseOverride::for_segment(
            &segs[1],
            PauseAction::Length { ms: 0 },
        )]);
        assert_eq!(zero.len(), 3000);
    }

    #[test]
    fn kotwica_poza_pauza_ignorowana_ostatnia_wygrywa() {
        let s = sched(&[PauseOverride {
            at: 500,
            action: PauseAction::Skip,
        }]);
        assert_eq!(s.len(), 4000);
        let s = sched(&[
            PauseOverride {
                at: 1100,
                action: PauseAction::Skip,
            },
            PauseOverride {
                at: 1900,
                action: PauseAction::Length { ms: 1200 },
            },
        ]);
        assert_eq!(s.len(), 4200);
        assert_eq!(
            s.segments()[1].action,
            Some(PauseAction::Length { ms: 1200 })
        );
    }

    #[test]
    fn mapowanie_czasu_w_zmienionych_pauzach() {
        let segs = segments();
        let s = sched(&[
            PauseOverride::for_segment(&segs[1], PauseAction::Length { ms: 2000 }),
            PauseOverride::for_segment(&segs[3], PauseAction::Skip),
        ]);
        // Wydłużona pauza 1000–2000 zajmuje w harmonogramie 1000–3000: proporcjonalnie.
        assert_eq!(s.to_source(1000), 1000);
        assert_eq!(s.to_source(2000), 1500);
        assert_eq!(s.to_source(2998), 1999);
        assert_eq!(s.to_schedule(1500), 2000);
        // Fragment po pauzie przesunięty o 1000.
        assert_eq!(s.to_source(3000), 2000);
        assert_eq!(s.to_schedule(2500), 3500);
        // Ramka w pominiętej pauzie -> początek następnego fragmentu.
        assert_eq!(s.to_schedule(3200), 4000);
        assert_eq!(s.to_source(4000), 3500);
        // Odwracalność i monotoniczność.
        let mut prev = 0;
        for t in (0..s.len()).step_by(13) {
            let src = s.to_source(t);
            assert!(src >= prev);
            prev = src;
            let back = s.to_schedule(src);
            assert!(back.abs_diff(t) <= 2, "t={t} src={src} back={back}");
        }
        assert_eq!(s.to_source(s.len()), 4000);
        assert_eq!(s.to_schedule(4000), s.len());
    }

    #[test]
    fn indeksy_odcinkow() {
        let segs = segments();
        let s = sched(&[PauseOverride::for_segment(&segs[3], PauseAction::Skip)]);
        assert_eq!(s.segment_index_at(0), Some(0));
        assert_eq!(s.segment_index_at(999), Some(0));
        assert_eq!(s.segment_index_at(1000), Some(1));
        // Pominięta pauza nigdy nie jest „bieżąca”.
        assert_eq!(s.segment_index_at(3000), Some(4));
        assert_eq!(s.segment_index_at(3500), None);
        assert_eq!(s.item_index_at(3000), Some(3));
        assert_eq!(s.item_index_at(3499), Some(3));
        assert_eq!(s.item_index_at(3500), None);
    }

    #[test]
    fn nawigacja_pauzy_i_sciezki() {
        let segs = segments();
        let s = sched(&[PauseOverride::for_segment(
            &segs[1],
            PauseAction::Length { ms: 1500 },
        )]);
        // Pomiń pauzę: tylko w pauzie, do jej końca (z wstawioną ciszą).
        assert_eq!(s.skip_pause_target(500), None);
        assert_eq!(s.skip_pause_target(1200), Some(2500));
        assert_eq!(s.skip_pause_target(2400), Some(2500));
        // Pomiń ścieżkę: z fragmentu i z pauzy do następnego fragmentu.
        assert_eq!(s.next_sound_target(100), 2500);
        assert_eq!(s.next_sound_target(1700), 2500);
        assert_eq!(s.next_sound_target(2600), 4000);
        assert_eq!(s.next_sound_target(4200), s.len());
        // Poprzedni fragment z progiem 300 ms.
        assert_eq!(s.prev_sound_target(2900, 300), 2500);
        assert_eq!(s.prev_sound_target(2600, 300), 0);
        assert_eq!(s.prev_sound_target(1800, 300), 0);
        assert_eq!(s.prev_sound_target(100, 300), 0);
        assert_eq!(s.prev_sound_target(4100, 300), 2500);
        assert_eq!(s.prev_sound_target(s.len(), 300), 4000);
    }

    #[test]
    fn przewijanie_w_obu_czasach() {
        let segs = segments();
        let s = sched(&[PauseOverride::for_segment(&segs[1], PauseAction::Skip)]);
        assert_eq!(s.len(), 3000);
        // Czas harmonogramu: +1,5 s od 500 = 2000 (w harmonogramie).
        assert_eq!(s.jump(500, 1.5, TimeBase::Schedule), 2000);
        // Czas oryginału: 500 + 1,5 s = 2000 w oryginale = 1000 w harmonogramie.
        assert_eq!(s.jump(500, 1.5, TimeBase::Original), 1000);
        assert_eq!(s.jump(500, -10.0, TimeBase::Schedule), 0);
        assert_eq!(s.jump(500, 10.0, TimeBase::Schedule), s.len());
        assert_eq!(s.jump(2500, 10.0, TimeBase::Original), s.len());
        // 1200 w harmonogramie = 2200 w oryginale; -1,5 s = 700.
        assert_eq!(s.jump(1200, -1.5, TimeBase::Original), 700);
        // -0,5 s trafia w pominiętą pauzę -> początek następnego fragmentu.
        assert_eq!(s.jump(1200, -0.5, TimeBase::Original), 1000);
    }

    #[test]
    fn znaczniki_czesci() {
        let s = sched(&[]);
        let markers = [3500, 0, 2000];
        assert_eq!(s.next_marker_target(0, &markers), Some(2000));
        assert_eq!(s.next_marker_target(2000, &markers), Some(3500));
        assert_eq!(s.next_marker_target(3600, &markers), None);
        assert_eq!(s.prev_marker_target(2100, &markers, 300), Some(0));
        assert_eq!(s.prev_marker_target(2500, &markers, 300), Some(2000));
        assert_eq!(s.prev_marker_target(0, &markers, 300), None);
    }

    #[test]
    fn zamiana_jednostek() {
        assert_eq!(ms_to_frames(1000, 44_100), 44_100);
        assert_eq!(ms_to_frames(1, 44_100), 44);
        assert_eq!(secs_to_frames(-0.5, 48_000), -24_000);
    }
}
