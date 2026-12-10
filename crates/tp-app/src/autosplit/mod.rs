//! Auto-podział na części (PLAN.md §3.3 „Wykryj części”): podgląd znaczników „Część N”
//! na widmie i zastosowanie jedną komendą złożoną (jeden krok cofania).
//!
//! Podział:
//! - `tp_core::parts` – wyznaczenie części z wyniku detekcji ciszy (czysta logika),
//! - ten moduł – plan zmian znaczników ([`SplitPlan`]) względem znaczników pozycji,
//!   rozpoznawanie znaczników części we wszystkich językach ([`PartLabels`]) i komenda,
//! - [`view`] – pasek podglądu (parametry, podsumowanie, „Zastosuj”, „Anuluj”).
//!
//! Zasady:
//! - Podgląd niczego nie zapisuje w bazie. Zastosowanie to jedna komenda
//!   `CommandKind::AutoSplit` przez `store.execute`; kotwice to ramki źródła (początek
//!   pierwszego dźwięku części).
//! - Znaczniki z opisem „Część N” (w dowolnym z 6 języków) są traktowane jako wynik
//!   wcześniejszego auto-podziału: ponowne wykrycie je przesuwa, zmienia opis albo usuwa
//!   (kolor zostaje). Pozostałe znaczniki (użytkownika) nie są ruszane.
//! - Przed zastosowaniem plan jest liczony od nowa; jeśli różni się od pokazanego (np. zmiana
//!   progu ciszy albo cofnięcie w międzyczasie), nic nie jest zapisywane, a podgląd
//!   odświeża się do ponownego zatwierdzenia ([`decide`]).

pub mod view;

pub use view::{SplitBar, SplitEvent};

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashSet};

use tp_core::{detect_parts, Part, PartParams, Segmentation};
use tp_i18n::{I18n, Language};
use tp_store::{Command, CommandKind, Edit, ItemId, Marker, MarkerId, NewMarker};

use crate::waveform::PartPreviewTick;

/// Klucz Fluent opisu znacznika części (argument `$number`).
pub const PART_LABEL_KEY: &str = "split-part-label";

/// Liczba wstawiana do wzorca opisu, żeby znaleźć tekst przed i po numerze.
const PROBE_NUMBER: i64 = 987_654_321;

/// Opis znacznika części w bieżącym języku, np. „Część 3”.
pub fn part_label(i18n: &I18n, number: u32) -> String {
    i18n.tr_args(PART_LABEL_KEY, &[("number", i64::from(number).into())])
}

/// Rozpoznaje opisy znaczników części we wszystkich językach („Część 3”, „Part 3”…).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartLabels {
    /// Tekst przed i po numerze, po jednej parze na wzorzec.
    templates: Vec<(String, String)>,
}

impl PartLabels {
    /// Wzorce ze wszystkich 6 języków programu (liczone raz, przy starcie okna).
    pub fn all_languages() -> Self {
        let bundles: Vec<I18n> = Language::ALL.iter().map(|&l| I18n::new(l)).collect();
        Self::from_i18n(bundles.iter())
    }

    pub fn from_i18n<'a>(bundles: impl IntoIterator<Item = &'a I18n>) -> Self {
        let mut templates = Vec::new();
        for i18n in bundles {
            let probe = i18n.tr_args(PART_LABEL_KEY, &[("number", PROBE_NUMBER.into())]);
            let needle = PROBE_NUMBER.to_string();
            if let Some(pos) = probe.find(&needle) {
                let t = (
                    probe[..pos].to_owned(),
                    probe[pos + needle.len()..].to_owned(),
                );
                if !templates.contains(&t) {
                    templates.push(t);
                }
            }
        }
        Self { templates }
    }

    /// Numer części, jeśli opis jest opisem znacznika części; `None` dla innych opisów.
    pub fn parse(&self, label: &str) -> Option<u32> {
        let label = label.trim();
        self.templates.iter().find_map(|(pre, post)| {
            let digits = label
                .strip_prefix(pre.as_str())?
                .strip_suffix(post.as_str())?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            digits.parse::<u32>().ok().filter(|&n| n > 0)
        })
    }
}

