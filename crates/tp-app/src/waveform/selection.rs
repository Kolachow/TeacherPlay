//! Zaznaczenie części i pauz na widmie (PLAN.md §13) – czysta logika bez egui.
//!
//! - klik: zaznaczony zostaje tylko kliknięty element,
//! - Ctrl+klik: dodaje albo usuwa element (tak odznacza się zbędne części i pauzy),
//! - Shift+klik: zakres od ostatnio klikniętego elementu do klikniętego (włącznie),
//! - Esc albo klik na linijce czasu: brak zaznaczenia.
//!
//! Element jest zapamiętany **ramką źródła w swoim środku** (jak kotwica linii szczegółowej
//! z 1.0), a nie numerem odcinka – po zmianie progu ciszy albo cofnięciu zaznaczenie wskazuje
//! odcinki obejmujące te same chwile nagrania ([`Selection::normalize`]). Zapis w sesji:
//! ms czasu źródła (`SessionState::selection`).
//!
//! Zaznaczenie ma dwie właściwości: zakresy do odtwarzania ([`Selection::engine_ranges`] →
//! `Player::play_ranges`) i części do linii szczegółowej z przerwami
//! ([`Selection::detail_parts`] → `Command::detail_add_parts`).

use tp_core::{FrameRange, Schedule, DEFAULT_GAP_MS, MAX_GAP_MS};

use super::segments::{segment_index_at, DisplaySegment};

/// Rodzaj kliknięcia (z modyfikatorów).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickKind {
    /// Zwykły klik – tylko ten element.
    Plain,
    /// Ctrl+klik – dodaj albo usuń element.
    Toggle,
    /// Shift+klik – zakres od ostatnio klikniętego.
    Range,
}

impl ClickKind {
    /// Shift ma pierwszeństwo przed Ctrl (Ctrl+Shift+klik = zakres).
    pub fn from_modifiers(m: &eframe::egui::Modifiers) -> Self {
        if m.shift {
            ClickKind::Range
        } else if m.ctrl || m.command {
            ClickKind::Toggle
        } else {
            ClickKind::Plain
        }
    }
}

/// Zaznaczone odcinki widma.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Ramki źródła wewnątrz zaznaczonych odcinków (środki), rosnąco, bez powtórzeń.
    marks: Vec<u64>,
    /// Ostatnio kliknięty element (początek zakresu dla Shift+klik).
    anchor: Option<u64>,
}

