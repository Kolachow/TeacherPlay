//! Etykiety długości pod widmem: format liczb, rozmieszczenie, trafianie kliknięciem
//! i odczyt wpisanej długości pauzy. Czysta logika (typy geometrii z `emath`).

use eframe::egui::{pos2, Pos2, Rect};

/// Najdłuższa pauza, jaką można wpisać (10 min).
pub const MAX_PAUSE_MS: u32 = 600_000;

/// Długość do pokazania: liczba sekund (UI dokłada jednostkę kluczem Fluent `wf-seconds`)
/// albo zapis zegarowy `m:ss` / `h:mm:ss` (bez jednostki).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DurationText {
    Seconds(String),
    Clock(String),
}

/// Format długości pod widmem: poniżej minuty sekundy z jedną cyfrą po przecinku
/// (`4,2`), od minuty `m:ss`, od godziny `h:mm:ss`.
pub fn format_duration(ms: u64, decimal_sep: char) -> DurationText {
    let tenths = (ms + 50) / 100;
    if tenths < 600 {
        return DurationText::Seconds(format!("{}{}{}", tenths / 10, decimal_sep, tenths % 10));
    }
    let secs = (ms + 500) / 1000;
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        DurationText::Clock(format!("{h}:{m:02}:{s:02}"))
    } else {
        DurationText::Clock(format!("{m}:{s:02}"))
    }
}

/// Wartość startowa pola edycji długości pauzy: sekundy, do 2 miejsc po przecinku,
/// bez zbędnych zer (`2,5`, `1,23`, `3`).
pub fn format_edit_value(ms: u64, decimal_sep: char) -> String {
    let hundredths = (ms + 5) / 10;
    let whole = hundredths / 100;
    let frac = hundredths % 100;
    if frac == 0 {
        whole.to_string()
    } else if frac.is_multiple_of(10) {
        format!("{whole}{decimal_sep}{}", frac / 10)
    } else {
        format!("{whole}{decimal_sep}{frac:02}")
    }
}

/// Błąd odczytu wpisanej długości.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    Invalid,
    TooLong,
}

/// Odczytuje długość wpisaną przez użytkownika, w ms.
///
/// Przyjmuje sekundy z przecinkiem lub kropką (`2,5`, `2.5`, `2,5 s`, `2,5s`) oraz zapis
/// `m:ss` (`1:05`, `1:05,5`). Wartości ujemne i dłuższe niż [`MAX_PAUSE_MS`] są błędem.
pub fn parse_duration_input(input: &str) -> Result<u32, ParseError> {
    let s = input.trim().to_lowercase();
    let s = s
        .strip_suffix("sek")
        .or_else(|| s.strip_suffix("sec"))
        .or_else(|| s.strip_suffix('s'))
        .unwrap_or(&s)
        .trim()
        .replace(',', ".");
    if s.is_empty() {
        return Err(ParseError::Empty);
    }
    let (minutes, seconds) = match s.split_once(':') {
        Some((m, sec)) => {
            let m: u64 = m.trim().parse().map_err(|_| ParseError::Invalid)?;
            (m, sec.trim())
        }
        None => (0, s.as_str()),
    };
    if seconds.is_empty()
        || seconds.starts_with('+')
        || seconds.starts_with('-')
        || !seconds.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return Err(ParseError::Invalid);
    }
    let secs: f64 = seconds.parse().map_err(|_| ParseError::Invalid)?;
    if !secs.is_finite() || (minutes > 0 && secs >= 60.0) {
        return Err(ParseError::Invalid);
    }
    let ms = (minutes as f64 * 60_000.0 + secs * 1000.0).round();
    if ms > f64::from(MAX_PAUSE_MS) {
        return Err(ParseError::TooLong);
    }
    Ok(ms as u32)
}

