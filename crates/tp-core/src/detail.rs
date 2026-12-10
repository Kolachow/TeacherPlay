//! Linia szczegółowa jako sekwencja części z różnych nagrań (PLAN.md §13).
//!
//! Model:
//! - [`DetailLine`] – lista [`DetailItem`] w kolejności odtwarzania i opcjonalny
//!   [`StartMarker`] (miejsce, od którego PLAY zaczyna, gdy linia ma fokus).
//! - [`DetailItem`] – zakres nagrania ([`FrameRange`], ramki źródła – ta sama oś co pauzy,
//!   znaczniki i [`crate::Segment`]) z nagrania wskazanego hashem treści ([`RecordingHash`])
//!   oraz przerwa (cisza) po części. Część jest identyfikowana zakresem, a nie numerem
//!   odcinka, bo numery zmieniają się po zmianie progu ciszy.
//!
//! Brakujące nagranie (usunięte z biblioteki albo bez pliku) nie usuwa pozycji: przy
//! odtwarzaniu jest pomijane ([`plan_sequence`] → [`SkippedItem`]), a UI oznacza je jako
//! „brak nagrania”. Ponowny import pliku o tej samej treści przywraca je samoczynnie.
//!
//! [`plan_sequence`] zamienia linię na neutralną listę odcinków dla silnika
//! ([`SequenceSegment`]: plik, zakres w ramkach źródła, przerwa) – tp-core nie zależy od
//! tp-audio, łączenie z silnikiem robi UI.

use std::fmt;
use std::path::PathBuf;

use crate::schedule::ms_to_frames;

/// Domyślna przerwa po części (ms), jak na makietach 1.1.
pub const DEFAULT_GAP_MS: u32 = 600;
/// Najdłuższa przerwa po części (ms) – jak najdłuższa pauza wpisywana na widmie (10 min).
pub const MAX_GAP_MS: u32 = 600_000;
/// Najwięcej części w jednej linii szczegółowej (ochrona przed błędnym lub złośliwym
/// plikiem `.tpplaylist`; w praktyce lekcja ma kilkanaście części).
pub const MAX_DETAIL_ITEMS: usize = 1_000;
/// Górna granica ramki zakresu części, gdy długość nagrania nie jest znana: 24 h przy
/// 384 kHz (najwyższa częstotliwość obsługiwanych formatów) = 33 177 600 000 ramek.
///
/// Chroni przed spreparowanym `.tpplaylist` (np. `end` = `i64::MAX`): suma długości
/// [`MAX_DETAIL_ITEMS`] takich części z przerwami ([`MAX_GAP_MS`]) mieści się w `u64` także
/// po przeliczeniu na inną częstotliwość (patrz [`SequencePlan::len_frames_at`]).
pub const MAX_SOURCE_FRAMES: u64 = 24 * 60 * 60 * 384_000;

/// Hash SHA-256 treści nagrania (64 małe znaki szesnastkowe) – identyfikator nagrania
/// w bibliotece, niezależny od identyfikatorów wierszy bazy.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecordingHash(String);