/// Co stanie się ze znacznikiem części po zastosowaniu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartChange {
    /// Nowy znacznik.
    New,
    /// Istniejący znacznik części jest już we właściwym miejscu i ma właściwy opis.
    Keep(MarkerId),
    /// Istniejący znacznik części dostanie nowe położenie lub opis (kolor zostaje).
    Update(MarkerId),
}

/// Jedna proponowana część ze znacznikiem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedPart {
    /// Numer części (od 1).
    pub number: u32,
    /// Kotwica znacznika: ramka źródła początku części.
    pub start: u64,
    /// Koniec części (ramka źródła, do podglądu).
    pub end: u64,
    pub label: String,
    pub change: PartChange,
}

/// Plan auto-podziału: części i zmiany znaczników względem stanu pozycji.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SplitPlan {
    pub parts: Vec<PlannedPart>,
    /// Stare znaczniki części do usunięcia (nadmiarowe numery, duplikaty).
    pub removed: Vec<MarkerId>,
    /// Liczba znaczników użytkownika (nie-części), które zostają bez zmian.
    pub user_markers: usize,
    /// Kolory starych znaczników przesuwanych przez [`PartChange::Update`].
    colors: BTreeMap<MarkerId, Option<u32>>,
}

impl SplitPlan {
    /// Plan dla wyznaczonych części i bieżących znaczników pozycji. `label_for(n)` daje opis
    /// nowego znacznika (zwykle [`part_label`] w bieżącym języku).
    pub fn new(
        parts: &[Part],
        existing: &[Marker],
        labels: &PartLabels,
        label_for: impl Fn(u32) -> String,
    ) -> Self {
        // Stare znaczniki części: numer → pierwszy (wg położenia) znacznik; reszta do usunięcia.
        let mut sorted: Vec<&Marker> = existing.iter().collect();
        sorted.sort_by_key(|m| (m.at, m.id));
        let mut by_number: BTreeMap<u32, &Marker> = BTreeMap::new();
        let mut removed = Vec::new();
        let mut user_markers = 0;
        for m in sorted {
            match labels.parse(&m.label) {
                Some(n) => match by_number.entry(n) {
                    Entry::Occupied(_) => removed.push(m.id),
                    Entry::Vacant(e) => {
                        e.insert(m);
                    }
                },
                None => user_markers += 1,
            }
        }

        let mut colors = BTreeMap::new();
        let mut used = HashSet::new();
        let planned = parts
            .iter()
            .zip(1u32..)
            .map(|(p, number)| {
                let label = label_for(number);
                let change = match by_number.get(&number) {
                    Some(m) => {
                        used.insert(m.id);
                        if m.at == p.start && m.label == label {
                            PartChange::Keep(m.id)
                        } else {
                            colors.insert(m.id, m.color);
                            PartChange::Update(m.id)
                        }
                    }
                    None => PartChange::New,
                };
                PlannedPart {
                    number,
                    start: p.start,
                    end: p.end,
                    label,
                    change,
                }
            })
            .collect();
        removed.extend(
            by_number
                .values()
                .filter(|m| !used.contains(&m.id))
                .map(|m| m.id),
        );
        removed.sort();
        Self {
            parts: planned,
            removed,
            user_markers,
            colors,
        }
    }

    pub fn added(&self) -> usize {
        self.count(|c| matches!(c, PartChange::New))
    }

    pub fn updated(&self) -> usize {
        self.count(|c| matches!(c, PartChange::Update(_)))
    }

    pub fn kept(&self) -> usize {
        self.count(|c| matches!(c, PartChange::Keep(_)))
    }

    fn count(&self, f: impl Fn(&PartChange) -> bool) -> usize {
        self.parts.iter().filter(|p| f(&p.change)).count()
    }

    /// Czy zastosowanie coś zmieni.
    pub fn has_changes(&self) -> bool {
        self.added() + self.updated() + self.removed.len() > 0
    }

    /// Identyfikatory istniejących znaczników części, które podgląd zastępuje (na widmie
    /// rysowane są w nowym miejscu jako podgląd, a nie w starym).
    pub fn replaced_markers(&self) -> HashSet<MarkerId> {
        self.parts
            .iter()
            .filter_map(|p| match p.change {
                PartChange::Keep(id) | PartChange::Update(id) => Some(id),
                PartChange::New => None,
            })
            .chain(self.removed.iter().copied())
            .collect()
    }

