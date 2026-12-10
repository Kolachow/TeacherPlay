//! Linijka czasu nad widmem: odstęp kresek dobrany do przybliżenia i opisy „0:05”.
//! Czysta logika (bez egui).

/// Możliwe odstępy opisanych kresek w sekundach.
const STEPS: [f64; 17] = [
    0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0,
    3600.0, 7200.0,
];

/// Kreski linijki w widocznym zakresie `[start, end]` (sekundy czasu źródła).
#[derive(Clone, Debug, PartialEq)]
pub struct RulerTicks {
    /// Odstęp opisanych kresek (s).
    pub step: f64,
    /// Opisane kreski (s), rosnąco.
    pub major: Vec<f64>,
    /// Krótkie kreski między opisanymi (s).
    pub minor: Vec<f64>,
}

/// Najmniejszy odstęp z [`STEPS`], przy którym opisane kreski są co najmniej `min_px`
/// pikseli od siebie; między nimi 4 krótkie kreski (albo 1, gdy brak miejsca).
pub fn ruler_ticks(start: f64, end: f64, width_px: f32, min_px: f32) -> RulerTicks {
    let span = (end - start).max(1e-6);
    let px_per_sec = f64::from(width_px.max(1.0)) / span;
    let step = STEPS
        .iter()
        .copied()
        .find(|s| s * px_per_sec >= f64::from(min_px))
        .unwrap_or(*STEPS.last().expect("niepusta tabela"));
    let minor_div = if step * px_per_sec >= 5.0 * 8.0 { 5 } else { 2 };
    let first = (start / step).ceil() as i64;
    let last = (end / step).floor() as i64;
    let major: Vec<f64> = (first..=last).map(|k| k as f64 * step).collect();
    let mstep = step / f64::from(minor_div);
    let mfirst = (start / mstep).ceil() as i64;
    let mlast = (end / mstep).floor() as i64;
    let minor = (mfirst..=mlast)
        .filter(|k| k % i64::from(minor_div) != 0)
        .map(|k| k as f64 * mstep)
        .collect();
    RulerTicks { step, major, minor }
}

/// Opis kreski: „m:ss” (z godzinami „h:mm:ss”), przy odstępie poniżej 1 s z dziesiątymi
/// („0:05,5” – separator z języka).
pub fn format_ruler(secs: f64, step: f64, decimal: char) -> String {
    let tenths = (secs.max(0.0) * 10.0).round() as u64;
    let whole = tenths / 10;
    let (h, m, s) = (whole / 3600, (whole / 60) % 60, whole % 60);
    let mut out = if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    };
    if step < 1.0 {
        out.push(decimal);
        out.push_str(&(tenths % 10).to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odstep_zalezy_od_przyblizenia() {
        // 60 s na 1200 px = 20 px/s → kreski co 5 s (100 px) przy minimum 60 px.
        let t = ruler_ticks(0.0, 60.0, 1200.0, 60.0);
        assert_eq!(t.step, 5.0);
        assert_eq!(t.major.first(), Some(&0.0));
        assert_eq!(t.major.last(), Some(&60.0));
        assert_eq!(t.major.len(), 13);
        assert_eq!(t.minor.len(), 12 * 4);
        // Przybliżenie: 2 s na 1200 px (600 px/s), minimum 64 px → co 0,2 s.
        let z = ruler_ticks(10.0, 12.0, 1200.0, 64.0);
        assert!((z.step - 0.2).abs() < 1e-9);
        assert!(z.major.iter().all(|&s| (10.0..=12.0).contains(&s)));
        // Godzinne nagranie w małym oknie – największy odstęp, bez paniki.
        let h = ruler_ticks(0.0, 4.0 * 3600.0, 300.0, 60.0);
        assert!(h.step >= 3600.0);
    }

    #[test]
    fn opisy() {
        assert_eq!(format_ruler(65.0, 5.0, ','), "1:05");
        assert_eq!(format_ruler(5.5, 0.5, ','), "0:05,5");
        assert_eq!(format_ruler(5.5, 0.5, '.'), "0:05.5");
        assert_eq!(format_ruler(3725.0, 60.0, ','), "1:02:05");
        assert_eq!(format_ruler(0.0, 1.0, ','), "0:00");
    }
}
