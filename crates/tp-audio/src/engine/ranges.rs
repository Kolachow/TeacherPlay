//! Odtwarzanie wybranych zakresów (zaznaczenie na widmie, dwuklik na części).
//!
//! [`RangePlan`] to lista zakresów `[start, end)` w czasie harmonogramu (albo osi
//! sekwencji), grana po kolei jako jeden ciągły „plan”: zakresy sąsiadujące tworzą jeden
//! odcinek, a między niesąsiadującymi nie ma przerwy – następny zaczyna się od razu, z
//! wyciszeniem i narastaniem po 5 ms na cięciu (jak przy pominiętej pauzie). Po ostatnim
//! zakresie wejście time-stretchu to same zera, więc przy żadnym tempie nie słychać
//! niczego zza końca.
//!
//! [`Timeline`] – odcinki odtwarzania, które czyta [`super::reader::SchedReader`]: cały
//! harmonogram albo tylko jego fragmenty z planu (czas planu).

use tp_core::schedule::{Item, ItemKind, Schedule};

/// Lista zakresów do zagrania, w kolejności czasu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangePlan {
    /// Zakresy po uporządkowaniu (rosnąco, niepuste, rozłączne; nakładające się złączone).
    ranges: Vec<(u64, u64)>,
    /// Czas planu, w którym zaczyna się każdy zakres.
    offsets: Vec<u64>,
    len: u64,
}

