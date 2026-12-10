//! Widoczny zakres widma: mapowanie czas (ramki źródła) ↔ piksel, zoom i przewijanie.
//!
//! Czysta logika bez egui – testowana bez okna. Zakres trzymany w `f64`, żeby płynne
//! przewijanie i zoom nie gubiły ułamków ramek.

/// Najmniejszy widoczny zakres (największe przybliżenie), w sekundach.
pub const MIN_VISIBLE_SECS: f64 = 0.5;

/// Widoczny fragment nagrania `[start, start + visible)` w ramkach źródła.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeView {
    total: u64,
    sample_rate: u32,
    start: f64,
    visible: f64,
}

impl TimeView {
    /// Widok całego nagrania.
    pub fn new(total_frames: u64, sample_rate: u32) -> Self {
        let mut v = Self {
            total: total_frames,
            sample_rate: sample_rate.max(1),
            start: 0.0,
            visible: 0.0,
        };
        v.show_all();
        v
    }

    /// Widok z zapisanego stanu sesji (`WaveformView { start_ms, visible_ms }`, 0 = całość).
    pub fn from_ms(total_frames: u64, sample_rate: u32, start_ms: u64, visible_ms: u64) -> Self {
        let mut v = Self::new(total_frames, sample_rate);
        if visible_ms > 0 {
            let sr = f64::from(v.sample_rate);
            v.set_range(
                start_ms as f64 * sr / 1000.0,
                visible_ms as f64 * sr / 1000.0,
            );
        }
        v
    }

    /// Stan do zapisu w sesji: `(start_ms, visible_ms)`, `visible_ms = 0` gdy widać całość.
    pub fn to_ms(&self) -> (u64, u64) {
        if self.is_full() {
            return (0, 0);
        }
        let sr = f64::from(self.sample_rate);
        (
            (self.start * 1000.0 / sr).round() as u64,
            (self.visible * 1000.0 / sr).round().max(1.0) as u64,
        )
    }