/// Wejście rozmieszczania: odcinek w pikselach (już przycięty do widoku) i szerokość tekstu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelRequest {
    /// Indeks odcinka.
    pub index: usize,
    /// Widoczna część odcinka w pikselach.
    pub x0: f32,
    pub x1: f32,
    /// Szerokość tekstu długości.
    pub text_width: f32,
    /// Pauza – etykieta ma przycisk „×”.
    pub with_skip: bool,
    /// Etykieta pauzy: ma pierwszeństwo i może wyjść poza swój odcinek (makieta A – każda
    /// pauza ma pigułkę z długością, także węższa od tekstu).
    pub pause: bool,
}

/// Wymiary elementów etykiety.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelMetrics {
    /// Wiersz etykiet: góra i wysokość.
    pub top: f32,
    pub height: f32,
    /// Bok kwadratowego przycisku „×”.
    pub skip_size: f32,
    /// Odstęp tekst – „×”.
    pub gap: f32,
    /// Minimalny margines od granic odcinka (i połowa odstępu między etykietami).
    pub padding: f32,
    /// Granice wiersza etykiet (etykieta pauzy nie wychodzi poza widok).
    pub left: f32,
    pub right: f32,
}

/// Rozmieszczona etykieta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelSlot {
    pub index: usize,
    /// Obszar tekstu długości (klik = edycja pauzy).
    pub text: Rect,
    /// Przycisk „×” (tylko pauzy).
    pub skip: Option<Rect>,
}

/// Rozmieszcza etykiety bez nachodzenia na siebie (odstęp `2 × padding`):
/// 1. etykiety pauz (pierwszeństwo – to przyciski edycji i „×”) na środku pauzy, także gdy
///    pauza jest węższa od etykiety (wtedy wychodzi na sąsiednie części, ale nie poza
///    wiersz); etykieta, która nachodziłaby na wcześniejszą etykietę pauzy, jest pomijana;
/// 2. etykiety części – tylko gdy mieszczą się w swoim odcinku i nie nachodzą na
///    etykiety pauz.
///
/// Wynik w kolejności żądań (podciąg).
pub fn layout_labels(requests: &[LabelRequest], m: &LabelMetrics) -> Vec<LabelSlot> {
    let spacing = 2.0 * m.padding;
    // (od, do, indeks żądania) – zajęte odcinki wiersza.
    let mut placed: Vec<(f32, f32, usize)> = Vec::with_capacity(requests.len());
    let free = |placed: &[(f32, f32, usize)], a: f32, b: f32| {
        placed
            .iter()
            .all(|&(p0, p1, _)| b + spacing <= p0 || a >= p1 + spacing)
    };
    let total = |r: &LabelRequest| {
        r.text_width
            + if r.with_skip {
                m.gap + m.skip_size
            } else {
                0.0
            }
    };
    let valid = |r: &LabelRequest| r.text_width > 0.0 && r.x0.is_finite() && r.x1.is_finite();
    let (lo, hi) = (m.left + m.padding, m.right - m.padding);
    for (k, r) in requests.iter().enumerate() {
        if !r.pause || !valid(r) {
            continue;
        }
        let w = total(r);
        if hi - lo < w {
            continue;
        }
        let x = ((r.x0 + r.x1) / 2.0 - w / 2.0).round().min(hi - w).max(lo);
        if free(&placed, x, x + w) {
            placed.push((x, x + w, k));
        }
    }
    for (k, r) in requests.iter().enumerate() {
        if r.pause || !valid(r) {
            continue;
        }
        let w = total(r);
        if r.x1 - r.x0 - 2.0 * m.padding < w {
            continue;
        }
        let x = ((r.x0 + r.x1) / 2.0 - w / 2.0).round();
        if free(&placed, x, x + w) {
            placed.push((x, x + w, k));
        }
    }
    placed.sort_by_key(|p| p.2);
    placed
        .into_iter()
        .map(|(x, _, k)| {
            let r = &requests[k];
            let text = Rect::from_min_max(pos2(x, m.top), pos2(x + r.text_width, m.top + m.height));
            let skip = r.with_skip.then(|| {
                let sx = text.max.x + m.gap;
                let sy = m.top + ((m.height - m.skip_size) / 2.0).max(0.0);
                Rect::from_min_size(pos2(sx, sy), eframe::egui::vec2(m.skip_size, m.skip_size))
            });
            LabelSlot {
                index: r.index,
                text,
                skip,
            }
        })
        .collect()
}

