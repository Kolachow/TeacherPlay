//! Opisy części nagrania (PLAN.md §13, uwaga 5).
//!
//! Część nagrania to fragment z dźwiękiem między pauzami (odcinek segmentacji, który nie jest
//! pauzą). Opis to krótki tekst zakotwiczony w **ramce źródła**, a nie w numerze części – tak
//! jak zmiany pauz ([`crate::PauseOverride`]) – bo numery i granice części zmieniają się po
//! zmianie progu ciszy albo minimalnej ciszy.
//!
//! # Kotwica: środek części
//!
//! Nowy opis dostaje kotwicę w środku części ([`PartNote::anchor_of`], ta sama reguła co
//! kotwica zmiany pauzy). Środek jest najdalej od obu granic, więc po zmianie progu (granice
//! przesuwają się zwykle o ułamek sekundy, część kurczy się albo rośnie z obu stron) wciąż
//! leży w tej samej części. Kotwica w początku wypadłaby w pauzę już przy niewielkim
//! podniesieniu progu.
//!
//! # Który opis należy do której części ([`notes_for_parts`])
//!
//! 1. Kotwica wewnątrz części → ta część.
//! 2. Kotwica poza wszystkimi częściami (np. w pauzie, która powstała w środku dawnej części)
//!    → najbliższa część (odległość do jej najbliższej ramki); przy remisie część wcześniejsza.
//! 3. Gdy do jednej części trafi kilka opisów, widoczny jest jeden, wybrany deterministycznie:
//!    najpierw opisy z kotwicą wewnątrz części, potem ten najbliżej środka części, przy remisie
//!    ten z wcześniejszą kotwicą. Pozostałe nie znikają z danych (wrócą przy innym progu);
//!    zmiana albo usunięcie opisu części ([`plan_part_note`]) zastępuje je wszystkie.
//!
//! # Opis zakresu ([`note_for_range`])
//!
//! Dla pozycji linii szczegółowej albo bloku grupy: opis pierwszej (w kolejności nagrania)
//! części mającej wspólne ramki z zakresem, która ma opis. To jest opis części, w której
//! zaczyna się zakres, a gdy ona opisu nie ma – pierwszy opis dalej w zakresie.

use crate::detail::{FrameRange, MAX_SOURCE_FRAMES};
use crate::silence::Segment;

/// Najdłuższy opis (w znakach Unicode) po normalizacji.
pub const MAX_PART_NOTE_CHARS: usize = 200;

/// Najwięcej opisów jednej pozycji playlisty (ochrona bazy i importu).
pub const MAX_PART_NOTES: usize = 10_000;

/// Opis części: kotwica (ramka źródła nagrania) i tekst po [`normalize_part_note`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PartNote {
    pub at: u64,
    pub text: String,
}

impl PartNote {
    /// Kotwica nowego opisu części: środek zakresu.
    pub fn anchor_of(part: FrameRange) -> u64 {
        part.start + part.len() / 2
    }

    /// Czy kotwica mieści się w granicy ramek przyjmowanej przez bazę i import.
    pub fn anchor_is_valid(at: u64) -> bool {
        at < MAX_SOURCE_FRAMES
    }
}

/// Znaki sterujące kierunkiem tekstu (mogą wizualnie „odwrócić” resztę etykiety w UI).
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
}

/// Normalizuje tekst opisu: białe znaki sterujące (nowa linia, tabulator) → spacja, inne
/// znaki sterujące i sterujące kierunkiem tekstu usunięte, ciągi spacji skrócone do jednej,
/// brzegi przycięte, długość ograniczona do [`MAX_PART_NOTE_CHARS`] znaków.
/// `None`, gdy nic nie zostaje (pusty opis = usunięcie).
pub fn normalize_part_note(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len().min(MAX_PART_NOTE_CHARS * 4));
    let mut chars = 0usize;
    let mut pending_space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            pending_space = chars > 0;
            continue;
        }
        if c.is_control() || is_bidi_control(c) {
            continue;
        }
        let need = usize::from(pending_space) + 1;
        if chars + need > MAX_PART_NOTE_CHARS {
            break;
        }
        if pending_space {
            out.push(' ');
        }
        out.push(c);
        chars += need;
        pending_space = false;
    }
    (!out.is_empty()).then_some(out)
}

/// Części nagrania (odcinki z dźwiękiem) z segmentacji, w kolejności nagrania.
pub fn sound_parts(segments: &[Segment]) -> Vec<FrameRange> {
    segments
        .iter()
        .filter(|s| !s.is_pause())
        .filter_map(|s| FrameRange::new(s.start, s.end))
        .collect()
}

/// Przypisanie opisu do części: numer części, czy kotwica jest w środku, odległość od środka.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Claim {
    /// `false` = wewnątrz (sortuje się przed `true`).
    outside: bool,
    from_middle: u64,
    at: u64,
}