impl RecordingHash {
    /// Sprawdza format (64 znaki hex, wielkość liter bez znaczenia) i normalizuje do małych.
    pub fn parse(s: &str) -> Option<Self> {
        (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self(s.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RecordingHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Zakres `[start, end)` w ramkach źródła (częstotliwość danego nagrania). Zawsze niepusty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameRange {
    pub start: u64,
    pub end: u64,
}

impl FrameRange {
    /// `None`, gdy zakres jest pusty albo odwrócony, lub kończy się za [`MAX_SOURCE_FRAMES`]
    /// (24 h przy 384 kHz; mieści się też w kolumnach bazy `i64`).
    pub fn new(start: u64, end: u64) -> Option<Self> {
        (start < end && end <= MAX_SOURCE_FRAMES).then_some(Self { start, end })
    }

    /// Długość w ramkach (0 dla zakresu zbudowanego ręcznie z `start >= end`).
    pub fn len(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    /// Zawsze `false` (zakres jest niepusty) – dla zgodności z konwencją `len`.
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    pub fn contains(&self, frame: u64) -> bool {
        (self.start..self.end).contains(&frame)
    }

    /// Najbliższa ramka wewnątrz zakresu (`[start, end - 1]`; dla zakresu zbudowanego ręcznie
    /// z `start >= end` – `start`).
    pub fn clamp(&self, frame: u64) -> u64 {
        frame.clamp(self.start, self.end.saturating_sub(1).max(self.start))
    }

    /// Zakres przycięty do długości nagrania; `None`, gdy zaczyna się za końcem.
    pub fn clamp_to(&self, total_frames: u64) -> Option<Self> {
        Self::new(self.start, self.end.min(total_frames))
    }

    /// Zakres przycięty do długości nagrania (`Some`, gdy znana), a zawsze do
    /// [`MAX_SOURCE_FRAMES`]; `None`, gdy po przycięciu jest pusty. Bezpieczne także dla
    /// zakresu zbudowanego ręcznie z dowolnych pól.
    pub fn fit(&self, total_frames: Option<u64>) -> Option<Self> {
        let limit = total_frames.map_or(MAX_SOURCE_FRAMES, |t| t.min(MAX_SOURCE_FRAMES));
        Self::new(self.start, self.end.min(limit))
    }
}

/// Identyfikator części linii szczegółowej (wiersz bazy; stały przy zmianie kolejności
/// i przy cofaniu usunięcia).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DetailItemId(pub i64);

/// Część linii szczegółowej.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailItem {
    pub id: DetailItemId,
    /// Nagranie (hash treści w bibliotece).
    pub recording: RecordingHash,
    /// Zakres w ramkach źródła tego nagrania.
    pub range: FrameRange,
    /// Cisza po części, ms (także po ostatniej – przed powtórzeniem lub zatrzymaniem).
    pub gap_after_ms: u32,
}

/// Znacznik startu: PLAY z fokusem na linii zaczyna od ramki `at` części `item`.
///
/// Zakotwiczony w części (a nie w czasie od początku linii), więc przy zmianie kolejności
/// wędruje razem z nią. Usunięcie części usuwa znacznik (cofnięcie przywraca oba).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StartMarker {
    pub item: DetailItemId,
    /// Ramka źródła w zakresie części.
    pub at: u64,
}

/// Linia szczegółowa playlisty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DetailLine {
    /// Części w kolejności odtwarzania.
    pub items: Vec<DetailItem>,
    /// `None` = PLAY od początku linii.
    pub start: Option<StartMarker>,
}

impl DetailLine {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Miejsce części w linii (od 0).
    pub fn position(&self, id: DetailItemId) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    pub fn item(&self, id: DetailItemId) -> Option<&DetailItem> {
        self.items.iter().find(|i| i.id == id)
    }
}

// ---------------------------------------------------------------------------------------------
// Plan odtwarzania dla silnika
// ---------------------------------------------------------------------------------------------

/// Plik nagrania dostępny do odtwarzania (wynik wyszukania w bibliotece).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingSource {
    pub path: PathBuf,
    /// Częstotliwość źródła, gdy nagranie było już analizowane.
    pub sample_rate: Option<u32>,
    /// Długość w ramkach źródła, gdy znana – zakres części jest do niej przycinany.
    pub total_frames: Option<u64>,
}

/// Skąd PLAY zaczyna odtwarzanie linii.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayFrom {
    /// Od pierwszej części.
    #[default]
    Beginning,
    /// Od znacznika startu (bez znacznika – od początku).
    StartMarker,
}

/// Odcinek do odtwarzania: zakres pliku i cisza po nim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceSegment {
    /// Część linii, z której pochodzi odcinek.
    pub item: DetailItemId,
    /// Miejsce części w linii (od 0).
    pub index: usize,
    pub path: PathBuf,
    /// Pierwsza ramka źródła (przy starcie od znacznika – ramka znacznika).
    pub start_frame: u64,
    /// Ramka za ostatnią odtwarzaną (wyłącznie).
    pub end_frame: u64,
    /// Częstotliwość źródła, gdy znana (silnik i tak odczyta ją z pliku).
    pub sample_rate: Option<u32>,
    /// Cisza po odcinku, ms.
    pub gap_after_ms: u32,
}

impl SequenceSegment {
    /// Długość w ramkach źródła (0, gdy pola ustawiono ręcznie z `start_frame >= end_frame`).
    pub fn len_frames(&self) -> u64 {
        self.end_frame.saturating_sub(self.start_frame)
    }

    /// Długość odcinka w sekundach przy częstotliwości źródła `sample_rate`.
    pub fn duration_secs(&self, sample_rate: u32) -> f64 {
        self.len_frames() as f64 / f64::from(sample_rate.max(1))
    }