impl RangePlan {
    /// Plan z dowolnej listy zakresów `[start, end)` (czas harmonogramu). Zakresy są
    /// sortowane, przycinane do `timeline_len`, puste pomijane, a nakładające się łączone
    /// (sąsiadujące zostają osobno – grają i tak bez przerwy). `None`, gdy nic nie zostało.
    pub fn new(ranges: &[(u64, u64)], timeline_len: u64) -> Option<Self> {
        let mut v: Vec<(u64, u64)> = ranges
            .iter()
            .map(|&(a, b)| (a.min(timeline_len), b.min(timeline_len)))
            .filter(|&(a, b)| a < b)
            .collect();
        v.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(v.len());
        for (a, b) in v {
            match merged.last_mut() {
                Some(last) if a < last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        if merged.is_empty() {
            return None;
        }
        let mut offsets = Vec::with_capacity(merged.len());
        let mut len = 0;
        for &(a, b) in &merged {
            offsets.push(len);
            len += b - a;
        }
        Some(Self {
            ranges: merged,
            offsets,
            len,
        })
    }

    /// Zakresy po uporządkowaniu (indeksy w [`crate::RangeStatus`] odnoszą się do tej listy).
    pub fn ranges(&self) -> &[(u64, u64)] {
        &self.ranges
    }

    /// Łączna długość (ramki, tempo 1,0×).
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Początek pierwszego zakresu (czas harmonogramu).
    pub fn start(&self) -> u64 {
        self.ranges[0].0
    }

    /// Koniec ostatniego zakresu (czas harmonogramu) – tu staje kursor po zagraniu.
    pub fn end(&self) -> u64 {
        self.ranges[self.ranges.len() - 1].1
    }

    /// Indeks zakresu, który gra w czasie planu `u` (za końcem – ostatni).
    pub fn index_at(&self, u: u64) -> usize {
        self.offsets.partition_point(|&o| o <= u).saturating_sub(1)
    }

    /// Czas harmonogramu dla czasu planu `u` (za końcem planu – [`Self::end`]).
    pub fn to_schedule(&self, u: u64) -> u64 {
        if u >= self.len {
            return self.end();
        }
        let i = self.index_at(u);
        self.ranges[i].0 + (u - self.offsets[i])
    }

    /// Czas planu dla czasu harmonogramu `t`, jeśli `t` leży w którymś zakresie (koniec
    /// ostatniego zakresu też się liczy – to koniec planu).
    pub fn to_plan(&self, t: u64) -> Option<u64> {
        if t == self.end() {
            return Some(self.len);
        }
        let i = self.ranges.partition_point(|&(_, b)| b <= t);
        let &(a, b) = self.ranges.get(i)?;
        (a <= t && t < b).then(|| self.offsets[i] + (t - a))
    }

    /// Czas planu pierwszego zaznaczonego miejsca od `t` wzwyż (np. cel „Pomiń pauzę”, gdy
    /// pauza za zakresem nie jest zaznaczona). Za ostatnim zakresem – koniec planu.
    pub fn next_at_or_after(&self, t: u64) -> u64 {
        if let Some(u) = self.to_plan(t) {
            return u;
        }
        let i = self.ranges.partition_point(|&(_, b)| b <= t);
        self.offsets.get(i).copied().unwrap_or(self.len)
    }

    /// Ten sam plan przeniesiony na nowy harmonogram (przez czas oryginału) – po zmianie
    /// długości pauz w trakcie odtwarzania zakresów.
    pub fn remap(&self, old: &Schedule, new: &Schedule) -> Option<Self> {
        let map = |t: u64| new.to_schedule(old.to_source(t));
        let v: Vec<(u64, u64)> = self.ranges.iter().map(|&(a, b)| (map(a), map(b))).collect();
        Self::new(&v, new.len())
    }
}

/// Odcinki odtwarzania czytane przez [`super::reader::SchedReader`].
#[derive(Clone, Debug)]
pub(crate) struct Timeline {
    items: Vec<Item>,
    len: u64,
    source_frames: u64,
}

impl Timeline {
    /// Cały harmonogram.
    pub(crate) fn full(schedule: &Schedule) -> Self {
        Self {
            items: schedule.items().to_vec(),
            len: schedule.len(),
            source_frames: schedule.source_frames(),
        }
    }

    /// Tylko zakresy planu, jeden za drugim (czas planu).
    pub(crate) fn planned(schedule: &Schedule, plan: &RangePlan) -> Self {
        let mut items = Vec::new();
        let mut u = 0u64;
        for &(a, b) in plan.ranges() {
            let want = u + (b - a);
            let first = schedule.items().partition_point(|it| it.end() <= a);
            for it in &schedule.items()[first..] {
                if it.start >= b {
                    break;
                }
                let s = it.start.max(a);
                let e = it.end().min(b);
                if s >= e {
                    continue;
                }
                let kind = match it.kind {
                    ItemKind::Source { from } => ItemKind::Source {
                        from: from + (s - it.start),
                    },
                    ItemKind::Silence => ItemKind::Silence,
                };
                items.push(Item {
                    segment: it.segment,
                    kind,
                    start: u,
                    len: e - s,
                });
                u += e - s;
            }
            // Fragment bez odcinków (nie powinno się zdarzyć) – cisza tej długości.
            if u < want {
                items.push(Item {
                    segment: usize::MAX,
                    kind: ItemKind::Silence,
                    start: u,
                    len: want - u,
                });
                u = want;
            }
        }
        Self {
            items,
            len: u,
            source_frames: schedule.source_frames(),
        }
    }

    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    pub(crate) fn items(&self) -> &[Item] {
        &self.items
    }

    pub(crate) fn source_frames(&self) -> u64 {
        self.source_frames
    }

    /// Indeks odcinka zawierającego czas `t`.
    pub(crate) fn item_index_at(&self, t: u64) -> Option<usize> {
        if t >= self.len {
            return None;
        }
        let i = self.items.partition_point(|it| it.end() <= t);
        (i < self.items.len() && self.items[i].start <= t).then_some(i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_core::silence::{Segment, SegmentKind};

    #[test]
    fn plan_sortuje_laczy_i_mapuje() {
        let p = RangePlan::new(
            &[(500, 600), (100, 200), (150, 250), (250, 300), (900, 2000)],
            1000,
        )
        .expect("plan");
        assert_eq!(
            p.ranges(),
            &[(100, 250), (250, 300), (500, 600), (900, 1000)]
        );
        assert_eq!(p.len(), 150 + 50 + 100 + 100);
        assert_eq!(p.to_schedule(0), 100);
        assert_eq!(p.to_schedule(150), 250);
        assert_eq!(p.to_schedule(200), 500);
        assert_eq!(p.to_schedule(p.len()), 1000);
        assert_eq!(p.to_plan(520), Some(220));
        assert_eq!(p.to_plan(400), None);
        assert_eq!(p.to_plan(1000), Some(p.len()));
        assert_eq!(p.next_at_or_after(400), 200);
        assert_eq!(p.next_at_or_after(50), 0);
        assert_eq!(p.index_at(199), 1);
        assert_eq!(p.index_at(200), 2);
        assert!(RangePlan::new(&[(5, 5), (2000, 3000)], 1000).is_none());
    }

    #[test]
    fn os_czasu_planu_z_harmonogramu() {
        let seg = |kind, start, end| Segment { kind, start, end };
        let segs = [
            seg(SegmentKind::Sound, 0, 1000),
            seg(SegmentKind::Pause, 1000, 1500),
            seg(SegmentKind::Sound, 1500, 3000),
        ];
        let s = Schedule::from_segments(&segs, 1000, 3000, &[]);
        let p = RangePlan::new(&[(200, 800), (1500, 2000)], s.len()).expect("plan");
        let tl = Timeline::planned(&s, &p);
        assert_eq!(tl.len(), 600 + 500);
        assert_eq!(tl.items().len(), 2);
        assert_eq!(tl.items()[0].kind, ItemKind::Source { from: 200 });
        assert_eq!(tl.items()[1].kind, ItemKind::Source { from: 1500 });
        assert_eq!(tl.items()[1].start, 600);
        assert_eq!(tl.item_index_at(599), Some(0));
        assert_eq!(tl.item_index_at(600), Some(1));
        assert_eq!(tl.item_index_at(1100), None);
    }
}
