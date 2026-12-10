//! Rozmieszczenie części na linii szczegółowej i miejsca upuszczenia – czysta logika bez
//! egui (testowana).
//!
//! Części i przerwy między nimi mają szerokość proporcjonalną do czasu, ale nie mniejszą
//! niż minimum (krótka część musi dać się kliknąć i przeciągnąć). Gdy całość nie mieści
//! się w oknie, linia przewija się w poziomie.

/// Położenie części (i przerwy za nią) na linii w pikselach od lewej krawędzi.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartSlot {
    pub x0: f32,
    pub x1: f32,
    /// Przerwa za częścią (`None` po ostatniej – przerwy na końcu linii nie słychać
    /// w żadnym kolejnym miejscu, więc nie jest rysowana).
    pub gap: Option<(f32, f32)>,
}

impl PartSlot {
    pub fn center(&self) -> f32 {
        (self.x0 + self.x1) / 2.0
    }

    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }
}

/// Wymiary rozmieszczenia.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    /// Dostępna szerokość (bez przewijania).
    pub width: f32,
    pub min_part: f32,
    pub min_gap: f32,
}

/// Rozmieszcza części o długościach `lens_ms` z przerwami `gaps_ms` (przerwa za częścią).
/// Zwraca miejsca i szerokość całej treści (≥ `m.width`, gdy trzeba przewijać).
pub fn layout_line(lens_ms: &[u64], gaps_ms: &[u32], m: &LineMetrics) -> (Vec<PartSlot>, f32) {
    let n = lens_ms.len();
    if n == 0 {
        return (Vec::new(), m.width);
    }
    let gap_ms = |i: usize| u64::from(gaps_ms.get(i).copied().unwrap_or(0));
    let total: u64 = lens_ms.iter().sum::<u64>() + (0..n - 1).map(gap_ms).sum::<u64>();
    // Miejsce na proporcje po odjęciu minimów – tak suma mieści się w oknie, dopóki minima
    // na to pozwalają.
    let fixed = n as f32 * m.min_part + (n - 1) as f32 * m.min_gap;
    let scale = ((m.width - fixed).max(0.0)) / total.max(1) as f32;
    let mut x = 0.0;
    let mut out = Vec::with_capacity(n);
    for (i, &len) in lens_ms.iter().enumerate() {
        let w = m.min_part + len as f32 * scale;
        let x0 = x;
        let x1 = x0 + w;
        x = x1;
        let gap = (i + 1 < n).then(|| {
            let g = m.min_gap + gap_ms(i) as f32 * scale;
            let r = (x, x + g);
            x += g;
            r
        });
        out.push(PartSlot { x0, x1, gap });
    }
    (out, x.max(m.width))
}

/// Indeks wstawienia (0..=n) dla punktu `x`: przed pierwszą częścią, której środek leży
/// na prawo od `x`.
pub fn drop_index(slots: &[PartSlot], x: f32) -> usize {
    slots.iter().take_while(|s| s.center() < x).count()
}

/// Indeks dla `Command::detail_move` (miejsce **po usunięciu** przenoszonej części) przy
/// upuszczeniu części z miejsca `from` w miejscu wstawienia `drop`. `None` – bez zmiany.
pub fn move_index(from: usize, drop: usize) -> Option<usize> {
    let to = if drop > from { drop - 1 } else { drop };
    (to != from).then_some(to)
}

/// Część pod punktem `x` (przerwy nie należą do części).
pub fn part_at(slots: &[PartSlot], x: f32) -> Option<usize> {
    slots.iter().position(|s| x >= s.x0 && x < s.x1)
}

/// Przerwa (za częścią o indeksie) pod punktem `x`.
pub fn gap_at(slots: &[PartSlot], x: f32) -> Option<usize> {
    slots
        .iter()
        .position(|s| s.gap.is_some_and(|(a, b)| x >= a && x < b))
}

