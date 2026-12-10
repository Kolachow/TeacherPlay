//! Decyzje odtwarzania i opisy linii szczegółowej – czysta logika bez okna (testowana).
//!
//! - [`play_target`]: co gra PLAY (fokus linii → jej części, zaznaczenie na widmie →
//!   tylko ono, inaczej całe nagranie),
//! - [`seq_segments`]: plan z `Store::detail_sequence` → odcinki silnika,
//! - [`load_skipping_unreadable`]: wczytanie linii z pominięciem nagrań, których nie da
//!   się otworzyć (D3 z przeglądu Fazy 9),
//! - [`ranges_start`]: skąd zaczyna się odtwarzanie zaznaczenia,
//! - [`part_number`], [`summarize`], [`recording_indices`], [`default_list_name`]: opisy.

use std::path::PathBuf;

use tp_audio::{SeqSegment, SequenceError};
use tp_core::{FrameRange, SequencePlan, SequenceSegment};

use crate::waveform::{segments::segment_index_at, DisplaySegment};

/// Gdzie jest fokus (co gra PLAY, czego dotyczą Delete i F2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    /// Widmo (klik, zaznaczenie, linijka).
    #[default]
    Waveform,
    /// Linia szczegółowa (klik na linii, upuszczenie, wczytanie listy).
    Detail,
    /// Panel „Zapisane fragmenty”.
    Lists,
}

/// Co zrobi F2 (uwagi autora 1.1 pkt 5): według fokusu – na widmie opis jedynej
/// zaznaczonej części, w panelu „Zapisane fragmenty” zmiana nazwy zaznaczonej listy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum F2Target {
    DescribePart,
    RenameList,
    Nothing,
}

/// `part_selected` – na widmie zaznaczona jest dokładnie jedna część z dźwiękiem,
/// `list_selected` – w panelu list jest zaznaczona lista, `editable` – nie „Lekcja”.
pub fn f2_target(
    focus: Focus,
    part_selected: bool,
    list_selected: bool,
    editable: bool,
) -> F2Target {
    if !editable {
        return F2Target::Nothing;
    }
    match focus {
        Focus::Lists if list_selected => F2Target::RenameList,
        Focus::Waveform if part_selected => F2Target::DescribePart,
        _ => F2Target::Nothing,
    }
}

/// Co zrobi PLAY.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayTarget {
    /// Coś gra – pauza.
    Pause,
    /// Części linii szczegółowej po kolei (od znacznika Start albo od początku).
    Line,
    /// Tylko zaznaczone części i pauzy widma.
    Selection,
    /// Całe nagranie (od kursora).
    File,
}

/// PLAY: pauza, gdy gra; przy fokusie linii (albo panelu list) i linii z czym grać –
/// linia; przy zaznaczeniu na widmie – zaznaczenie; inaczej całe nagranie.
pub fn play_target(
    focus: Focus,
    playing: bool,
    line_playable: bool,
    has_selection: bool,
) -> PlayTarget {
    if playing {
        PlayTarget::Pause
    } else if focus != Focus::Waveform && line_playable {
        PlayTarget::Line
    } else if has_selection {
        PlayTarget::Selection
    } else {
        PlayTarget::File
    }
}

/// Odcinki dla `Player::load_sequence` / `set_sequence`; identyfikator = id części linii
/// (silnik po zmianie listy szuka grającego odcinka po nim).
pub fn seq_segments(plan: &SequencePlan) -> Vec<SeqSegment> {
    seq_segments_of(&plan.segments)
}

/// Jak [`seq_segments`], dla wybranych odcinków planu.
pub fn seq_segments_of(segments: &[SequenceSegment]) -> Vec<SeqSegment> {
    segments
        .iter()
        .map(|s| {
            SeqSegment::file(s.path.clone(), s.start_frame, s.end_frame, s.gap_after_ms)
                .with_id(s.item.0 as u64)
        })
        .collect()
}