    /// Kreski podglądu na widmie.
    pub fn preview_ticks(&self) -> Vec<PartPreviewTick> {
        self.parts
            .iter()
            .map(|p| PartPreviewTick {
                frame: p.start,
                label: p.label.clone(),
            })
            .collect()
    }

    /// Jedna komenda złożona (`AutoSplit`): usunięcia, przesunięcia, nowe znaczniki.
    /// `None`, gdy nie ma zmian.
    pub fn command(&self, item: ItemId) -> Option<Command> {
        if !self.has_changes() {
            return None;
        }
        let mut edits: Vec<Edit> = self
            .removed
            .iter()
            .map(|&id| Edit::RemoveMarker { id })
            .collect();
        for p in &self.parts {
            match p.change {
                PartChange::Keep(_) => {}
                PartChange::Update(id) => edits.push(Edit::UpdateMarker {
                    id,
                    marker: NewMarker {
                        at: p.start,
                        label: p.label.clone(),
                        color: self.colors.get(&id).copied().flatten(),
                    },
                }),
                PartChange::New => edits.push(Edit::AddMarker {
                    item,
                    marker: NewMarker::new(p.start, p.label.clone()),
                }),
            }
        }
        Some(Command::composite(CommandKind::AutoSplit, edits))
    }
}

/// Plan dla bieżącej segmentacji, parametrów i znaczników pozycji.
pub fn plan_for(
    segmentation: &Segmentation,
    params: &PartParams,
    markers: &[Marker],
    labels: &PartLabels,
    i18n: &I18n,
) -> SplitPlan {
    let parts = detect_parts(segmentation, params);
    SplitPlan::new(&parts, markers, labels, |n| part_label(i18n, n))
}

/// Otwarty podgląd: parametry i plan pokazany użytkownikowi.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitPreview {
    pub params: PartParams,
    pub plan: SplitPlan,
}

/// Decyzja przy „Zastosuj”.
#[derive(Clone, Debug, PartialEq)]
pub enum ApplyDecision {
    /// Plan zgodny z podglądem – wykonaj komendę.
    Execute(Command),
    /// Znaczniki części są już aktualne – nic do zapisania.
    NothingToDo,
    /// Plan zmienił się od pokazania (np. próg ciszy, cofnięcie) – pokaż nowy, nie zapisuj.
    Stale(SplitPlan),
}