    /// Przerwa po odcinku w ramkach przy częstotliwości `sample_rate` (np. źródła albo
    /// wyjścia – przerwa jest w ms, więc nie zależy od pliku).
    pub fn gap_after_frames(&self, sample_rate: u32) -> u64 {
        ms_to_frames(self.gap_after_ms, sample_rate)
    }
}

/// Dlaczego część nie trafiła do planu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkipReason {
    /// Nagrania nie ma w bibliotece albo brakuje jego pliku („brak nagrania”).
    RecordingMissing,
    /// Zakres zaczyna się za końcem nagrania (np. plik podmieniony – inna długość).
    OutOfRange,
}

/// Część pominięta przy odtwarzaniu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkippedItem {
    pub item: DetailItemId,
    pub index: usize,
    pub reason: SkipReason,
}

/// Wynik [`plan_sequence`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SequencePlan {
    /// Odcinki w kolejności odtwarzania.
    pub segments: Vec<SequenceSegment>,
    /// Pominięte części z odtwarzanego fragmentu linii (od miejsca startu do końca).
    pub skipped: Vec<SkippedItem>,
}

impl SequencePlan {
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// Długość całej sekwencji (odcinki i przerwy) w ramkach osi o częstotliwości `rate`;
    /// odcinek bez znanej częstotliwości liczony jest przy `rate`. Liczone w `u128` bez
    /// przepełnienia – `None` tylko wtedy, gdy wynik nie mieści się w `u64` (przy zakresach
    /// z [`FrameRange::new`], najwyżej [`MAX_DETAIL_ITEMS`] częściach i osi ≤ 384 kHz wynik
    /// zawsze się mieści).
    pub fn len_frames_at(&self, rate: u32) -> Option<u64> {
        let axis = u128::from(rate.max(1));
        let total = self.segments.iter().fold(0u128, |acc, s| {
            let src = u128::from(s.sample_rate.unwrap_or(rate).max(1));
            let len = (u128::from(s.len_frames()) * axis).div_ceil(src);
            let gap = (u128::from(s.gap_after_ms) * axis).div_ceil(1000);
            acc.saturating_add(len).saturating_add(gap)
        });
        u64::try_from(total).ok()
    }
}

/// Zamienia linię szczegółową na odcinki dla silnika.
///
/// `lookup` zwraca plik nagrania albo `None`, gdy go brak. Zakres części jest w ramkach
/// źródła, więc trafia do odcinka bez przeliczania; przycinany jest tylko do długości
/// nagrania, gdy jest znana. Przy [`PlayFrom::StartMarker`] plan zaczyna się od części ze
/// znacznikiem (pierwszy odcinek od ramki znacznika); gdy tej części brakuje nagrania,
/// odtwarzanie zaczyna się od następnej dostępnej.
pub fn plan_sequence(
    line: &DetailLine,
    from: PlayFrom,
    mut lookup: impl FnMut(&RecordingHash) -> Option<RecordingSource>,
) -> SequencePlan {
    let (first, start_at) = match (from, line.start) {
        (PlayFrom::StartMarker, Some(m)) => match line.position(m.item) {
            Some(i) => (i, Some(m.at)),
            None => (0, None),
        },
        _ => (0, None),
    };

    let mut plan = SequencePlan::default();
    for (index, item) in line.items.iter().enumerate().skip(first) {
        let skip = |reason| SkippedItem {
            item: item.id,
            index,
            reason,
        };
        let Some(source) = lookup(&item.recording) else {
            plan.skipped.push(skip(SkipReason::RecordingMissing));
            continue;
        };
        // Przycięcie do długości nagrania, a gdy nieznana – do `MAX_SOURCE_FRAMES` (zakres
        // ze spreparowanego pliku albo zbudowany ręcznie nie da sekwencji „bez końca”).
        let Some(range) = item.range.fit(source.total_frames) else {
            plan.skipped.push(skip(SkipReason::OutOfRange));
            continue;
        };
        let start_frame = match start_at {
            Some(at) if index == first => range.clamp(at),
            _ => range.start,
        };
        plan.segments.push(SequenceSegment {
            item: item.id,
            index,
            path: source.path,
            start_frame,
            end_frame: range.end,
            sample_rate: source.sample_rate,
            gap_after_ms: item.gap_after_ms,
        });
    }
    plan
}