/// Początek odtwarzania zaznaczenia (`Player::play_ranges_from`): bieżąca pozycja, gdy
/// leży w którymś zakresie (wznowienie), inaczej początek pierwszego zakresu.
pub fn ranges_start(ranges: &[(u64, u64)], position: u64) -> u64 {
    if ranges.iter().any(|&(a, b)| position >= a && position < b) {
        position
    } else {
        0
    }
}

/// Numer części z dźwiękiem (od 1) obejmującej środek zakresu w segmentacji nagrania;
/// `None`, gdy środek wypada w pauzie albo poza nagraniem.
pub fn part_number(segs: &[DisplaySegment], range: FrameRange) -> Option<usize> {
    let i = segment_index_at(segs, range.start + range.len() / 2)?;
    if segs[i].is_pause() {
        return None;
    }
    Some(segs[..=i].iter().filter(|s| !s.is_pause()).count())
}

/// Długość zakresu w ms.
pub fn len_ms(range: FrameRange, sample_rate: u32) -> u64 {
    (u128::from(range.len()) * 1000 / u128::from(sample_rate.max(1))) as u64
}

/// Podsumowanie linii do nagłówka.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineSummary {
    pub parts: usize,
    /// Liczba różnych nagrań.
    pub recordings: usize,
    /// Łączny czas: części i przerwy między nimi (ms).
    pub total_ms: u64,
}

/// `rows`: (nagranie, długość części ms, przerwa za częścią ms) w kolejności linii.
pub fn summarize(rows: &[(&str, u64, u32)]) -> LineSummary {
    let mut seen: Vec<&str> = Vec::new();
    let mut total = 0u64;
    for (i, &(rec, len, gap)) in rows.iter().enumerate() {
        if !seen.contains(&rec) {
            seen.push(rec);
        }
        total += len;
        if i + 1 < rows.len() {
            total += u64::from(gap);
        }
    }
    LineSummary {
        parts: rows.len(),
        recordings: seen.len(),
        total_ms: total,
    }
}

/// Indeks koloru nagrania każdej części: kolejność pierwszego pojawienia się nagrania na
/// linii (pierwsze nagranie = kolor dźwięku z motywu).
pub fn recording_indices(recordings: &[&str]) -> Vec<usize> {
    let mut seen: Vec<&str> = Vec::new();
    recordings
        .iter()
        .map(|r| match seen.iter().position(|s| s == r) {
            Some(i) => i,
            None => {
                seen.push(r);
                seen.len() - 1
            }
        })
        .collect()
}

/// Domyślna nazwa nowej listy: „<prefiks> N” (prefiks z Fluent, np. „Fragmenty”), N o 1
/// większe niż największy numer wśród nazw tej postaci.
pub fn default_list_name<'a>(prefix: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
    let n = tp_store::next_detail_list_number(existing, prefix);
    format!("{} {n}", prefix.trim())
}

/// Wynik [`load_skipping_unreadable`].
#[derive(Debug)]
pub struct SkippingLoad<T> {
    /// Wczytana sekwencja (`None` – żadnego nagrania nie dało się otworzyć).
    pub loaded: Option<T>,
    /// Odcinki, które grają (kolejność planu; indeks = segment silnika).
    pub segments: Vec<SequenceSegment>,
    /// Pliki, których nie dało się otworzyć (każdy raz, w kolejności prób).
    pub unreadable: Vec<PathBuf>,
    /// Błędy silnika do dziennika (po jednym na plik).
    pub errors: Vec<SequenceError>,
}

impl<T> SkippingLoad<T> {
    /// Ile odcinków planu pominięto, bo ich nagrania nie da się otworzyć.
    pub fn skipped(&self, plan: &[SequenceSegment]) -> usize {
        plan.len() - self.segments.len()
    }
}

