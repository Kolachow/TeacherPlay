//! Trzy układy okna (PLAN.md §5–6): „Klasyczny”, „Studio” i „Lekcja”.
//!
//! Układ jest tylko widokiem: wszystkie trzy rysują te same widgety (widmo, linia
//! szczegółowa, pasek, panele plików i playlist) z tych samych danych okna głównego.
//! Ten moduł to czysta logika (bez okna, testowana): identyfikator zapisywany w
//! `session_state.ui.layout`, rozmieszczenie obszarów ([`plan`]), które akcje są dostępne
//! ([`LayoutKind::allows`]) i styl widma ([`LayoutKind::waveform_style`]). Rysowanie
//! według planu: `app::views`.

use crate::controls::Action;

/// Minimalny bok przycisku w układzie „Lekcja” (ekran dotykowy, PLAN.md §6).
pub const LESSON_MIN_BUTTON: f32 = 48.0;
/// Bok zwykłego przycisku w układzie „Lekcja”.
pub const LESSON_BUTTON: f32 = 56.0;
/// Bok dużego przycisku „Odtwórz/Wstrzymaj” w układzie „Lekcja”.
pub const LESSON_PLAY_BUTTON: f32 = 80.0;
/// Rozmiar ikony na przyciskach układu „Lekcja”.
pub const LESSON_ICON: f32 = 30.0;

// Przyciski „Lekcji” nie mogą być mniejsze niż 48 px (sprawdzane przy kompilacji).
const _: () =
    assert!(LESSON_BUTTON >= LESSON_MIN_BUTTON && LESSON_PLAY_BUTTON >= LESSON_MIN_BUTTON);

/// Wybrany układ okna.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LayoutKind {
    /// Układ podstawowy autora (§5): pliki i playlisty u góry, pasek, widmo, linia szczegółowa.
    #[default]
    Classic,
    /// Pionowy panel boczny z zakładkami, wysokie widmo, sterowanie na dole (§6 B).
    Studio,
    /// Tryb prowadzenia zajęć: duże widmo i przyciski, listy w szufladzie, bez edycji (§6 C).
    Lesson,
}

impl LayoutKind {
    /// Kolejność na liście w Ustawienia → Wygląd.
    pub const ALL: [LayoutKind; 3] = [LayoutKind::Classic, LayoutKind::Studio, LayoutKind::Lesson];

    /// Identyfikator zapisywany w `session_state.ui.layout` (nie zmieniać – zgodność zapisu).
    pub fn id(self) -> &'static str {
        match self {
            LayoutKind::Classic => "classic",
            LayoutKind::Studio => "studio",
            LayoutKind::Lesson => "lesson",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id.trim())
    }

    /// Układ z zapisanej sesji; brak albo nieznana wartość = domyślny.
    pub fn from_session(value: Option<&str>) -> Self {
        value.and_then(Self::from_id).unwrap_or_default()
    }

    /// Klucz Fluent nazwy układu.
    pub fn name_key(self) -> &'static str {
        match self {
            LayoutKind::Classic => "layout-classic",
            LayoutKind::Studio => "layout-studio",
            LayoutKind::Lesson => "layout-lesson",
        }
    }

    /// Klucz Fluent krótkiego opisu układu (pod nazwą w Ustawieniach).
    pub fn description_key(self) -> &'static str {
        match self {
            LayoutKind::Classic => "layout-classic-desc",
            LayoutKind::Studio => "layout-studio-desc",
            LayoutKind::Lesson => "layout-lesson-desc",
        }
    }

    /// Czy układ ma narzędzia edycji (pauzy, znaczniki, auto-podział, cofanie, próg ciszy).
    pub fn editing_tools(self) -> bool {
        self != LayoutKind::Lesson
    }

    /// Czy akcja (przycisk, skrót, pilot) działa w tym układzie. W „Lekcji” nie ma narzędzi
    /// edycji, więc ich skróty też nie działają – nic nie zmienia się niewidocznie.
    pub fn allows(self, action: Action) -> bool {
        match action {
            Action::Undo
            | Action::Redo
            | Action::DetectParts
            | Action::DeleteSelected
            | Action::Rename => self.editing_tools(),
            _ => true,
        }
    }

    /// Wygląd i zachowanie widma w tym układzie.
    pub fn waveform_style(self) -> WaveformStyle {
        match self {
            LayoutKind::Classic | LayoutKind::Studio => WaveformStyle {
                editable: true,
                label_scale: 1.0,
            },
            LayoutKind::Lesson => WaveformStyle {
                editable: false,
                label_scale: 1.6,
            },
        }
    }
}