/// Porównuje plan pokazany w podglądzie z planem policzonym tuż przed zapisem.
pub fn decide(shown: &SplitPlan, fresh: SplitPlan, item: ItemId) -> ApplyDecision {
    if *shown != fresh {
        return ApplyDecision::Stale(fresh);
    }
    match fresh.command(item) {
        Some(cmd) => ApplyDecision::Execute(cmd),
        None => ApplyDecision::NothingToDo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: ItemId = ItemId(7);

    fn labels() -> PartLabels {
        PartLabels::all_languages()
    }

    fn pl() -> I18n {
        I18n::new(Language::Pl)
    }

    fn marker(id: i64, at: u64, label: &str) -> Marker {
        Marker {
            id: MarkerId(id),
            item: ITEM,
            at,
            label: label.to_owned(),
            color: None,
        }
    }

    fn parts(starts: &[u64]) -> Vec<Part> {
        starts
            .iter()
            .map(|&s| Part {
                start: s,
                end: s + 1000,
            })
            .collect()
    }

    fn plan(p: &[Part], existing: &[Marker]) -> SplitPlan {
        let i18n = pl();
        SplitPlan::new(p, existing, &labels(), |n| part_label(&i18n, n))
    }

    #[test]
    fn opisy_czesci_we_wszystkich_jezykach() {
        let l = labels();
        assert_eq!(part_label(&pl(), 3), "Część 3");
        assert_eq!(part_label(&I18n::new(Language::En), 12), "Part 12");
        for lang in Language::ALL {
            let i18n = I18n::new(lang);
            assert_eq!(l.parse(&part_label(&i18n, 5)), Some(5), "{}", lang.code());
        }
        assert_eq!(l.parse("  Część 2 "), Some(2));
        for other in [
            "Zadanie 2a",
            "Część",
            "Część 0",
            "Część 2a",
            "Część -1",
            "Część  ",
        ] {
            assert_eq!(l.parse(other), None, "{other}");
        }
    }

    #[test]
    fn nowe_znaczniki_dla_kazdej_czesci() {
        let p = plan(&parts(&[100, 5000, 9000]), &[]);
        assert_eq!(p.added(), 3);
        assert!(p.has_changes());
        let labels: Vec<_> = p.parts.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["Część 1", "Część 2", "Część 3"]);
        let cmd = p.command(ITEM).unwrap();
        assert_eq!(cmd.kind, CommandKind::AutoSplit);
        assert_eq!(
            cmd.edits[1],
            Edit::AddMarker {
                item: ITEM,
                marker: NewMarker::new(5000, "Część 2")
            }
        );
    }

    #[test]
    fn brak_czesci_nic_nie_zmienia() {
        let p = plan(&[], &[]);
        assert!(p.parts.is_empty() && !p.has_changes());
        assert_eq!(p.command(ITEM), None);
    }

    #[test]
    fn znaczniki_uzytkownika_zostaja() {
        let existing = [marker(1, 5000, "Zadanie 2a"), marker(2, 7000, "Słówka")];
        let p = plan(&parts(&[100, 5000]), &existing);
        assert_eq!(p.user_markers, 2);
        assert!(p.removed.is_empty());
        let cmd = p.command(ITEM).unwrap();
        assert!(cmd
            .edits
            .iter()
            .all(|e| matches!(e, Edit::AddMarker { .. })));
        assert!(p.replaced_markers().is_empty());
    }

    #[test]
    fn ponowne_wykrycie_zastepuje_stare_czesci() {
        let mut old = marker(10, 200, "Część 1");
        old.color = Some(0x0F8A5F);
        let existing = [
            old,
            marker(11, 5000, "Part 2"),     // inny język – opis do zmiany
            marker(12, 9000, "Część 3"),    // nadmiarowa
            marker(13, 9500, "Część 3"),    // duplikat
            marker(14, 3000, "Zadanie 2a"), // użytkownika
        ];
        let p = plan(&parts(&[100, 5000]), &existing);
        assert_eq!(p.parts[0].change, PartChange::Update(MarkerId(10)));
        assert_eq!(p.parts[1].change, PartChange::Update(MarkerId(11)));
        assert_eq!(p.removed, vec![MarkerId(12), MarkerId(13)]);
        assert_eq!(p.user_markers, 1);
        let cmd = p.command(ITEM).unwrap();
        assert_eq!(cmd.edits.len(), 4);
        assert!(cmd.edits.contains(&Edit::UpdateMarker {
            id: MarkerId(10),
            marker: NewMarker {
                at: 100,
                label: "Część 1".into(),
                color: Some(0x0F8A5F)
            }
        }));
        let replaced = p.replaced_markers();
        assert!(replaced.contains(&MarkerId(13)) && !replaced.contains(&MarkerId(14)));
    }

    #[test]
    fn aktualne_czesci_bez_komendy() {
        let existing = [marker(1, 100, "Część 1"), marker(2, 5000, "Część 2")];
        let p = plan(&parts(&[100, 5000]), &existing);
        assert_eq!(p.kept(), 2);
        assert!(!p.has_changes());
        assert_eq!(p.command(ITEM), None);
        assert_eq!(decide(&p, p.clone(), ITEM), ApplyDecision::NothingToDo);
    }

    #[test]
    fn zmiana_progu_miedzy_podgladem_a_zastosowaniem() {
        let shown = plan(&parts(&[100, 5000, 9000]), &[]);
        // Po zmianie progu wykryto inne części – nic nie jest zapisywane, podgląd się odświeża.
        let fresh = plan(&parts(&[100, 9000]), &[]);
        match decide(&shown, fresh.clone(), ITEM) {
            ApplyDecision::Stale(p) => assert_eq!(p, fresh),
            other => panic!("oczekiwano odświeżenia podglądu, jest {other:?}"),
        }
        // Ten sam plan – wykonanie.
        assert!(matches!(
            decide(&shown, shown.clone(), ITEM),
            ApplyDecision::Execute(_)
        ));
    }

    #[test]
    fn kreski_podgladu() {
        let p = plan(&parts(&[100, 5000]), &[]);
        let ticks = p.preview_ticks();
        assert_eq!(ticks.len(), 2);
        assert_eq!((ticks[1].frame, ticks[1].label.as_str()), (5000, "Część 2"));
    }
}