fn mid(seg: &DisplaySegment) -> u64 {
    seg.source.start + (seg.source.end - seg.source.start) / 2
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Indeksy zaznaczonych odcinków, rosnąco, bez powtórzeń.
    pub fn indices(&self, segs: &[DisplaySegment]) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .marks
            .iter()
            .filter_map(|&f| segment_index_at(segs, f))
            .collect();
        out.dedup();
        out
    }

    pub fn contains(&self, segs: &[DisplaySegment], index: usize) -> bool {
        self.marks
            .iter()
            .any(|&f| segment_index_at(segs, f) == Some(index))
    }

    /// Klik na odcinku `index`. Zwraca `true`, gdy zaznaczenie się zmieniło.
    pub fn click(&mut self, segs: &[DisplaySegment], index: usize, kind: ClickKind) -> bool {
        let Some(seg) = segs.get(index) else {
            return false;
        };
        let before = self.marks.clone();
        let m = mid(seg);
        match kind {
            ClickKind::Plain => {
                self.marks = vec![m];
                self.anchor = Some(m);
            }
            ClickKind::Toggle => {
                if self.contains(segs, index) {
                    self.marks
                        .retain(|&f| segment_index_at(segs, f) != Some(index));
                } else {
                    self.insert(m);
                }
                self.anchor = Some(m);
            }
            ClickKind::Range => {
                let from = self
                    .anchor
                    .and_then(|f| segment_index_at(segs, f))
                    .unwrap_or(index);
                let (lo, hi) = (from.min(index), from.max(index));
                self.marks = segs[lo..=hi].iter().map(mid).collect();
                if self.anchor.is_none() {
                    self.anchor = Some(m);
                }
            }
        }
        self.marks != before
    }

    fn insert(&mut self, frame: u64) {
        if let Err(pos) = self.marks.binary_search(&frame) {
            self.marks.insert(pos, frame);
        }
    }

    /// Usuwa zaznaczenie (Esc, klik na linijce czasu). `true`, gdy coś było zaznaczone.
    pub fn clear(&mut self) -> bool {
        self.anchor = None;
        !std::mem::take(&mut self.marks).is_empty()
    }

    /// Po zmianie odcinków (próg ciszy, cofnięcie): każdy element wskazuje środek odcinka,
    /// który teraz obejmuje tę chwilę nagrania; dwa elementy w jednym odcinku = jeden.
    pub fn normalize(&mut self, segs: &[DisplaySegment]) {
        if segs.is_empty() {
            self.marks.clear();
            self.anchor = None;
            return;
        }
        let snap = |f: u64| segment_index_at(segs, f).map(|i| mid(&segs[i]));
        let mut marks: Vec<u64> = self.marks.iter().filter_map(|&f| snap(f)).collect();
        marks.sort_unstable();
        marks.dedup();
        self.marks = marks;
        self.anchor = self.anchor.and_then(snap);
    }

    /// Do zapisu w `session_state.selection` (ms czasu źródła).
    pub fn to_session(&self, sample_rate: u32) -> Vec<u64> {
        let sr = u128::from(sample_rate.max(1));
        let mut out: Vec<u64> = self
            .marks
            .iter()
            .map(|&f| (u128::from(f) * 1000 / sr) as u64)
            .collect();
        out.dedup();
        out
    }

    /// Z zapisu sesji; potem [`Selection::normalize`] na odcinkach nagrania.
    pub fn from_session(ms: &[u64], sample_rate: u32, total_frames: u64) -> Self {
        let sr = u128::from(sample_rate.max(1));
        let mut marks: Vec<u64> = ms
            .iter()
            .map(|&m| (u128::from(m) * sr / 1000).min(u128::from(total_frames)) as u64)
            .collect();
        marks.sort_unstable();
        marks.dedup();
        Self {
            marks,
            anchor: None,
        }
    }

    /// Liczba zaznaczonych części z dźwiękiem.
    pub fn sound_count(&self, segs: &[DisplaySegment]) -> usize {
        self.indices(segs)
            .into_iter()
            .filter(|&i| !segs[i].is_pause())
            .count()
    }

    /// Zakresy dla silnika (`Player::play_ranges`): czas harmonogramu każdego zaznaczonego
    /// odcinka, w kolejności nagrania. Pauza pominięta ma długość 0 – nie trafia do listy.
    pub fn engine_ranges(&self, segs: &[DisplaySegment], schedule: &Schedule) -> Vec<(u64, u64)> {
        self.indices(segs)
            .into_iter()
            .map(|i| {
                let s = segs[i].source;
                (schedule.to_schedule(s.start), schedule.to_schedule(s.end))
            })
            .filter(|(a, b)| b > a)
            .collect()
    }

    /// Części do linii szczegółowej (zakres w ramkach źródła i przerwa po części, ms), w
    /// kolejności nagrania. Przerwa:
    /// - gdy zaznaczenie obejmuje pauzy: długość zaznaczonej pauzy tuż za częścią (tak jak
    ///   gra – zmieniona albo 0 dla pominiętej), a 0, gdy ta pauza nie jest zaznaczona,
    /// - gdy są same części (także jedna): domyślna przerwa [`DEFAULT_GAP_MS`].
    pub fn detail_parts(&self, segs: &[DisplaySegment]) -> Vec<(FrameRange, u32)> {
        let idx = self.indices(segs);
        let with_pauses = idx.iter().any(|&i| segs[i].is_pause());
        idx.iter()
            .filter(|&&i| !segs[i].is_pause())
            .filter_map(|&i| {
                let s = segs[i].source;
                let range = FrameRange::new(s.start, s.end)?;
                let gap = if !with_pauses {
                    DEFAULT_GAP_MS
                } else {
                    match segs.get(i + 1) {
                        Some(p) if p.is_pause() && idx.binary_search(&(i + 1)).is_ok() => {
                            p.played_ms.min(u64::from(MAX_GAP_MS)) as u32
                        }
                        _ => 0,
                    }
                };
                Some((range, gap))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waveform::segments::display_segments;
    use tp_core::{PauseAction, PauseOverride, Segment, SegmentKind};

    const SR: u32 = 1000;

    fn raw() -> Vec<Segment> {
        let s = |kind, start, end| Segment { kind, start, end };
        vec![
            s(SegmentKind::Sound, 0, 4_000),       // 0
            s(SegmentKind::Pause, 4_000, 5_000),   // 1
            s(SegmentKind::Sound, 5_000, 9_000),   // 2
            s(SegmentKind::Pause, 9_000, 11_000),  // 3
            s(SegmentKind::Sound, 11_000, 12_000), // 4
            s(SegmentKind::Pause, 12_000, 13_000), // 5
        ]
    }

    fn schedule(overrides: &[PauseOverride]) -> Schedule {
        Schedule::from_segments(&raw(), SR, 13_000, overrides)
    }

    fn segs() -> Vec<DisplaySegment> {
        display_segments(&schedule(&[]))
    }

    #[test]
    fn klik_ctrl_i_shift() {
        let d = segs();
        let mut s = Selection::default();
        assert!(s.click(&d, 2, ClickKind::Plain));
        assert_eq!(s.indices(&d), vec![2]);
        // Zwykły klik na innym – tylko on.
        s.click(&d, 0, ClickKind::Plain);
        assert_eq!(s.indices(&d), vec![0]);
        // Ctrl+klik dodaje pauzę i część, drugi raz usuwa.
        s.click(&d, 3, ClickKind::Toggle);
        s.click(&d, 4, ClickKind::Toggle);
        assert_eq!(s.indices(&d), vec![0, 3, 4]);
        s.click(&d, 3, ClickKind::Toggle);
        assert_eq!(s.indices(&d), vec![0, 4]);
        // Shift+klik: zakres od ostatnio klikniętego (3) do 1, włącznie.
        s.click(&d, 1, ClickKind::Range);
        assert_eq!(s.indices(&d), vec![1, 2, 3]);
        // Kolejny Shift+klik liczy od tego samego początku.
        s.click(&d, 5, ClickKind::Range);
        assert_eq!(s.indices(&d), vec![3, 4, 5]);
        assert!(s.contains(&d, 4) && !s.contains(&d, 0));
        // Esc.
        assert!(s.clear());
        assert!(s.is_empty());
        assert!(!s.clear());
        // Shift+klik bez poprzedniego kliknięcia = sam element.
        s.click(&d, 2, ClickKind::Range);
        assert_eq!(s.indices(&d), vec![2]);
        // Ten sam zwykły klik drugi raz nic nie zmienia (np. dwuklik).
        s.click(&d, 2, ClickKind::Plain);
        assert!(!s.click(&d, 2, ClickKind::Plain));
    }

    #[test]
    fn zakresy_dla_silnika_z_pominieta_pauza() {
        let segs_raw = raw();
        // Pauza 3 (2 s) skrócona do 0,5 s, pauza 1 pominięta.
        let o = [
            PauseOverride::for_segment(&segs_raw[3], PauseAction::Length { ms: 500 }),
            PauseOverride::for_segment(&segs_raw[1], PauseAction::Skip),
        ];
        let sch = schedule(&o);
        let d = display_segments(&sch);
        let mut s = Selection::default();
        s.click(&d, 0, ClickKind::Plain);
        s.click(&d, 4, ClickKind::Range); // 0..=4
        s.click(&d, 1, ClickKind::Toggle); // pauza pominięta i tak ma 0
        s.click(&d, 2, ClickKind::Toggle); // odznaczona część 2
        let r = s.engine_ranges(&d, &sch);
        // Część 0: 0–4000; pauza 1 pominięta – część 2 zaczyna się w 4000 harmonogramu.
        // Pauza 3 (0,5 s) w harmonogramie: 8000–8500, część 4: 8500–9500.
        assert_eq!(r, vec![(0, 4_000), (8_000, 8_500), (8_500, 9_500)]);
    }

    #[test]
    fn czesci_do_linii_z_przerwami() {
        let d = segs();
        let mut s = Selection::default();
        // Pojedyncza część – przerwa domyślna.
        s.click(&d, 2, ClickKind::Plain);
        assert_eq!(
            s.detail_parts(&d),
            vec![(FrameRange::new(5_000, 9_000).unwrap(), DEFAULT_GAP_MS)]
        );
        // Same części (Ctrl+klik) – też przerwa domyślna.
        s.click(&d, 0, ClickKind::Toggle);
        assert_eq!(
            s.detail_parts(&d).iter().map(|p| p.1).collect::<Vec<_>>(),
            vec![DEFAULT_GAP_MS, DEFAULT_GAP_MS]
        );
        // Shift+klik 0..=5, potem odznaczona pauza 3: przerwa po 0 = pauza 1 (1 s), po 2 = 0
        // (pauza 3 odznaczona), po 4 = pauza 5 (1 s). Kolejność z nagrania.
        s.click(&d, 0, ClickKind::Plain);
        s.click(&d, 5, ClickKind::Range);
        s.click(&d, 3, ClickKind::Toggle);
        let parts = s.detail_parts(&d);
        assert_eq!(
            parts,
            vec![
                (FrameRange::new(0, 4_000).unwrap(), 1_000),
                (FrameRange::new(5_000, 9_000).unwrap(), 0),
                (FrameRange::new(11_000, 12_000).unwrap(), 1_000),
            ]
        );
        assert_eq!(s.sound_count(&d), 3);
        // Same pauzy – żadnej części.
        s.click(&d, 1, ClickKind::Plain);
        assert!(s.detail_parts(&d).is_empty());
    }

    #[test]
    fn przerwa_z_dlugosci_pauzy_przy_odtwarzaniu() {
        let r = raw();
        let o = [
            PauseOverride::for_segment(&r[1], PauseAction::Length { ms: 2_500 }),
            PauseOverride::for_segment(&r[3], PauseAction::Skip),
        ];
        let d = display_segments(&schedule(&o));
        let mut s = Selection::default();
        s.click(&d, 0, ClickKind::Plain);
        s.click(&d, 3, ClickKind::Range);
        let gaps: Vec<u32> = s.detail_parts(&d).iter().map(|p| p.1).collect();
        assert_eq!(gaps, vec![2_500, 0], "zmieniona pauza i pominięta (0)");
    }

    #[test]
    fn zaznaczenie_po_zmianie_odcinkow_i_w_sesji() {
        let d = segs();
        let mut s = Selection::default();
        s.click(&d, 2, ClickKind::Plain);
        s.click(&d, 3, ClickKind::Toggle);
        // Inny próg: część 2 zaczyna się wcześniej, pauza 3 jest krótsza.
        let shifted: Vec<Segment> = {
            let mut v = raw();
            v[1].end = 4_500;
            v[2].start = 4_500;
            v[3].end = 10_500;
            v[4].start = 10_500;
            v
        };
        let d2 = display_segments(&Schedule::from_segments(&shifted, SR, 13_000, &[]));
        s.normalize(&d2);
        assert_eq!(s.indices(&d2), vec![2, 3]);
        // Zapis w ms i odczyt.
        let ms = s.to_session(SR);
        let back = Selection::from_session(&ms, SR, 13_000);
        assert_eq!(back.indices(&d2), vec![2, 3]);
        // Wartości spoza nagrania – przycięte do końca (ostatni odcinek).
        let far = Selection::from_session(&[99_000], SR, 13_000);
        assert_eq!(far.indices(&d2), vec![5]);
        // Puste odcinki – puste zaznaczenie.
        let mut e = back.clone();
        e.normalize(&[]);
        assert!(e.is_empty());
    }

    #[test]
    fn modyfikatory() {
        use eframe::egui::Modifiers;
        assert_eq!(
            ClickKind::from_modifiers(&Modifiers::NONE),
            ClickKind::Plain
        );
        assert_eq!(
            ClickKind::from_modifiers(&Modifiers::CTRL),
            ClickKind::Toggle
        );
        assert_eq!(
            ClickKind::from_modifiers(&Modifiers::SHIFT),
            ClickKind::Range
        );
        assert_eq!(
            ClickKind::from_modifiers(&(Modifiers::CTRL | Modifiers::SHIFT)),
            ClickKind::Range
        );
    }
}