/// Indeksy części posortowane po początku (części się nie nakładają, więc i po końcu).
fn order(parts: &[FrameRange]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..parts.len()).collect();
    idx.sort_by_key(|&i| (parts[i].start, parts[i].end, i));
    idx
}

/// Część, do której należy kotwica (reguły 1–2 z opisu modułu).
fn owner(parts: &[FrameRange], sorted: &[usize], at: u64) -> Option<(usize, Claim)> {
    let k = sorted.partition_point(|&i| parts[i].end <= at);
    let claim = |i: usize, outside: bool| {
        let mid = PartNote::anchor_of(parts[i]);
        (
            i,
            Claim {
                outside,
                from_middle: mid.abs_diff(at),
                at,
            },
        )
    };
    if let Some(&i) = sorted.get(k) {
        if parts[i].contains(at) {
            return Some(claim(i, false));
        }
    }
    let before = k.checked_sub(1).map(|b| sorted[b]);
    let after = sorted.get(k).copied();
    let dist_before = before.map(|i| at.saturating_sub(parts[i].end.saturating_sub(1)));
    let dist_after = after.map(|i| parts[i].start.saturating_sub(at));
    match (before.zip(dist_before), after.zip(dist_after)) {
        (Some((b, db)), Some((_, da))) if db <= da => Some(claim(b, true)),
        (_, Some((a, _))) => Some(claim(a, true)),
        (Some((b, _)), None) => Some(claim(b, true)),
        (None, None) => None,
    }
}

/// Wszystkie opisy przypisane do każdej części, od widocznego (reguła 3).
fn claims<'a>(parts: &[FrameRange], notes: &'a [PartNote]) -> Vec<Vec<(Claim, &'a PartNote)>> {
    let sorted = order(parts);
    let mut out: Vec<Vec<(Claim, &PartNote)>> = vec![Vec::new(); parts.len()];
    for n in notes {
        if let Some((i, c)) = owner(parts, &sorted, n.at) {
            out[i].push((c, n));
        }
    }
    for v in &mut out {
        v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.text.cmp(&b.1.text)));
    }
    out
}

/// Opis widoczny dla każdej części (ta sama kolejność co `parts`).
///
/// `parts` – części nagrania, które się nie nakładają (kolejność dowolna, zwykle
/// [`sound_parts`]); `notes` – opisy pozycji w dowolnej kolejności. Reguły w opisie modułu.
pub fn notes_for_parts<'a>(
    parts: &[FrameRange],
    notes: &'a [PartNote],
) -> Vec<Option<&'a PartNote>> {
    claims(parts, notes)
        .into_iter()
        .map(|v| v.first().map(|(_, n)| *n))
        .collect()
}

/// Wszystkie opisy przypisane do części `index` (pierwszy = widoczny); pusto także dla
/// numeru spoza listy.
pub fn notes_of_part<'a>(
    parts: &[FrameRange],
    notes: &'a [PartNote],
    index: usize,
) -> Vec<&'a PartNote> {
    if index >= parts.len() {
        return Vec::new();
    }
    claims(parts, notes)
        .swap_remove(index)
        .into_iter()
        .map(|(_, n)| n)
        .collect()
}

/// Opis zakresu (pozycja linii szczegółowej, blok grupy): opis pierwszej w kolejności
/// nagrania części, która ma wspólne ramki z `range` i ma opis.
pub fn note_for_range<'a>(
    parts: &[FrameRange],
    notes: &'a [PartNote],
    range: FrameRange,
) -> Option<&'a PartNote> {
    let shown = notes_for_parts(parts, notes);
    order(parts)
        .into_iter()
        .filter(|&i| parts[i].start < range.end && range.start < parts[i].end)
        .find_map(|i| shown[i])
}

/// Rodzaj zmiany opisu (do wyboru etykiety cofania).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteChange {
    /// Część nie miała opisu.
    Set,
    /// Zmiana istniejącego opisu.
    Edit,
    /// Usunięcie (pusty tekst).
    Remove,
}

/// Zmiana opisu części do zapisania: kotwice do usunięcia i opis do ustawienia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotePlan {
    pub change: NoteChange,
    /// Kotwice opisów usuwanych (wszystkie przypisane do części oprócz `set.at`).
    pub remove: Vec<u64>,
    /// Nowy albo zmieniony opis (`None` przy usuwaniu).
    pub set: Option<PartNote>,
}

