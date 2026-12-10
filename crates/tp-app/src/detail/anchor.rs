//! Który fragment pokazuje linia szczegółowa i jak mapować czas ↔ piksel w jego obrębie.
//!
//! Czysta logika bez egui. Fragment jest kotwiczony **czasem** (ramka źródła w jego
//! środku), a nie numerem odcinka: po zmianie progu ciszy albo cofnięciu zmiany linia
//! pokazuje odcinek, który teraz obejmuje ten moment nagrania.

use tp_store::DetailFragment;

use crate::waveform::{segments::segment_index_at, DisplaySegment};

/// Kotwica linii szczegółowej: ramka źródła wewnątrz pokazywanego fragmentu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DetailAnchor {
    frame: u64,
}

impl DetailAnchor {
    /// Kotwica w ramce źródła (np. z dwukliku na widmie).
    pub fn at_frame(frame: u64) -> Self {
        Self { frame }
    }

    /// Kotwica dla odcinka: jego środek (odporny na drobne przesunięcia granic).
    pub fn for_segment(start: u64, end: u64) -> Self {
        Self {
            frame: start + end.saturating_sub(start) / 2,
        }
    }

    /// Z zapisu sesji (`DetailFragment { at_ms }`), przycięte do długości nagrania.
    pub fn from_session(d: &DetailFragment, sample_rate: u32, total_frames: u64) -> Self {
        let sr = u128::from(sample_rate.max(1));
        let frame = (u128::from(d.at_ms) * sr / 1000).min(u128::from(total_frames));
        Self {
            frame: frame as u64,
        }
    }

    /// Do zapisu w `session_state.detail`.
    pub fn to_session(self, sample_rate: u32) -> DetailFragment {
        let sr = u128::from(sample_rate.max(1));
        DetailFragment {
            at_ms: (u128::from(self.frame) * 1000 / sr) as u64,
        }
    }

    pub fn frame(self) -> u64 {
        self.frame
    }

    /// Odcinek obejmujący kotwicę: `(indeks, odcinek)`; `None` dla pustej segmentacji.
    pub fn resolve(self, segments: &[DisplaySegment]) -> Option<(usize, DisplaySegment)> {
        segment_index_at(segments, self.frame).map(|i| (i, segments[i]))
    }
}

/// Liniowe mapowanie fragmentu `[start, end)` na szerokość linii szczegółowej.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FragmentScale {
    pub start: u64,
    pub end: u64,
    pub left: f32,
    pub width: f32,
}

impl FragmentScale {
    pub fn new(start: u64, end: u64, left: f32, width: f32) -> Self {
        Self {
            start,
            end: end.max(start + 1),
            left,
            width: width.max(1.0),
        }
    }

    fn len(&self) -> f64 {
        (self.end - self.start) as f64
    }

    pub fn contains(&self, frame: u64) -> bool {
        frame >= self.start && frame <= self.end
    }

    pub fn frame_to_x(&self, frame: u64) -> f32 {
        let t = (frame as f64 - self.start as f64) / self.len();
        self.left + (t * f64::from(self.width)) as f32
    }

    /// Ramka pod pikselem, przycięta do fragmentu (znacznik nie wyjdzie poza fragment).
    pub fn x_to_frame(&self, x: f32) -> u64 {
        let t = (f64::from(x - self.left) / f64::from(self.width)).clamp(0.0, 1.0);
        let f = self.start as f64 + t * self.len();
        (f.round() as u64).clamp(self.start, self.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waveform::SegmentState;
    use tp_core::{Segment, SegmentKind};

    fn seg(kind: SegmentKind, start: u64, end: u64) -> DisplaySegment {
        DisplaySegment {
            source: Segment { kind, start, end },
            state: if kind == SegmentKind::Pause {
                SegmentState::Pause
            } else {
                SegmentState::Sound
            },
            action: None,
            original_ms: (end - start) / 48,
            played_ms: (end - start) / 48,
        }
    }

    fn segs() -> Vec<DisplaySegment> {
        vec![
            seg(SegmentKind::Sound, 0, 48_000),
            seg(SegmentKind::Pause, 48_000, 72_000),
            seg(SegmentKind::Sound, 72_000, 144_000),
        ]
    }

    #[test]
    fn kotwica_w_srodku_odcinka() {
        let a = DetailAnchor::for_segment(48_000, 72_000);
        assert_eq!(a.frame(), 60_000);
        let (i, s) = a.resolve(&segs()).unwrap();
        assert_eq!(i, 1);
        assert_eq!(s.source.start, 48_000);
    }

    #[test]
    fn kotwica_przezywa_zmiane_segmentacji() {
        // Po zmianie progu pauza zaczyna się wcześniej – kotwica czasu wskazuje tę samą pauzę.
        let a = DetailAnchor::for_segment(48_000, 72_000);
        let after = vec![
            seg(SegmentKind::Sound, 0, 40_000),
            seg(SegmentKind::Pause, 40_000, 75_000),
            seg(SegmentKind::Sound, 75_000, 144_000),
        ];
        let (i, s) = a.resolve(&after).unwrap();
        assert_eq!(i, 1);
        assert_eq!((s.source.start, s.source.end), (40_000, 75_000));
        assert!(a.resolve(&[]).is_none());
    }

    #[test]
    fn sesja_w_ms_tam_i_z_powrotem() {
        let a = DetailAnchor::at_frame(60_000);
        let d = a.to_session(48_000);
        assert_eq!(d.at_ms, 1250);
        assert_eq!(DetailAnchor::from_session(&d, 48_000, 144_000), a);
        // Poza nagraniem → przycięte do końca (ostatni odcinek).
        let far = DetailFragment { at_ms: 99_000 };
        let b = DetailAnchor::from_session(&far, 48_000, 144_000);
        assert_eq!(b.frame(), 144_000);
        assert_eq!(b.resolve(&segs()).unwrap().0, 2);
    }

    #[test]
    fn skala_fragmentu() {
        let s = FragmentScale::new(48_000, 72_000, 10.0, 240.0);
        assert_eq!(s.frame_to_x(48_000), 10.0);
        assert_eq!(s.frame_to_x(72_000), 250.0);
        assert_eq!(s.frame_to_x(60_000), 130.0);
        assert_eq!(s.x_to_frame(130.0), 60_000);
        // Poza obszarem – przycięte do fragmentu.
        assert_eq!(s.x_to_frame(-50.0), 48_000);
        assert_eq!(s.x_to_frame(999.0), 72_000);
        assert!(s.contains(72_000) && !s.contains(72_001));
        // Pusty odcinek nie dzieli przez zero.
        let z = FragmentScale::new(5, 5, 0.0, 0.0);
        assert!(z.frame_to_x(5).is_finite());
    }
}