/// Obrys „pigułki” etykiety pauzy: tekst **i** przycisk „×” (cała etykieta), z marginesem
/// `pad` w poziomie i 1 pt w pionie.
pub fn pill_rect(slot: &LabelSlot, pad: f32) -> Rect {
    let r = slot.skip.map_or(slot.text, |s| slot.text.union(s));
    r.expand2(eframe::egui::vec2(pad, 1.0))
}

/// Część etykiety pod wskaźnikiem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelPart {
    /// Liczba (klik = edycja długości pauzy).
    Length,
    /// Przycisk „×”.
    Skip,
}

/// Wynik trafienia w wiersz etykiet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabelHit {
    /// Indeks odcinka.
    pub index: usize,
    pub part: LabelPart,
}

/// Co jest pod punktem `p`. Przycisk „×” ma pole trafienia powiększone o `slop` pikseli
/// (mały cel), ale nie wchodzi na tekst sąsiedniej etykiety.
pub fn hit_test_labels(slots: &[LabelSlot], p: Pos2, slop: f32) -> Option<LabelHit> {
    // Najpierw dokładne trafienia, potem „×” z marginesem.
    for s in slots {
        if s.text.contains(p) {
            return Some(LabelHit {
                index: s.index,
                part: LabelPart::Length,
            });
        }
        if s.skip.is_some_and(|r| r.contains(p)) {
            return Some(LabelHit {
                index: s.index,
                part: LabelPart::Skip,
            });
        }
    }
    slots.iter().find_map(|s| {
        s.skip
            .filter(|r| r.expand(slop).contains(p))
            .map(|_| LabelHit {
                index: s.index,
                part: LabelPart::Skip,
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_dlugosci() {
        let s = |ms| format_duration(ms, ',');
        assert_eq!(s(4_200), DurationText::Seconds("4,2".into()));
        assert_eq!(s(4_249), DurationText::Seconds("4,2".into()));
        assert_eq!(s(4_250), DurationText::Seconds("4,3".into()));
        assert_eq!(s(0), DurationText::Seconds("0,0".into()));
        assert_eq!(s(40), DurationText::Seconds("0,0".into()));
        assert_eq!(s(59_940), DurationText::Seconds("59,9".into()));
        // 59,96 s zaokrągla się do 60,0 → zapis zegarowy.
        assert_eq!(s(59_960), DurationText::Clock("1:00".into()));
        assert_eq!(s(65_400), DurationText::Clock("1:05".into()));
        assert_eq!(s(3_599_400), DurationText::Clock("59:59".into()));
        assert_eq!(s(3_600_000), DurationText::Clock("1:00:00".into()));
        assert_eq!(
            format_duration(4_200, '.'),
            DurationText::Seconds("4.2".into())
        );
    }

    #[test]
    fn wartosc_startowa_edycji() {
        assert_eq!(format_edit_value(2_500, ','), "2,5");
        assert_eq!(format_edit_value(1_234, ','), "1,23");
        assert_eq!(format_edit_value(3_000, ','), "3");
        assert_eq!(format_edit_value(1_205, '.'), "1.21");
        assert_eq!(format_edit_value(0, ','), "0");
        assert_eq!(format_edit_value(50, ','), "0,05");
    }

    #[test]
    fn odczyt_wpisanej_dlugosci() {
        assert_eq!(parse_duration_input("2,5"), Ok(2_500));
        assert_eq!(parse_duration_input(" 2.5 "), Ok(2_500));
        assert_eq!(parse_duration_input("2,5 s"), Ok(2_500));
        assert_eq!(parse_duration_input("2,5s"), Ok(2_500));
        assert_eq!(parse_duration_input("3 sek"), Ok(3_000));
        assert_eq!(parse_duration_input("0"), Ok(0));
        assert_eq!(parse_duration_input(",5"), Ok(500));
        assert_eq!(parse_duration_input("1:05"), Ok(65_000));
        assert_eq!(parse_duration_input("1:05,5"), Ok(65_500));
        assert_eq!(parse_duration_input("0,0004"), Ok(0));
        assert_eq!(parse_duration_input("600"), Ok(600_000));
        assert_eq!(parse_duration_input("600,1"), Err(ParseError::TooLong));
        assert_eq!(parse_duration_input("10:01"), Err(ParseError::TooLong));
        assert_eq!(parse_duration_input(""), Err(ParseError::Empty));
        assert_eq!(parse_duration_input("  s"), Err(ParseError::Empty));
        assert_eq!(parse_duration_input("-1"), Err(ParseError::Invalid));
        assert_eq!(parse_duration_input("abc"), Err(ParseError::Invalid));
        assert_eq!(parse_duration_input("1e3"), Err(ParseError::Invalid));
        assert_eq!(parse_duration_input("inf"), Err(ParseError::Invalid));
        assert_eq!(parse_duration_input("1,2,3"), Err(ParseError::Invalid));
        assert_eq!(parse_duration_input("1:75"), Err(ParseError::Invalid));
        assert_eq!(parse_duration_input("1:"), Err(ParseError::Invalid));
    }

    fn metrics() -> LabelMetrics {
        LabelMetrics {
            top: 100.0,
            height: 18.0,
            skip_size: 12.0,
            gap: 4.0,
            padding: 2.0,
            left: 0.0,
            right: 1000.0,
        }
    }

    #[test]
    fn rozmieszczenie_etykiet() {
        let reqs = [
            // Szeroki fragment z dźwiękiem: etykieta na środku.
            LabelRequest {
                index: 0,
                x0: 0.0,
                x1: 200.0,
                text_width: 30.0,
                with_skip: false,
                pause: false,
            },
            // Pauza mieszcząca tekst i „×”: 30 + 4 + 12 = 46 ≤ 50 − 4.
            LabelRequest {
                index: 1,
                x0: 200.0,
                x1: 250.0,
                text_width: 30.0,
                with_skip: true,
                pause: true,
            },
            // Za wąska pauza tuż obok poprzedniej: etykieta nachodziłaby – pominięta.
            LabelRequest {
                index: 2,
                x0: 250.0,
                x1: 290.0,
                text_width: 30.0,
                with_skip: true,
                pause: true,
            },
        ];
        let slots = layout_labels(&reqs, &metrics());
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].index, 0);
        assert_eq!(slots[0].text.center().x, 100.0);
        assert!(slots[0].skip.is_none());
        let p = slots[1];
        assert_eq!(p.index, 1);
        let skip = p.skip.unwrap();
        assert!(p.text.min.x >= 202.0 && skip.max.x <= 248.0, "{p:?}");
        assert_eq!(skip.min.x, p.text.max.x + 4.0);
        assert_eq!(skip.height(), 12.0);
        // Etykiety nie nachodzą na siebie.
        assert!(slots[0].text.max.x <= p.text.min.x);
    }

    /// Punkt 7 (Faza 9): pauza węższa od swojej etykiety też ma etykietę (wychodzi na
    /// sąsiednie części, jak na makiecie A); etykieta części, na którą by nachodziła,
    /// ustępuje; etykieta przy brzegu nie wychodzi poza wiersz.
    #[test]
    fn waska_pauza_ma_etykiete() {
        let sound = |index, x0, x1| LabelRequest {
            index,
            x0,
            x1,
            text_width: 30.0,
            with_skip: false,
            pause: false,
        };
        let pause = |index, x0, x1| LabelRequest {
            index,
            x0,
            x1,
            text_width: 30.0,
            with_skip: true,
            pause: true,
        };
        let reqs = [
            sound(0, 0.0, 200.0),
            pause(1, 200.0, 230.0), // 30 pt < 30 + 4 + 12
            sound(2, 230.0, 270.0), // krótka część tuż za pauzą
            pause(3, 270.0, 300.0),
            sound(4, 300.0, 700.0),
            pause(5, 995.0, 1000.0), // przy prawym brzegu
        ];
        let slots = layout_labels(&reqs, &metrics());
        let idx: Vec<usize> = slots.iter().map(|s| s.index).collect();
        // Obie wąskie pauzy mają etykiety, część 2 (między nimi) ustąpiła.
        assert_eq!(idx, vec![0, 1, 3, 4, 5]);
        for w in slots.windows(2) {
            let end = w[0].skip.map_or(w[0].text.max.x, |s| s.max.x);
            assert!(end + 4.0 <= w[1].text.min.x, "{w:?}");
        }
        let p1 = slots[1];
        assert_eq!(
            ((p1.text.min.x + p1.skip.unwrap().max.x) / 2.0).round(),
            215.0
        );
        let last = slots[4];
        assert!(last.skip.unwrap().max.x <= 998.0 && last.text.min.x >= 2.0);
        // Wiersz węższy niż etykieta – bez etykiety (i bez paniki).
        let tiny = LabelMetrics {
            right: 20.0,
            ..metrics()
        };
        assert!(layout_labels(&[pause(0, 0.0, 10.0)], &tiny).is_empty());
    }

    #[test]
    fn pigulka_obejmuje_tekst_i_krzyzyk() {
        let reqs = [LabelRequest {
            index: 0,
            x0: 0.0,
            x1: 100.0,
            text_width: 30.0,
            with_skip: true,
            pause: true,
        }];
        let slot = layout_labels(&reqs, &metrics())[0];
        let pill = pill_rect(&slot, 2.5);
        let skip = slot.skip.unwrap();
        assert!(pill.contains_rect(slot.text) && pill.contains_rect(skip));
        assert_eq!(pill.max.x, skip.max.x + 2.5);
        assert_eq!(pill.min.x, slot.text.min.x - 2.5);
        // Bez „×” (układ bez edycji) – sam tekst.
        let text_only = LabelSlot { skip: None, ..slot };
        assert_eq!(pill_rect(&text_only, 2.5).max.x, slot.text.max.x + 2.5);
    }

    #[test]
    fn trafianie_w_etykiety() {
        let reqs = [
            LabelRequest {
                index: 3,
                x0: 0.0,
                x1: 100.0,
                text_width: 30.0,
                with_skip: true,
                pause: true,
            },
            LabelRequest {
                index: 4,
                x0: 100.0,
                x1: 160.0,
                text_width: 30.0,
                with_skip: false,
                pause: false,
            },
        ];
        let slots = layout_labels(&reqs, &metrics());
        let s = slots[0];
        let y = 109.0;
        let hit = |x| hit_test_labels(&slots, pos2(x, y), 3.0);
        assert_eq!(
            hit(s.text.center().x),
            Some(LabelHit {
                index: 3,
                part: LabelPart::Length
            })
        );
        let skip = s.skip.unwrap();
        assert_eq!(
            hit(skip.center().x),
            Some(LabelHit {
                index: 3,
                part: LabelPart::Skip
            })
        );
        // Tuż obok „×” (w marginesie) – nadal „×”.
        assert_eq!(hit(skip.max.x + 2.0).map(|h| h.part), Some(LabelPart::Skip));
        // Dalej – nic.
        assert_eq!(hit(skip.max.x + 6.0), None);
        // Druga etykieta (bez „×”).
        let t = slots[1].text;
        assert_eq!(hit(t.center().x).map(|h| h.index), Some(4));
        // Poza wierszem etykiet.
        assert_eq!(
            hit_test_labels(&slots, pos2(s.text.center().x, 50.0), 3.0),
            None
        );
    }
}