/// Plan ustawienia, zmiany albo usunięcia (pusty tekst) opisu części `index`.
///
/// Po zmianie część ma dokładnie jeden opis. Kotwica widocznego opisu, gdy leży wewnątrz
/// części, zostaje; inaczej opis dostaje kotwicę w środku części. `None`, gdy `index` jest
/// spoza listy albo nic by się nie zmieniło.
pub fn plan_part_note(
    parts: &[FrameRange],
    notes: &[PartNote],
    index: usize,
    text: &str,
) -> Option<NotePlan> {
    let part = *parts.get(index)?;
    let owned = notes_of_part(parts, notes, index);
    match normalize_part_note(text) {
        None => (!owned.is_empty()).then(|| NotePlan {
            change: NoteChange::Remove,
            remove: owned.iter().map(|n| n.at).collect(),
            set: None,
        }),
        Some(text) => {
            let at = owned
                .first()
                .map(|n| n.at)
                .filter(|&at| part.contains(at))
                .unwrap_or_else(|| PartNote::anchor_of(part));
            if owned.len() == 1 && owned[0].at == at && owned[0].text == text {
                return None;
            }
            Some(NotePlan {
                change: if owned.is_empty() {
                    NoteChange::Set
                } else {
                    NoteChange::Edit
                },
                remove: owned.iter().map(|n| n.at).filter(|&a| a != at).collect(),
                set: Some(PartNote { at, text }),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::silence::SegmentKind;

    fn r(s: u64, e: u64) -> FrameRange {
        FrameRange::new(s, e).unwrap()
    }

    fn n(at: u64, text: &str) -> PartNote {
        PartNote {
            at,
            text: text.into(),
        }
    }

    fn texts<'a>(v: &[Option<&'a PartNote>]) -> Vec<Option<&'a str>> {
        v.iter().map(|n| n.map(|n| n.text.as_str())).collect()
    }

    #[test]
    fn normalizacja_tekstu() {
        assert_eq!(normalize_part_note("  "), None);
        assert_eq!(normalize_part_note("\u{0}\u{7}\n"), None);
        assert_eq!(
            normalize_part_note("  Dialog\n\t z  Anną \u{1b}[31m "),
            Some("Dialog z Anną [31m".into())
        );
        assert_eq!(
            normalize_part_note("a\u{202E}b\u{2066}c"),
            Some("abc".into())
        );
        let long = "ż".repeat(500);
        let cut = normalize_part_note(&long).unwrap();
        assert_eq!(cut.chars().count(), MAX_PART_NOTE_CHARS);
        // Spacja na granicy nie zostaje na końcu.
        let edge = format!("{} b", "a".repeat(MAX_PART_NOTE_CHARS));
        assert_eq!(normalize_part_note(&edge).unwrap().chars().count(), 200);
        let edge = format!("{} bc", "a".repeat(MAX_PART_NOTE_CHARS - 1));
        assert!(!normalize_part_note(&edge).unwrap().ends_with(' '));
    }

    #[test]
    fn kotwica_w_srodku_czesci() {
        assert_eq!(PartNote::anchor_of(r(100, 200)), 150);
        assert_eq!(PartNote::anchor_of(r(7, 8)), 7);
        assert!(PartNote::anchor_is_valid(0));
        assert!(!PartNote::anchor_is_valid(MAX_SOURCE_FRAMES));
    }

    #[test]
    fn czesci_z_segmentacji() {
        let seg = |kind, start, end| Segment { kind, start, end };
        let segs = [
            seg(SegmentKind::Pause, 0, 10),
            seg(SegmentKind::Sound, 10, 50),
            seg(SegmentKind::Pause, 50, 60),
            seg(SegmentKind::Sound, 60, 90),
        ];
        assert_eq!(sound_parts(&segs), vec![r(10, 50), r(60, 90)]);
    }

    #[test]
    fn opis_zostaje_przy_czesci_po_zmianie_progu() {
        // Próg A: części 1000–2000 i 3000–4000; opisy w ich środkach.
        let notes = vec![
            n(PartNote::anchor_of(r(1000, 2000)), "Dialog"),
            n(PartNote::anchor_of(r(3000, 4000)), "Pytanie"),
        ];
        // Próg B: granice przesunięte, doszła nowa część na początku.
        let parts_b = [r(200, 400), r(1100, 1900), r(2950, 4100)];
        assert_eq!(
            texts(&notes_for_parts(&parts_b, &notes)),
            [None, Some("Dialog"), Some("Pytanie")]
        );
        // Próg C: dawna część 1000–2000 pękła w środku – kotwica w pauzie, opis przy
        // najbliższej części (remis → wcześniejsza).
        let parts_c = [r(1000, 1400), r(1601, 2000), r(3000, 4000)];
        assert_eq!(
            texts(&notes_for_parts(&parts_c, &notes)),
            [Some("Dialog"), None, Some("Pytanie")]
        );
        let parts_d = [r(1000, 1450), r(1520, 2000)];
        assert_eq!(
            texts(&notes_for_parts(&parts_d, &notes)),
            [None, Some("Dialog")]
        );
        // Kolejność wejścia bez znaczenia.
        let rev = [r(3000, 4000), r(1000, 2000)];
        assert_eq!(
            texts(&notes_for_parts(&rev, &notes)),
            [Some("Pytanie"), Some("Dialog")]
        );
        assert!(notes_for_parts(&[], &notes).is_empty());
        assert_eq!(texts(&notes_for_parts(&parts_b, &[])), [None, None, None]);
    }

    #[test]
    fn kilka_opisow_w_jednej_czesci_wybor_deterministyczny() {
        // Próg obniżony: dwie części zlały się w jedną 1000–4000.
        let notes = vec![n(3500, "Druga"), n(1500, "Pierwsza"), n(4200, "W pauzie")];
        let parts = [r(1000, 4000)];
        // Wewnątrz przed „w pauzie”; bliżej środka (2500): 1500 i 3500 remis → wcześniejsza.
        assert_eq!(texts(&notes_for_parts(&parts, &notes)), [Some("Pierwsza")]);
        let all: Vec<&str> = notes_of_part(&parts, &notes, 0)
            .iter()
            .map(|n| n.text.as_str())
            .collect();
        assert_eq!(all, ["Pierwsza", "Druga", "W pauzie"]);
        // Bliżej środka wygrywa.
        let notes = vec![n(1200, "Daleko"), n(2600, "Blisko")];
        assert_eq!(texts(&notes_for_parts(&parts, &notes)), [Some("Blisko")]);
        assert!(notes_of_part(&parts, &notes, 5).is_empty());
    }

    #[test]
    fn opis_zakresu_pierwsza_opisana_czesc() {
        let parts = [r(0, 100), r(200, 300), r(400, 500)];
        let notes = vec![n(250, "B"), n(450, "C")];
        // Zakres zaczyna się w części A (bez opisu) → pierwszy opis dalej: B.
        assert_eq!(
            note_for_range(&parts, &notes, r(50, 480)).unwrap().text,
            "B"
        );
        // Zakres zaczyna się w B.
        assert_eq!(
            note_for_range(&parts, &notes, r(200, 300)).unwrap().text,
            "B"
        );
        // Zakres w pauzie przed C, kończy się w C.
        assert_eq!(
            note_for_range(&parts, &notes, r(320, 401)).unwrap().text,
            "C"
        );
        // Tylko A i pauza – brak opisu.
        assert!(note_for_range(&parts, &notes, r(0, 200)).is_none());
    }

    #[test]
    fn plan_ustaw_zmien_usun() {
        let parts = [r(0, 100), r(200, 300)];
        let mut notes = Vec::new();
        // Ustaw: kotwica w środku.
        let p = plan_part_note(&parts, &notes, 1, " Dialog ").unwrap();
        assert_eq!(p.change, NoteChange::Set);
        assert_eq!(p.set, Some(n(250, "Dialog")));
        assert!(p.remove.is_empty());
        notes.push(p.set.unwrap());
        // Ten sam tekst – bez zmiany.
        assert!(plan_part_note(&parts, &notes, 1, "Dialog").is_none());
        // Zmień: kotwica zostaje.
        let p = plan_part_note(&parts, &notes, 1, "Rozmowa").unwrap();
        assert_eq!(p.change, NoteChange::Edit);
        assert_eq!(p.set, Some(n(250, "Rozmowa")));
        assert!(p.remove.is_empty());
        // Usuń: pusty tekst.
        let p = plan_part_note(&parts, &notes, 1, " \n").unwrap();
        assert_eq!(p.change, NoteChange::Remove);
        assert_eq!(p.remove, vec![250]);
        assert_eq!(p.set, None);
        // Usunięcie bez opisu i zły numer – nic.
        assert!(plan_part_note(&parts, &notes, 0, "").is_none());
        assert!(plan_part_note(&parts, &notes, 9, "x").is_none());
    }

    #[test]
    fn plan_zastepuje_wszystkie_opisy_czesci() {
        let parts = [r(1000, 4000)];
        let notes = vec![n(1500, "A"), n(3500, "B"), n(4200, "C")];
        let p = plan_part_note(&parts, &notes, 0, "Nowy").unwrap();
        assert_eq!(p.change, NoteChange::Edit);
        assert_eq!(p.set, Some(n(1500, "Nowy")));
        assert_eq!(p.remove, vec![3500, 4200]);
        // Widoczny opis przyklejony z pauzy – nowa kotwica w środku części.
        let notes = vec![n(4200, "C")];
        let p = plan_part_note(&parts, &notes, 0, "C").unwrap();
        assert_eq!(p.set, Some(n(2500, "C")));
        assert_eq!(p.remove, vec![4200]);
        let p = plan_part_note(&parts, &notes, 0, "").unwrap();
        assert_eq!(p.remove, vec![4200]);
    }
}