/// Długość nagrania w ramkach z długości w ms (zaokrąglenie w górę – przycięcie zakresu nie
/// może uciąć końcówki nagrania przez zaokrąglenie ms).
pub fn duration_ms_to_frames(duration_ms: u64, sample_rate: u32) -> u64 {
    let v = u128::from(duration_ms) * u128::from(sample_rate);
    u64::try_from(v.div_ceil(1000)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(c: char) -> RecordingHash {
        RecordingHash::parse(&c.to_string().repeat(64)).unwrap()
    }

    fn item(id: i64, rec: char, start: u64, end: u64, gap: u32) -> DetailItem {
        DetailItem {
            id: DetailItemId(id),
            recording: hash(rec),
            range: FrameRange::new(start, end).unwrap(),
            gap_after_ms: gap,
        }
    }

    fn source(name: &str, rate: u32, total: Option<u64>) -> RecordingSource {
        RecordingSource {
            path: PathBuf::from(name),
            sample_rate: Some(rate),
            total_frames: total,
        }
    }

    #[test]
    fn hash_nagrania() {
        let upper = "AB".repeat(32);
        assert_eq!(
            RecordingHash::parse(&upper).unwrap().as_str(),
            "ab".repeat(32)
        );
        assert!(RecordingHash::parse("abc").is_none());
        assert!(RecordingHash::parse(&"g".repeat(64)).is_none());
        assert!(RecordingHash::parse(&"a".repeat(65)).is_none());
    }

    #[test]
    fn zakres_ramek() {
        assert!(FrameRange::new(5, 5).is_none());
        assert!(FrameRange::new(6, 5).is_none());
        assert!(FrameRange::new(0, u64::MAX).is_none());
        let r = FrameRange::new(10, 20).unwrap();
        assert_eq!(r.len(), 10);
        assert!(!r.is_empty());
        assert!(r.contains(10) && r.contains(19) && !r.contains(20));
        assert_eq!(r.clamp(0), 10);
        assert_eq!(r.clamp(25), 19);
        assert_eq!(r.clamp_to(15), FrameRange::new(10, 15));
        assert_eq!(r.clamp_to(10), None);
        assert_eq!(r.clamp_to(100), Some(r));
    }

    #[test]
    fn plan_z_dwoch_nagran_przy_roznych_czestotliwosciach() {
        // Część A z nagrania 44,1 kHz, część B z nagrania 48 kHz, potem znowu A.
        let line = DetailLine {
            items: vec![
                item(1, 'a', 44_100, 88_200, 600),
                item(2, 'b', 96_000, 144_000, 0),
                item(3, 'a', 0, 22_050, 1_500),
            ],
            start: None,
        };
        let plan = plan_sequence(&line, PlayFrom::Beginning, |h| {
            match h.as_str().as_bytes()[0] {
                b'a' => Some(source("a.mp3", 44_100, Some(441_000))),
                b'b' => Some(source("b.wav", 48_000, Some(480_000))),
                _ => None,
            }
        });
        assert!(plan.skipped.is_empty());
        let s = &plan.segments;
        assert_eq!(s.len(), 3);
        assert_eq!(
            (s[0].path.to_str(), s[0].start_frame, s[0].end_frame),
            (Some("a.mp3"), 44_100, 88_200)
        );
        assert_eq!(s[1].path.to_str(), Some("b.wav"));
        // Ta sama długość w sekundach mimo różnych częstotliwości.
        assert!((s[0].duration_secs(44_100) - 1.0).abs() < 1e-9);
        assert!((s[1].duration_secs(48_000) - 1.0).abs() < 1e-9);
        assert!((s[2].duration_secs(44_100) - 0.5).abs() < 1e-9);
        // Przerwa jest w ms – w ramkach zależy od częstotliwości.
        assert_eq!(s[0].gap_after_frames(44_100), 26_460);
        assert_eq!(s[0].gap_after_frames(48_000), 28_800);
        assert_eq!(s[1].gap_after_frames(48_000), 0);
        assert_eq!(s[2].gap_after_ms, 1_500);
        assert_eq!(s.iter().map(|x| x.index).collect::<Vec<_>>(), vec![0, 1, 2]);
    }

    #[test]
    fn brakujace_nagranie_jest_pomijane_bez_utraty_pozostalych() {
        let line = DetailLine {
            items: vec![
                item(1, 'a', 0, 100, 600),
                item(2, 'c', 0, 100, 600),
                item(3, 'a', 200, 300, 600),
            ],
            start: None,
        };
        let plan = plan_sequence(&line, PlayFrom::Beginning, |h| {
            (h.as_str().as_bytes()[0] == b'a').then(|| source("a.mp3", 8_000, None))
        });
        assert_eq!(
            plan.segments.iter().map(|s| s.item).collect::<Vec<_>>(),
            vec![DetailItemId(1), DetailItemId(3)]
        );
        assert_eq!(
            plan.skipped,
            vec![SkippedItem {
                item: DetailItemId(2),
                index: 1,
                reason: SkipReason::RecordingMissing
            }]
        );
    }

    #[test]
    fn zakres_przycinany_do_dlugosci_nagrania() {
        let line = DetailLine {
            items: vec![item(1, 'a', 50, 500, 0), item(2, 'a', 400, 600, 0)],
            start: None,
        };
        let plan = plan_sequence(&line, PlayFrom::Beginning, |_| {
            Some(source("a.mp3", 8_000, Some(300)))
        });
        assert_eq!(plan.segments.len(), 1);
        assert_eq!(plan.segments[0].end_frame, 300);
        assert_eq!(plan.skipped[0].reason, SkipReason::OutOfRange);
    }

    #[test]
    fn start_od_znacznika() {
        let mut line = DetailLine {
            items: vec![
                item(1, 'a', 0, 100, 0),
                item(2, 'b', 1_000, 2_000, 0),
                item(3, 'a', 200, 300, 0),
            ],
            start: Some(StartMarker {
                item: DetailItemId(2),
                at: 1_500,
            }),
        };
        let all = |_: &RecordingHash| Some(source("x", 8_000, None));
        let plan = plan_sequence(&line, PlayFrom::StartMarker, all);
        assert_eq!(plan.segments.len(), 2);
        assert_eq!(plan.segments[0].item, DetailItemId(2));
        assert_eq!(plan.segments[0].start_frame, 1_500);
        assert_eq!(plan.segments[1].start_frame, 200);
        // Bez prośby o znacznik – od początku.
        assert_eq!(
            plan_sequence(&line, PlayFrom::Beginning, all)
                .segments
                .len(),
            3
        );
        // Znacznik poza zakresem (np. po przycięciu) – najbliższa ramka części.
        line.start = Some(StartMarker {
            item: DetailItemId(2),
            at: 5_000,
        });
        assert_eq!(
            plan_sequence(&line, PlayFrom::StartMarker, all).segments[0].start_frame,
            1_999
        );
        // Znacznik na części bez nagrania – od następnej dostępnej.
        line.start = Some(StartMarker {
            item: DetailItemId(2),
            at: 1_500,
        });
        let plan = plan_sequence(&line, PlayFrom::StartMarker, |h| {
            (h.as_str().as_bytes()[0] == b'a').then(|| source("a", 8_000, None))
        });
        assert_eq!(plan.segments.len(), 1);
        assert_eq!(plan.segments[0].start_frame, 200);
        assert_eq!(plan.skipped.len(), 1);
        // Znacznik nieistniejącej części – od początku.
        line.start = Some(StartMarker {
            item: DetailItemId(99),
            at: 0,
        });
        assert_eq!(
            plan_sequence(&line, PlayFrom::StartMarker, all)
                .segments
                .len(),
            3
        );
    }

    #[test]
    fn pusta_linia() {
        let plan = plan_sequence(&DetailLine::default(), PlayFrom::StartMarker, |_| None);
        assert!(plan.is_empty() && plan.skipped.is_empty());
    }

    #[test]
    fn spreparowane_zakresy_sa_odrzucane_albo_przycinane_bez_paniki() {
        // Konstruktor: koniec ponad 24 h przy 384 kHz, i64::MAX, u64::MAX, odwrócony.
        for (s, e) in [
            (0, MAX_SOURCE_FRAMES + 1),
            (0, i64::MAX as u64),
            (i64::MAX as u64 - 1, i64::MAX as u64),
            (0, u64::MAX),
            (10, 5),
            (u64::MAX, 0),
        ] {
            assert!(FrameRange::new(s, e).is_none(), "{s}..{e}");
        }
        assert!(FrameRange::new(0, MAX_SOURCE_FRAMES).is_some());

        // Zakres zbudowany ręcznie z pól (pola są publiczne): bez paniki.
        let wild = FrameRange {
            start: i64::MAX as u64,
            end: 5,
        };
        assert_eq!(wild.len(), 0);
        assert_eq!(wild.clamp(0), i64::MAX as u64);
        assert_eq!(wild.fit(None), None);
        let huge = FrameRange {
            start: 100,
            end: u64::MAX,
        };
        assert_eq!(huge.fit(None), FrameRange::new(100, MAX_SOURCE_FRAMES));
        assert_eq!(huge.fit(Some(1_000)), FrameRange::new(100, 1_000));
        assert_eq!(
            huge.fit(Some(u64::MAX)),
            FrameRange::new(100, MAX_SOURCE_FRAMES)
        );
        assert_eq!(huge.fit(Some(50)), None);

        // Nagranie o nieznanej długości: zakres do i64::MAX przycięty, długość sekwencji
        // z MAX_DETAIL_ITEMS takich części i najdłuższymi przerwami mieści się w u64.
        let line = DetailLine {
            items: (0..MAX_DETAIL_ITEMS as i64)
                .map(|id| DetailItem {
                    id: DetailItemId(id),
                    recording: hash('a'),
                    range: FrameRange {
                        start: 0,
                        end: i64::MAX as u64,
                    },
                    gap_after_ms: MAX_GAP_MS,
                })
                .chain([DetailItem {
                    id: DetailItemId(-1),
                    recording: hash('a'),
                    range: FrameRange { start: 9, end: 3 },
                    gap_after_ms: 0,
                }])
                .collect(),
            start: Some(StartMarker {
                item: DetailItemId(0),
                at: u64::MAX,
            }),
        };
        let plan = plan_sequence(&line, PlayFrom::StartMarker, |_| {
            Some(RecordingSource {
                path: PathBuf::from("a"),
                sample_rate: Some(8_000),
                total_frames: None,
            })
        });
        assert_eq!(plan.segments.len(), MAX_DETAIL_ITEMS);
        assert!(plan
            .segments
            .iter()
            .all(|s| s.end_frame == MAX_SOURCE_FRAMES));
        assert_eq!(plan.segments[0].start_frame, MAX_SOURCE_FRAMES - 1);
        assert_eq!(plan.skipped.len(), 1);
        assert_eq!(plan.skipped[0].reason, SkipReason::OutOfRange);
        let len = plan.len_frames_at(384_000).expect("mieści się w u64");
        assert!(len > MAX_SOURCE_FRAMES);

        // Ręcznie zbudowany odcinek z odwróconymi polami: długość 0, bez paniki.
        let seg = SequenceSegment {
            start_frame: 10,
            end_frame: 0,
            ..plan.segments[1].clone()
        };
        assert_eq!(seg.len_frames(), 0);
        assert_eq!(seg.duration_secs(0), 0.0);
        let odd = SequencePlan {
            segments: vec![SequenceSegment {
                start_frame: 0,
                end_frame: u64::MAX,
                sample_rate: Some(1),
                ..seg
            }],
            skipped: Vec::new(),
        };
        assert_eq!(odd.len_frames_at(384_000), None);
    }

    #[test]
    fn dlugosc_sekwencji_w_ramkach_osi() {
        let line = DetailLine {
            items: vec![item(1, 'a', 0, 44_100, 500), item(2, 'b', 0, 48_000, 0)],
            start: None,
        };
        let plan = plan_sequence(&line, PlayFrom::Beginning, |h| {
            Some(match h.as_str().as_bytes()[0] {
                b'a' => source("a", 44_100, None),
                _ => source("b", 48_000, None),
            })
        });
        // 1 s + 0,5 s + 1 s przy 48 kHz.
        assert_eq!(plan.len_frames_at(48_000), Some(120_000));
        assert_eq!(SequencePlan::default().len_frames_at(48_000), Some(0));
    }

    #[test]
    fn dlugosc_w_ramkach_z_ms() {
        assert_eq!(duration_ms_to_frames(1_000, 44_100), 44_100);
        assert_eq!(duration_ms_to_frames(1, 44_100), 45); // 44,1 w górę
        assert_eq!(duration_ms_to_frames(10_000, 48_000), 480_000);
        assert_eq!(duration_ms_to_frames(0, 48_000), 0);
    }
}