/// Styl widma zależny od układu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveformStyle {
    /// Edycja pauz („×”, klik w długość) i menu kontekstowe widma.
    pub editable: bool,
    /// Powiększenie etykiet długości pod widmem.
    pub label_scale: f32,
}

/// Obszar okna rysowany przez jeden z istniejących widgetów.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    /// Baner aktualizacji i przycisk „Ustawienia”.
    Banner,
    /// Nagłówek „Lekcji”: ☰ playlista, nazwa pliku, czas, „Ustawienia”.
    LessonHeader,
    /// Panel „Wczytane pliki”.
    Files,
    /// Panel „Playlisty”.
    Playlists,
    /// Pliki i playlisty w jednym panelu z zakładkami (Studio, szuflada „Lekcji”).
    SideTabs,
    /// Pasek sterowania (dwa wiersze, wszystkie akcje).
    Controls,
    /// Duże przyciski „Lekcji”.
    LessonControls,
    /// Pasek podglądu auto-podziału.
    SplitBar,
    /// Widmo z etykietami długości.
    Waveform,
    /// Linia szczegółowa (wiele części z różnych nagrań).
    Detail,
    /// Zwinięta linia szczegółowa: jeden wiersz z „Pokaż”.
    DetailBar,
    /// Panel „Zapisane fragmenty” (między „Wczytane pliki” a „Playlisty”).
    DetailLists,
}

/// Miejsce obszaru w oknie (panele egui).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Top,
    Bottom,
    Left,
    Right,
    /// Reszta okna – zawsze ostatnia.
    Central,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub region: Region,
    pub slot: Slot,
}

/// Co wpływa na rozmieszczenie w tej klatce.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanInput {
    /// Otwarty podgląd auto-podziału.
    pub split_open: bool,
    /// Otwarta szuflada „☰” w „Lekcji”.
    pub drawer_open: bool,
    /// Linia szczegółowa zwinięta przyciskiem „Zamknij”.
    pub detail_closed: bool,
}

/// Obszary w kolejności deklarowania paneli egui: pierwszy panel danej krawędzi leży
/// najbliżej krawędzi okna (np. pierwszy `Bottom` jest na samym dole), `Central` na końcu.
pub fn plan(kind: LayoutKind, input: PlanInput) -> Vec<Placement> {
    use Region::*;
    let p = |region, slot| Placement { region, slot };
    let mut out = Vec::with_capacity(9);
    let detail = if input.detail_closed {
        DetailBar
    } else {
        Detail
    };
    match kind {
        LayoutKind::Classic => {
            out.push(p(Banner, Slot::Top));
            out.push(p(detail, Slot::Bottom));
            out.push(p(Waveform, Slot::Bottom));
            if input.split_open {
                out.push(p(SplitBar, Slot::Bottom));
            }
            out.push(p(Controls, Slot::Bottom));
            // Górny rząd od lewej: pliki | zapisane fragmenty | playlisty (drugi prawy
            // panel leży bliżej środka).
            out.push(p(Playlists, Slot::Right));
            out.push(p(DetailLists, Slot::Right));
            out.push(p(Files, Slot::Central));
        }
        LayoutKind::Studio => {
            out.push(p(Banner, Slot::Top));
            // Panel boczny przed dolnymi – zajmuje całą wysokość pod banerem.
            out.push(p(SideTabs, Slot::Left));
            out.push(p(Controls, Slot::Bottom));
            if input.split_open {
                out.push(p(SplitBar, Slot::Bottom));
            }
            out.push(p(detail, Slot::Bottom));
            out.push(p(Waveform, Slot::Central));
        }
        LayoutKind::Lesson => {
            out.push(p(LessonHeader, Slot::Top));
            out.push(p(LessonControls, Slot::Bottom));
            if input.drawer_open {
                out.push(p(SideTabs, Slot::Left));
            }
            out.push(p(Waveform, Slot::Central));
        }
    }
    out
}

