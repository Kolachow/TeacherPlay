//! Dane do narysowania jednego nagrania: cache widma + odcinki z harmonogramu.
//!
//! Widmo pokazuje **oryginalną oś czasu** (ramki źródła), bo pauzy są kotwiczone ramką
//! źródła i tak też ustawia się kursor (`Player::source_position`). Zmiany pauz widać
//! jako kolor/kreskowanie i liczbę pod widmem.

use std::ops::Range;
use std::sync::Arc;

use tp_audio::PeakCache;
use tp_core::{PauseAction, Schedule, Segment, SegmentKind};

/// Jak narysować odcinek.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentState {
    /// Fragment z dźwiękiem.
    Sound,
    /// Pauza bez zmian.
    Pause,
    /// Pauza o zmienionej długości.
    PauseModified,
    /// Pauza pominięta (przycisk „×” albo długość 0).
    PauseSkipped,
}

impl SegmentState {
    pub fn is_pause(self) -> bool {
        self != SegmentState::Sound
    }
}

/// Odcinek nagrania gotowy do rysowania.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplaySegment {
    /// Odcinek w ramkach źródła `[start, end)`.
    pub source: Segment,
    pub state: SegmentState,
    /// Modyfikacja pauzy obowiązująca w harmonogramie.
    pub action: Option<PauseAction>,
    /// Długość oryginalna (ms).
    pub original_ms: u64,
    /// Długość przy odtwarzaniu (ms): wpisana dla zmienionej pauzy, 0 dla pominiętej.
    pub played_ms: u64,
}

impl DisplaySegment {
    /// Długość pokazywana pod widmem. Dla pominiętej pauzy – oryginalna (przygaszona).
    pub fn label_ms(&self) -> u64 {
        match self.state {
            SegmentState::PauseSkipped => self.original_ms,
            _ => self.played_ms,
        }
    }

    pub fn is_pause(&self) -> bool {
        self.state.is_pause()
    }
}

fn frames_to_ms(frames: u64, sample_rate: u32) -> u64 {
    if sample_rate == 0 {
        return 0;
    }
    ((u128::from(frames) * 1000 + u128::from(sample_rate) / 2) / u128::from(sample_rate)) as u64
}

/// Odcinki do rysowania z harmonogramu (`Schedule::segments`).
pub fn display_segments(schedule: &Schedule) -> Vec<DisplaySegment> {
    let sr = schedule.sample_rate();
    schedule
        .segments()
        .iter()
        .map(|s| {
            let original_ms = frames_to_ms(s.source.len_frames(), sr);
            let (state, played_ms) = match s.source.kind {
                SegmentKind::Sound => (SegmentState::Sound, original_ms),
                SegmentKind::Pause if s.is_skipped() => (SegmentState::PauseSkipped, 0),
                SegmentKind::Pause => match s.action {
                    Some(PauseAction::Length { ms }) if u64::from(ms) != original_ms => {
                        (SegmentState::PauseModified, u64::from(ms))
                    }
                    _ => (SegmentState::Pause, original_ms),
                },
            };
            DisplaySegment {
                source: s.source,
                state,
                action: s.action,
                original_ms,
                played_ms,
            }
        })
        .collect()
}

/// Wszystko, czego widget widma potrzebuje o nagraniu. Tworzone raz po wczytaniu pliku;
/// po każdej zmianie pauz (komenda, cofnięcie, zmiana progu) – [`WaveformData::set_schedule`].
#[derive(Clone)]
pub struct WaveformData {
    peaks: Arc<PeakCache>,
    segments: Vec<DisplaySegment>,
    /// Wzmocnienie rysowania: ciche nagranie wypełnia wysokość widma.
    gain: f32,
    /// Identyfikator cache widma (stały dla tego nagrania; unieważnia cache kolumn).
    peaks_id: u64,
    /// Zmienia się przy każdej zmianie odcinków.
    revision: u64,
}

impl WaveformData {
    pub fn new(peaks: Arc<PeakCache>, schedule: &Schedule) -> Self {
        let gain = display_gain(&peaks);
        Self {
            segments: display_segments(schedule),
            peaks,
            gain,
            peaks_id: next_revision(),
            revision: next_revision(),
        }
    }

    /// Podmienia odcinki po zmianie harmonogramu (np. po `store.execute`).
    pub fn set_schedule(&mut self, schedule: &Schedule) {
        self.segments = display_segments(schedule);
        self.revision = next_revision();
    }

    pub fn peaks(&self) -> &Arc<PeakCache> {
        &self.peaks
    }

    pub fn segments(&self) -> &[DisplaySegment] {
        &self.segments
    }

    pub fn sample_rate(&self) -> u32 {
        self.peaks.sample_rate()
    }

    pub fn total_frames(&self) -> u64 {
        self.peaks.total_frames()
    }

    pub fn gain(&self) -> f32 {
        self.gain
    }