/// Wczytuje linię (`load` = `Player::load_sequence` albo `SequenceLayout::build`), a gdy
/// nagranie któregoś odcinka nie daje się otworzyć (uszkodzony plik, brak kodeka WMA/M4A
/// w Windows „N”, wideo), pomija **wszystkie** odcinki tego pliku i próbuje dalej – jedno
/// złe nagranie nie blokuje całej linii. Każdy plik jest próbowany najwyżej raz.
pub fn load_skipping_unreadable<T>(
    plan: &[SequenceSegment],
    mut load: impl FnMut(&[SeqSegment]) -> Result<T, SequenceError>,
) -> SkippingLoad<T> {
    let mut kept: Vec<SequenceSegment> = plan.to_vec();
    let mut unreadable = Vec::new();
    let mut errors = Vec::new();
    while !kept.is_empty() {
        match load(&seq_segments_of(&kept)) {
            Ok(loaded) => {
                return SkippingLoad {
                    loaded: Some(loaded),
                    segments: kept,
                    unreadable,
                    errors,
                }
            }
            Err(e) => {
                let Some(bad) = kept.get(e.segment).map(|s| s.path.clone()) else {
                    // Błąd bez wskazania odcinka – nie da się ominąć.
                    errors.push(e);
                    break;
                };
                kept.retain(|s| s.path != bad);
                unreadable.push(bad);
                errors.push(e);
            }
        }
    }
    SkippingLoad {
        loaded: None,
        segments: Vec::new(),
        unreadable,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waveform::segments::display_segments;
    use std::path::PathBuf;
    use tp_core::{DetailItemId, Schedule, Segment, SegmentKind, SequenceSegment};

    #[test]
    fn f2_wedlug_fokusu() {
        use F2Target::*;
        assert_eq!(f2_target(Focus::Waveform, true, true, true), DescribePart);
        assert_eq!(f2_target(Focus::Lists, true, true, true), RenameList);
        assert_eq!(f2_target(Focus::Lists, true, false, true), Nothing);
        assert_eq!(f2_target(Focus::Waveform, false, true, true), Nothing);
        assert_eq!(f2_target(Focus::Detail, true, true, true), Nothing);
        // „Lekcja”: bez edycji.
        assert_eq!(f2_target(Focus::Waveform, true, true, false), Nothing);
    }

    /// D3: odcinki nagrania, którego nie da się otworzyć, są pomijane (wszystkie naraz),
    /// reszta linii gra; każdy plik próbowany raz.
    #[test]
    fn linia_gra_mimo_nagrania_ktorego_nie_da_sie_otworzyc() {
        let seg = |item: i64, path: &str| SequenceSegment {
            item: DetailItemId(item),
            index: item as usize,
            path: PathBuf::from(path),
            start_frame: 0,
            end_frame: 100,
            sample_rate: None,
            gap_after_ms: 0,
        };
        let plan = vec![
            seg(1, "a.wav"),
            seg(2, "zly.wma"),
            seg(3, "b.wav"),
            seg(4, "zly.wma"),
            seg(5, "wideo.m4a"),
        ];
        let mut calls = 0;
        let fake = |segs: &[SeqSegment]| {
            calls += 1;
            match segs.iter().position(|s| {
                matches!(&s.source, tp_audio::SegmentSource::File(p)
                    if p.to_string_lossy().contains("zly") || p.to_string_lossy().contains("wideo"))
            }) {
                Some(segment) => Err(SequenceError {
                    segment,
                    error: tp_audio::DecodeError::VideoNotSupported,
                }),
                None => Ok(segs.len()),
            }
        };
        let r = load_skipping_unreadable(&plan, fake);
        assert_eq!(r.loaded, Some(2));
        assert_eq!(
            r.segments.iter().map(|s| s.item.0).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(
            r.unreadable,
            vec![PathBuf::from("zly.wma"), PathBuf::from("wideo.m4a")]
        );
        assert_eq!(r.errors.len(), 2);
        assert_eq!(r.skipped(&plan), 3);
        assert_eq!(calls, 3);

        // Nic się nie otwiera – nic nie gra, bez zapętlenia.
        let r = load_skipping_unreadable(&plan[1..2], |_| -> Result<(), _> {
            Err(SequenceError {
                segment: 0,
                error: tp_audio::DecodeError::VideoNotSupported,
            })
        });
        assert!(r.loaded.is_none() && r.segments.is_empty());
        assert_eq!(r.unreadable.len(), 1);
    }

    #[test]
    fn play_przy_fokusie_linii_i_zaznaczeniu() {
        use Focus::*;
        assert_eq!(play_target(Detail, true, true, true), PlayTarget::Pause);
        assert_eq!(play_target(Detail, false, true, true), PlayTarget::Line);
        assert_eq!(play_target(Lists, false, true, false), PlayTarget::Line);
        // Linia bez części do zagrania (pusta albo same „brak nagrania”) – widmo.
        assert_eq!(
            play_target(Detail, false, false, true),
            PlayTarget::Selection
        );
        assert_eq!(play_target(Detail, false, false, false), PlayTarget::File);
        // Fokus na widmie: linia nie gra, nawet gdy ma części.
        assert_eq!(
            play_target(Waveform, false, true, true),
            PlayTarget::Selection
        );
        assert_eq!(play_target(Waveform, false, true, false), PlayTarget::File);
    }

    #[test]
    fn odcinki_silnika_z_planu() {
        let plan = SequencePlan {
            segments: vec![
                SequenceSegment {
                    item: DetailItemId(7),
                    index: 0,
                    path: PathBuf::from("a.wav"),
                    start_frame: 100,
                    end_frame: 900,
                    sample_rate: Some(48_000),
                    gap_after_ms: 600,
                },
                SequenceSegment {
                    item: DetailItemId(3),
                    index: 2,
                    path: PathBuf::from("b.wav"),
                    start_frame: 0,
                    end_frame: 50,
                    sample_rate: None,
                    gap_after_ms: 0,
                },
            ],
            skipped: Vec::new(),
        };
        let s = seq_segments(&plan);
        assert_eq!(s.len(), 2);
        // `SeqSegment` nie ma `PartialEq` – porównanie opisów.
        let same = |a: &SeqSegment, b: SeqSegment| format!("{a:?}") == format!("{b:?}");
        assert!(same(
            &s[0],
            SeqSegment::file("a.wav", 100, 900, 600).with_id(7)
        ));
        assert!(same(&s[1], SeqSegment::file("b.wav", 0, 50, 0).with_id(3)));
    }

    #[test]
    fn start_zaznaczenia() {
        let r = [(0, 4_000), (8_000, 9_500)];
        assert_eq!(ranges_start(&r, 1_000), 1_000, "wznowienie w zakresie");
        assert_eq!(
            ranges_start(&r, 5_000),
            0,
            "między zakresami – od pierwszego"
        );
        assert_eq!(
            ranges_start(&r, 9_500),
            0,
            "na końcu ostatniego – od początku"
        );
        assert_eq!(ranges_start(&[], 5), 0);
    }

    #[test]
    fn numer_czesci_i_podsumowanie() {
        let s = |kind, start, end| Segment { kind, start, end };
        let raw = vec![
            s(SegmentKind::Sound, 0, 1_000),
            s(SegmentKind::Pause, 1_000, 2_000),
            s(SegmentKind::Sound, 2_000, 5_000),
        ];
        let d = display_segments(&Schedule::from_segments(&raw, 1000, 5_000, &[]));
        assert_eq!(
            part_number(&d, FrameRange::new(2_000, 5_000).unwrap()),
            Some(2)
        );
        assert_eq!(part_number(&d, FrameRange::new(0, 1_000).unwrap()), Some(1));
        assert_eq!(
            part_number(&d, FrameRange::new(1_000, 2_000).unwrap()),
            None
        );
        assert_eq!(len_ms(FrameRange::new(0, 48_000).unwrap(), 48_000), 1_000);

        let sum = summarize(&[("a", 9_400, 600), ("b", 3_000, 600), ("a", 8_000, 600)]);
        assert_eq!(
            sum,
            LineSummary {
                parts: 3,
                recordings: 2,
                total_ms: 9_400 + 600 + 3_000 + 600 + 8_000
            }
        );
        assert_eq!(recording_indices(&["a", "b", "a", "c"]), vec![0, 1, 0, 2]);
    }

    #[test]
    fn nazwa_domyslna_listy() {
        assert_eq!(default_list_name("Fragmenty", []), "Fragmenty 1");
        assert_eq!(
            default_list_name("Fragmenty", ["Fragmenty 1", "Dialog", "Fragmenty 4"]),
            "Fragmenty 5"
        );
    }
}