    pub fn total_frames(&self) -> u64 {
        self.total
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn start(&self) -> f64 {
        self.start
    }

    pub fn end(&self) -> f64 {
        self.start + self.visible
    }

    pub fn visible(&self) -> f64 {
        self.visible
    }

    /// Długość widocznego zakresu w sekundach.
    pub fn visible_secs(&self) -> f64 {
        self.visible / f64::from(self.sample_rate)
    }

    /// Najmniejszy dozwolony zakres (ramki).
    pub fn min_visible(&self) -> f64 {
        (MIN_VISIBLE_SECS * f64::from(self.sample_rate))
            .min(self.total as f64)
            .max(1.0)
    }

    fn max_visible(&self) -> f64 {
        (self.total as f64).max(1.0)
    }

    /// Widać całe nagranie.
    pub fn is_full(&self) -> bool {
        self.visible >= self.max_visible() - 0.5
    }

    /// Ile ramek przypada na jeden piksel przy szerokości `width`.
    pub fn frames_per_px(&self, width: f32) -> f64 {
        self.visible / f64::from(width.max(1.0))
    }

    /// Położenie ramki na osi X (może wyjść poza `[left, left + width]`).
    pub fn frame_to_x(&self, frame: f64, left: f32, width: f32) -> f32 {
        left + ((frame - self.start) / self.visible * f64::from(width)) as f32
    }

    /// Ramka pod pikselem `x` (z ułamkiem, bez przycinania).
    pub fn x_to_frame_f(&self, x: f32, left: f32, width: f32) -> f64 {
        self.start + (f64::from(x) - f64::from(left)) / f64::from(width.max(1.0)) * self.visible
    }

    /// Ramka pod pikselem `x`, przycięta do `[0, total]`.
    pub fn x_to_frame(&self, x: f32, left: f32, width: f32) -> u64 {
        let f = self.x_to_frame_f(x, left, width).round();
        f.clamp(0.0, self.total as f64) as u64
    }

    /// Ustawia zakres (z przycięciem do nagrania i limitów zoomu).
    pub fn set_range(&mut self, start: f64, visible: f64) {
        let visible = if visible.is_finite() {
            visible
        } else {
            self.max_visible()
        };
        self.visible = visible.clamp(self.min_visible(), self.max_visible());
        let max_start = (self.total as f64 - self.visible).max(0.0);
        self.start = if start.is_finite() {
            start.clamp(0.0, max_start)
        } else {
            0.0
        };
    }

    /// Pokazuje całe nagranie.
    pub fn show_all(&mut self) {
        let all = self.max_visible();
        self.set_range(0.0, all);
    }

    /// Zoom o `factor` (> 1 przybliża) z zachowaniem ramki pod `anchor` (0 = lewa
    /// krawędź, 1 = prawa). Zwraca, czy widok się zmienił.
    pub fn zoom(&mut self, factor: f64, anchor: f64) -> bool {
        if !(factor.is_finite() && factor > 0.0) {
            return false;
        }
        let anchor = anchor.clamp(0.0, 1.0);
        let anchor_frame = self.start + anchor * self.visible;
        let new_visible = (self.visible / factor).clamp(self.min_visible(), self.max_visible());
        let before = *self;
        self.set_range(anchor_frame - anchor * new_visible, new_visible);
        *self != before
    }

    /// Zoom wokół piksela `x` obszaru `[left, left + width]`.
    pub fn zoom_at_x(&mut self, factor: f64, x: f32, left: f32, width: f32) -> bool {
        let anchor = (f64::from(x) - f64::from(left)) / f64::from(width.max(1.0));
        self.zoom(factor, anchor)
    }

    /// Przewija o `dx` pikseli (dodatnie = treść w prawo, czyli wcześniejszy czas).
    pub fn scroll_px(&mut self, dx: f32, width: f32) -> bool {
        let before = *self;
        let d = -f64::from(dx) * self.frames_per_px(width);
        self.set_range(self.start + d, self.visible);
        *self != before
    }

    /// Przewija tak, żeby ramka była widoczna. Gdy wychodzi poza widok, przeskakuje o
    /// stronę: ramka ląduje `lead` (ułamek szerokości) od lewej krawędzi.
    pub fn ensure_visible(&mut self, frame: u64, lead: f64) -> bool {
        let f = frame as f64;
        if f >= self.start && f < self.end() {
            return false;
        }
        let before = *self;
        self.set_range(f - lead.clamp(0.0, 1.0) * self.visible, self.visible);
        *self != before
    }

    /// Ustawia ramkę na środku widoku (bez zmiany zoomu).
    pub fn center_on(&mut self, frame: u64) -> bool {
        let before = *self;
        self.set_range(frame as f64 - self.visible / 2.0, self.visible);
        *self != before
    }

    /// Uchwyt poziomego suwaka przewijania na torze `[left, left + width]`: `(x0, x1)`.
    /// Szerokość proporcjonalna do widocznej części, nie mniejsza niż `min_px`.
    pub fn thumb(&self, left: f32, width: f32, min_px: f32) -> (f32, f32) {
        let width = width.max(1.0);
        let total = self.max_visible();
        let w = ((self.visible / total) as f32 * width)
            .max(min_px.min(width))
            .min(width);
        let max_start = (total - self.visible).max(0.0);
        let frac = if max_start > 0.0 {
            (self.start / max_start) as f32
        } else {
            0.0
        };
        let x0 = left + (width - w) * frac.clamp(0.0, 1.0);
        (x0, x0 + w)
    }

    /// Przewija tak, żeby lewy brzeg uchwytu suwaka był w `x0` (przeciąganie uchwytu,
    /// klik na torze). Zwraca, czy widok się zmienił.
    pub fn scroll_to_thumb(&mut self, x0: f32, left: f32, width: f32, min_px: f32) -> bool {
        let (a, b) = self.thumb(left, width, min_px);
        let free = (width.max(1.0) - (b - a)).max(0.0);
        let max_start = (self.max_visible() - self.visible).max(0.0);
        let frac = if free > 0.0 {
            f64::from(((x0 - left) / free).clamp(0.0, 1.0))
        } else {
            0.0
        };
        let before = *self;
        self.set_range(frac * max_start, self.visible);
        *self != before
    }

    /// Zakres ramek do `PeakCache::query`: `(start, end)` w całych ramkach.
    pub fn query_range(&self) -> (u64, u64) {
        let s = self.start.floor().max(0.0) as u64;
        let e = self.end().ceil().max(s as f64 + 1.0) as u64;
        (s, e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 1000; // 1 ramka = 1 ms, łatwe liczby

    #[test]
    fn caly_widok_i_mapowanie() {
        let v = TimeView::new(10_000, SR);
        assert!(v.is_full());
        assert_eq!(v.frame_to_x(0.0, 100.0, 1000.0), 100.0);
        assert_eq!(v.frame_to_x(5_000.0, 100.0, 1000.0), 600.0);
        assert_eq!(v.x_to_frame(600.0, 100.0, 1000.0), 5_000);
        // Poza obszarem – przycięte do nagrania.
        assert_eq!(v.x_to_frame(0.0, 100.0, 1000.0), 0);
        assert_eq!(v.x_to_frame(5000.0, 100.0, 1000.0), 10_000);
        assert_eq!(v.to_ms(), (0, 0));
    }

    #[test]
    fn zoom_zachowuje_ramke_pod_kursorem() {
        let mut v = TimeView::new(10_000, SR);
        let x = 300.0;
        let before = v.x_to_frame_f(x, 0.0, 1000.0);
        assert!(v.zoom_at_x(4.0, x, 0.0, 1000.0));
        assert!((v.visible() - 2_500.0).abs() < 1e-9);
        let after = v.x_to_frame_f(x, 0.0, 1000.0);
        assert!((before - after).abs() < 1e-6, "{before} vs {after}");
        // Oddalenie wraca do całości.
        v.zoom_at_x(0.25, x, 0.0, 1000.0);
        assert!(v.is_full());
        assert_eq!(v.start(), 0.0);
    }

    #[test]
    fn limity_zoomu() {
        let mut v = TimeView::new(10_000, SR);
        v.zoom(1e9, 0.5);
        assert!((v.visible() - 500.0).abs() < 1e-9, "min 0,5 s");
        assert!(!v.zoom(1e9, 0.5), "dalej się nie da");
        v.zoom(1e-9, 0.5);
        assert!(v.is_full());
        assert!(!v.zoom(f64::NAN, 0.5));
        assert!(!v.zoom(0.0, 0.5));
        // Nagranie krótsze niż minimalny zakres.
        let mut short = TimeView::new(200, SR);
        short.zoom(10.0, 0.5);
        assert_eq!(short.visible(), 200.0);
    }

    #[test]
    fn zoom_przy_krawedzi_nie_wychodzi_poza_nagranie() {
        let mut v = TimeView::new(10_000, SR);
        v.zoom(2.0, 1.0);
        assert_eq!(v.end(), 10_000.0);
        v.zoom(2.0, 0.0);
        assert_eq!(v.start(), 5_000.0, "kotwica przy lewej krawędzi");
    }

    #[test]
    fn przewijanie_w_pikselach() {
        let mut v = TimeView::new(10_000, SR);
        v.set_range(2_000.0, 1_000.0);
        // 1000 px = 1000 ramek → 1 ramka/px. Treść w lewo (dx < 0) = późniejszy czas.
        assert!(v.scroll_px(-100.0, 1000.0));
        assert_eq!(v.start(), 2_100.0);
        v.scroll_px(1e6, 1000.0);
        assert_eq!(v.start(), 0.0);
        v.scroll_px(-1e6, 1000.0);
        assert_eq!(v.end(), 10_000.0);
        assert!(!v.scroll_px(-10.0, 1000.0), "na końcu bez zmian");
    }

    #[test]
    fn sledzenie_kursora_przeskakuje_o_strone() {
        let mut v = TimeView::new(10_000, SR);
        v.set_range(0.0, 1_000.0);
        assert!(!v.ensure_visible(999, 0.1));
        assert!(v.ensure_visible(1_000, 0.1));
        assert_eq!(v.start(), 900.0);
        assert!(v.ensure_visible(9_990, 0.1));
        assert_eq!(v.end(), 10_000.0, "przycięte do końca");
        assert!(v.ensure_visible(0, 0.1));
        assert_eq!(v.start(), 0.0);
        v.center_on(5_000);
        assert_eq!(v.start(), 4_500.0);
    }

    /// Suwak pod widmem: uchwyt proporcjonalny do widocznej części, przeciąganie
    /// uchwytu przewija od początku do końca nagrania, minimalna szerokość uchwytu.
    #[test]
    fn suwak_przewijania() {
        let mut v = TimeView::new(10_000, SR);
        assert_eq!(
            v.thumb(0.0, 1000.0, 20.0),
            (0.0, 1000.0),
            "całość = pełny tor"
        );
        v.set_range(2_500.0, 2_500.0);
        let (a, b) = v.thumb(0.0, 1000.0, 20.0);
        assert!((b - a - 250.0).abs() < 1e-3, "¼ nagrania = ¼ toru");
        assert!((a - 250.0).abs() < 1e-3, "start 2 500 z 7 500 możliwych");
        // Przeciągnięcie uchwytu na koniec i na początek toru.
        assert!(v.scroll_to_thumb(750.0, 0.0, 1000.0, 20.0));
        assert_eq!(v.end(), 10_000.0);
        assert!(v.scroll_to_thumb(-50.0, 0.0, 1000.0, 20.0));
        assert_eq!(v.start(), 0.0);
        assert!(!v.scroll_to_thumb(-10.0, 0.0, 1000.0, 20.0), "bez zmian");
        // Bardzo duże przybliżenie na wąskim torze: uchwyt nie węższy niż 20 px.
        v.set_range(0.0, 500.0);
        assert_eq!(v.thumb(100.0, 200.0, 20.0), (100.0, 120.0));
        v.scroll_to_thumb(280.0, 100.0, 200.0, 20.0);
        assert_eq!(v.end(), 10_000.0);
        assert_eq!(v.thumb(100.0, 200.0, 20.0), (280.0, 300.0));
        let (a, b) = v.thumb(100.0, 1000.0, 20.0);
        // Zmiana zoomu nie zmienia proporcji: uchwyt rośnie przy oddalaniu.
        v.zoom(0.5, 0.5);
        let (a2, b2) = v.thumb(100.0, 1000.0, 20.0);
        assert!(b2 - a2 > b - a);
    }

    #[test]
    fn zapis_i_odczyt_z_sesji() {
        let sr = 44_100;
        let total = 60 * sr as u64;
        let mut v = TimeView::new(total, sr);
        v.set_range(10.0 * f64::from(sr), 5.0 * f64::from(sr));
        assert_eq!(v.to_ms(), (10_000, 5_000));
        let r = TimeView::from_ms(total, sr, 10_000, 5_000);
        assert!((r.start() - v.start()).abs() < 1.0);
        assert!((r.visible() - v.visible()).abs() < 1.0);
        // Zapis poza nagraniem (krótszy plik) – przycięty.
        let r = TimeView::from_ms(total, sr, 59_000, 5_000);
        assert_eq!(r.end(), total as f64);
        assert!(TimeView::from_ms(total, sr, 0, 0).is_full());
    }

    #[test]
    fn puste_nagranie_nie_dzieli_przez_zero() {
        let v = TimeView::new(0, 0);
        assert!(v.visible() >= 1.0);
        assert_eq!(v.x_to_frame(500.0, 0.0, 1000.0), 0);
        let (s, e) = v.query_range();
        assert!(e > s);
    }
}