    pub fn peaks_id(&self) -> u64 {
        self.peaks_id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Indeks odcinka zawierającego ramkę (ostatni odcinek dla ramki = koniec nagrania).
    pub fn segment_index_at(&self, frame: u64) -> Option<usize> {
        segment_index_at(&self.segments, frame)
    }

    /// Indeks odcinka, który zaczyna się w ramce `start` (stały identyfikator odcinka,
    /// dopóki nie zmieni się segmentacja).
    pub fn segment_index_starting_at(&self, start: u64) -> Option<usize> {
        self.segments
            .binary_search_by_key(&start, |s| s.source.start)
            .ok()
    }

    /// Odcinki choć częściowo widoczne w `[start, end)`.
    pub fn visible_range(&self, start: f64, end: f64) -> Range<usize> {
        visible_range(&self.segments, start, end)
    }
}

/// Wspólne dla testów i widgetu: odcinek zawierający ramkę.
pub fn segment_index_at(segments: &[DisplaySegment], frame: u64) -> Option<usize> {
    if segments.is_empty() {
        return None;
    }
    let i = segments.partition_point(|s| s.source.end <= frame);
    Some(i.min(segments.len() - 1))
}

/// Odcinki przecinające `[start, end)`.
pub fn visible_range(segments: &[DisplaySegment], start: f64, end: f64) -> Range<usize> {
    let first = segments.partition_point(|s| (s.source.end as f64) <= start);
    let last = segments.partition_point(|s| (s.source.start as f64) < end);
    first..last.max(first)
}

fn display_gain(peaks: &PeakCache) -> f32 {
    let top = peaks.level_count().saturating_sub(1);
    let peak = peaks
        .level(top)
        .iter()
        .map(|b| b.max.abs().max(b.min.abs()))
        .fold(0.0f32, f32::max);
    if peak.is_finite() && peak > 1e-4 {
        (0.95 / peak).clamp(1.0, 8.0)
    } else {
        1.0
    }
}

fn next_revision() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_core::PauseOverride;

    const SR: u32 = 1000;

    fn seg(kind: SegmentKind, start: u64, end: u64) -> Segment {
        Segment { kind, start, end }
    }

    fn sample() -> Vec<Segment> {
        vec![
            seg(SegmentKind::Sound, 0, 4_000),
            seg(SegmentKind::Pause, 4_000, 5_200),
            seg(SegmentKind::Sound, 5_200, 9_000),
            seg(SegmentKind::Pause, 9_000, 10_000),
            seg(SegmentKind::Sound, 10_000, 12_000),
            seg(SegmentKind::Pause, 12_000, 13_000),
        ]
    }

    #[test]
    fn stany_odcinkow_z_harmonogramu() {
        let segs = sample();
        let overrides = [
            PauseOverride::for_segment(&segs[1], PauseAction::Length { ms: 2_500 }),
            PauseOverride::for_segment(&segs[3], PauseAction::Skip),
            // Długość równa oryginałowi = bez zmian.
            PauseOverride::for_segment(&segs[5], PauseAction::Length { ms: 1_000 }),
        ];
        let sch = Schedule::from_segments(&segs, SR, 13_000, &overrides);
        let d = display_segments(&sch);
        assert_eq!(d.len(), 6);
        assert_eq!(d[0].state, SegmentState::Sound);
        assert_eq!(d[0].label_ms(), 4_000);
        assert_eq!(d[1].state, SegmentState::PauseModified);
        assert_eq!((d[1].original_ms, d[1].played_ms), (1_200, 2_500));
        assert_eq!(d[1].label_ms(), 2_500);
        assert_eq!(d[3].state, SegmentState::PauseSkipped);
        assert_eq!(d[3].played_ms, 0);
        assert_eq!(d[3].label_ms(), 1_000, "pominięta pokazuje oryginał");
        assert_eq!(d[5].state, SegmentState::Pause);
    }

    #[test]
    fn dlugosc_zero_to_pominiecie() {
        let segs = sample();
        let o = [PauseOverride::for_segment(
            &segs[1],
            PauseAction::Length { ms: 0 },
        )];
        let sch = Schedule::from_segments(&segs, SR, 13_000, &o);
        assert_eq!(display_segments(&sch)[1].state, SegmentState::PauseSkipped);
    }

    #[test]
    fn wyszukiwanie_odcinkow() {
        let sch = Schedule::from_segments(&sample(), SR, 13_000, &[]);
        let d = display_segments(&sch);
        assert_eq!(segment_index_at(&d, 0), Some(0));
        assert_eq!(segment_index_at(&d, 3_999), Some(0));
        assert_eq!(segment_index_at(&d, 4_000), Some(1));
        assert_eq!(segment_index_at(&d, 13_000), Some(5), "koniec nagrania");
        assert_eq!(segment_index_at(&[], 5), None);
        assert_eq!(visible_range(&d, 0.0, 13_000.0), 0..6);
        assert_eq!(visible_range(&d, 4_500.0, 9_500.0), 1..4);
        assert_eq!(visible_range(&d, 4_000.0, 5_200.0), 1..2);
        assert_eq!(visible_range(&d, 20_000.0, 30_000.0).len(), 0);
    }

    #[test]
    fn caly_plik_bez_pauz() {
        let sch = Schedule::identity(5_000, SR);
        let d = display_segments(&sch);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].state, SegmentState::Sound);
        assert_eq!(d[0].label_ms(), 5_000);
    }
}