/// Zakładka panelu bocznego (Studio, szuflada „Lekcji”).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideTab {
    #[default]
    Files,
    /// „Zapisane fragmenty” (między plikami a playlistami, jak w układzie klasycznym).
    DetailLists,
    Playlists,
}

/// Pozycja i długość w nagłówku „Lekcji”: „1:12 / 4:05” (godziny, gdy potrzebne).
pub fn lesson_time(position_frames: u64, duration_frames: u64, sample_rate: u32) -> String {
    let sr = u64::from(sample_rate.max(1));
    let pos = position_frames.min(duration_frames) * 1000 / sr;
    let total = duration_frames * 1000 / sr;
    format!("{} / {}", clock(pos), clock(total))
}

/// Licznik czasu paska sterowania (makieta A): pozycja z dziesiątymi częściami sekundy
/// i długość nagrania, np. („0:16,4”, „2:41”). Separator dziesiętny z języka.
pub fn bar_time(
    position_frames: u64,
    duration_frames: u64,
    sample_rate: u32,
    decimal: char,
) -> (String, String) {
    let sr = u64::from(sample_rate.max(1));
    let pos = position_frames.min(duration_frames) * 1000 / sr;
    let total = duration_frames * 1000 / sr;
    let tenths = (pos % 1000) / 100;
    (format!("{}{decimal}{tenths}", clock(pos)), clock(total))
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::ACTIONS;

    fn all_inputs() -> Vec<PlanInput> {
        let mut v = Vec::new();
        for split_open in [false, true] {
            for drawer_open in [false, true] {
                for detail_closed in [false, true] {
                    v.push(PlanInput {
                        split_open,
                        drawer_open,
                        detail_closed,
                    });
                }
            }
        }
        v
    }

    fn regions(kind: LayoutKind, input: PlanInput) -> Vec<Region> {
        plan(kind, input).into_iter().map(|p| p.region).collect()
    }

    #[test]
    fn identyfikatory_w_obie_strony() {
        for k in LayoutKind::ALL {
            assert_eq!(LayoutKind::from_id(k.id()), Some(k));
            assert_eq!(LayoutKind::from_session(Some(k.id())), k);
        }
        assert_eq!(LayoutKind::from_id(" studio "), Some(LayoutKind::Studio));
        assert_eq!(LayoutKind::from_session(None), LayoutKind::Classic);
        assert_eq!(
            LayoutKind::from_session(Some("kafelki")),
            LayoutKind::Classic
        );
    }

    #[test]
    fn kazdy_plan_ma_jedno_centrum_na_koncu_i_bez_powtorzen() {
        for k in LayoutKind::ALL {
            for input in all_inputs() {
                let p = plan(k, input);
                let central: Vec<_> = p.iter().filter(|x| x.slot == Slot::Central).collect();
                assert_eq!(central.len(), 1, "{k:?} {input:?}");
                assert_eq!(p.last().unwrap().slot, Slot::Central);
                let mut r = regions(k, input);
                r.sort_by_key(|x| *x as u8);
                r.dedup();
                assert_eq!(r.len(), p.len(), "powtórzony obszar: {k:?}");
                assert!(regions(k, input).contains(&Region::Waveform));
            }
        }
    }

    #[test]
    fn klasyczny_zgodny_z_projektem_autora() {
        // Od dołu: linia szczegółowa, widmo, (podgląd), pasek; pliki i playlisty u góry.
        assert_eq!(
            regions(LayoutKind::Classic, PlanInput::default()),
            vec![
                Region::Banner,
                Region::Detail,
                Region::Waveform,
                Region::Controls,
                Region::Playlists,
                Region::DetailLists,
                Region::Files
            ]
        );
        // Zwinięta linia – w tym samym miejscu wiersz z „Pokaż”.
        let closed = regions(
            LayoutKind::Classic,
            PlanInput {
                detail_closed: true,
                ..Default::default()
            },
        );
        assert_eq!(closed[1], Region::DetailBar);
        assert!(!closed.contains(&Region::Detail));
        let with_split = regions(
            LayoutKind::Classic,
            PlanInput {
                split_open: true,
                ..Default::default()
            },
        );
        let w = with_split.iter().position(|r| *r == Region::Waveform);
        let s = with_split.iter().position(|r| *r == Region::SplitBar);
        let c = with_split.iter().position(|r| *r == Region::Controls);
        assert!(w < s && s < c);
    }

    #[test]
    fn studio_panel_boczny_na_cala_wysokosc_i_wysokie_widmo() {
        let p = plan(LayoutKind::Studio, PlanInput::default());
        let side = p.iter().position(|x| x.region == Region::SideTabs).unwrap();
        let first_bottom = p.iter().position(|x| x.slot == Slot::Bottom).unwrap();
        assert!(side < first_bottom);
        assert_eq!(p[side].slot, Slot::Left);
        assert_eq!(p.last().unwrap().region, Region::Waveform);
        // Sterowanie na samym dole, nad nim linia szczegółowa.
        let bottoms: Vec<_> = p
            .iter()
            .filter(|x| x.slot == Slot::Bottom)
            .map(|x| x.region)
            .collect();
        assert_eq!(bottoms, vec![Region::Controls, Region::Detail]);
        assert!(!regions(LayoutKind::Studio, PlanInput::default()).contains(&Region::Files));
    }

    #[test]
    fn lekcja_bez_narzedzi_edycji_i_z_szuflada() {
        for input in all_inputs() {
            let r = regions(LayoutKind::Lesson, input);
            for hidden in [
                Region::Detail,
                Region::DetailBar,
                Region::DetailLists,
                Region::SplitBar,
                Region::Controls,
                Region::Files,
                Region::Playlists,
            ] {
                assert!(!r.contains(&hidden), "{hidden:?} w Lekcji");
            }
            assert_eq!(r.contains(&Region::SideTabs), input.drawer_open);
            assert!(r.contains(&Region::LessonControls));
        }
        let style = LayoutKind::Lesson.waveform_style();
        assert!(!style.editable);
        assert!(style.label_scale > 1.0);
    }

    #[test]
    fn podglad_podzialu_tylko_w_ukladach_z_edycja() {
        let input = PlanInput {
            split_open: true,
            ..Default::default()
        };
        for k in LayoutKind::ALL {
            assert_eq!(
                regions(k, input).contains(&Region::SplitBar),
                k.editing_tools()
            );
        }
    }

    #[test]
    fn akcje_edycji_zablokowane_tylko_w_lekcji() {
        for def in ACTIONS {
            let a = def.action;
            assert!(LayoutKind::Classic.allows(a));
            assert!(LayoutKind::Studio.allows(a));
            let editing = matches!(
                a,
                Action::Undo
                    | Action::Redo
                    | Action::DetectParts
                    | Action::DeleteSelected
                    | Action::Rename
            );
            assert_eq!(LayoutKind::Lesson.allows(a), !editing, "{a:?}");
        }
    }

    #[test]
    fn czas_w_naglowku_lekcji() {
        assert_eq!(
            lesson_time(72 * 48_000, 245 * 48_000, 48_000),
            "1:12 / 4:05"
        );
        assert_eq!(lesson_time(0, 0, 0), "0:00 / 0:00");
        assert_eq!(lesson_time(10 * 44_100, 5 * 44_100, 44_100), "0:05 / 0:05");
        assert_eq!(lesson_time(0, 3_725 * 1_000, 1_000), "0:00 / 1:02:05");
    }
}