/// Ramka źródła części `[start, end)` pod punktem `x` jej miejsca.
pub fn frame_in(slot: &PartSlot, start: u64, end: u64, x: f32) -> u64 {
    let t = ((x - slot.x0) / slot.width().max(1.0)).clamp(0.0, 1.0);
    let f = start as f64 + f64::from(t) * (end.saturating_sub(start)) as f64;
    (f.round() as u64).clamp(start, end.saturating_sub(1).max(start))
}

/// Położenie ramki źródła w miejscu części.
pub fn x_of(slot: &PartSlot, start: u64, end: u64, frame: u64) -> f32 {
    let len = end.saturating_sub(start).max(1) as f64;
    let t = (frame.saturating_sub(start) as f64 / len).clamp(0.0, 1.0);
    slot.x0 + (t * f64::from(slot.width())) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: LineMetrics = LineMetrics {
        width: 1000.0,
        min_part: 40.0,
        min_gap: 16.0,
    };

    #[test]
    fn proporcje_i_minima() {
        // 9 s, 0,6 s przerwy, 3 s – mieści się w 1000 px.
        let (s, w) = layout_line(&[9_000, 3_000], &[600, 600], &M);
        assert_eq!(w, 1000.0);
        assert_eq!(s.len(), 2);
        assert!(s[0].width() > 2.5 * s[1].width());
        let g = s[0].gap.unwrap();
        assert_eq!(g.0, s[0].x1);
        assert_eq!(g.1, s[1].x0);
        assert!(s[1].gap.is_none(), "bez przerwy na końcu");
        assert!((s[1].x1 - 1000.0).abs() < 0.01, "cała szerokość");
        // Przerwa 0 – tylko minimum (klikalna, edycja długości).
        let (s, _) = layout_line(&[1_000, 1_000], &[0, 0], &M);
        let g = s[0].gap.unwrap();
        assert!((g.1 - g.0 - M.min_gap).abs() < 0.01);
        // Bardzo wiele części – minima przekraczają okno: przewijanie.
        let lens = vec![100; 40];
        let (s, w) = layout_line(&lens, &[0; 40], &M);
        assert!(w > 1000.0);
        assert!(s.iter().all(|p| p.width() >= M.min_part - 0.01));
        // Pusta linia.
        assert_eq!(layout_line(&[], &[], &M), (Vec::new(), 1000.0));
    }

    #[test]
    fn upuszczanie_i_przenoszenie() {
        let (s, _) = layout_line(&[1_000, 1_000, 1_000], &[0, 0, 0], &M);
        assert_eq!(drop_index(&s, -5.0), 0);
        assert_eq!(drop_index(&s, s[0].center() + 1.0), 1);
        assert_eq!(drop_index(&s, s[2].center() + 1.0), 3);
        // Część 0 upuszczona za ostatnią → indeks 2 po usunięciu.
        assert_eq!(move_index(0, 3), Some(2));
        // W to samo miejsce (przed sobą albo za sobą) – nic.
        assert_eq!(move_index(1, 1), None);
        assert_eq!(move_index(1, 2), None);
        assert_eq!(move_index(2, 0), Some(0));
        assert_eq!(part_at(&s, s[1].center()), Some(1));
        assert_eq!(part_at(&s, s[0].gap.unwrap().0 + 1.0), None);
        assert_eq!(gap_at(&s, s[0].gap.unwrap().0 + 1.0), Some(0));
    }

    #[test]
    fn ramka_w_czesci() {
        let slot = PartSlot {
            x0: 100.0,
            x1: 300.0,
            gap: None,
        };
        assert_eq!(frame_in(&slot, 1_000, 3_000, 200.0), 2_000);
        assert_eq!(frame_in(&slot, 1_000, 3_000, 50.0), 1_000);
        assert_eq!(frame_in(&slot, 1_000, 3_000, 999.0), 2_999);
        assert_eq!(x_of(&slot, 1_000, 3_000, 2_000), 200.0);
    }
}
