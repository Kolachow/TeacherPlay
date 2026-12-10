//! Stan przycisków paska i kroki tempa – czysta logika, testowana bez okna.

use tp_store::{CommandKind, HistoryStatus};

use super::actions::Action;

/// Dozwolone tempa (PLAN.md §2 decyzja 4): 0,25–2,0× co 0,25.
pub const TEMPO_STEPS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
pub const TEMPO_MIN: f64 = 0.25;
pub const TEMPO_MAX: f64 = 2.0;

/// Najbliższy dozwolony krok tempa (NaN → 1,0).
pub fn snap_tempo(t: f64) -> f64 {
    if !t.is_finite() {
        return 1.0;
    }
    TEMPO_STEPS
        .iter()
        .copied()
        .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
        .unwrap_or(1.0)
}

/// Następny krok tempa w górę (`dir > 0`) albo w dół; na krańcu zostaje.
pub fn step_tempo(current: f64, dir: i32) -> f64 {
    let cur = snap_tempo(current);
    let idx = TEMPO_STEPS.iter().position(|&s| s == cur).unwrap_or(3) as i32;
    let next = (idx + dir.signum()).clamp(0, TEMPO_STEPS.len() as i32 - 1);
    TEMPO_STEPS[next as usize]
}

/// „1,25×” / „1.25×” (separator z języka).
pub fn format_tempo(tempo: f64, decimal: char) -> String {
    format!("{tempo:.2}×").replace('.', &decimal.to_string())
}

/// Co wiadomo o programie w tej klatce (wejście logiki włączania przycisków).
#[derive(Clone, Copy, Debug, Default)]
pub struct ControlInput {
    pub has_file: bool,
    pub loading: bool,
    pub playing: bool,
    pub tempo: f64,
    /// Odtwarzanie stoi w pauzie, którą da się pominąć.
    pub in_pause: bool,
    pub has_prev_file: bool,
    pub has_next_file: bool,
    pub history: HistoryStatus,
}

impl ControlInput {
    /// Czy akcja jest teraz dostępna (przycisk aktywny, skrót wykonywany).
    pub fn enabled(&self, action: Action) -> bool {
        match action {
            Action::OpenFile => !self.loading,
            Action::PrevFile => self.has_prev_file,
            Action::NextFile => self.has_next_file,
            Action::SkipPause => self.has_file && self.in_pause,
            Action::TempoDown => self.tempo > TEMPO_MIN + 1e-9,
            Action::TempoUp => self.tempo < TEMPO_MAX - 1e-9,
            Action::Undo => self.history.can_undo(),
            Action::Redo => self.history.can_redo(),
            Action::DetectParts => self.has_file && !self.loading,
            // Działają na tym, co jest zaznaczone (widmo, linia, lista) – sprawdza okno.
            Action::ClearSelection | Action::DeleteSelected | Action::Rename => true,
            Action::PlayPause
            | Action::ToStart
            | Action::SeekBack30
            | Action::SeekBack10
            | Action::SeekBack5
            | Action::SeekFwd5
            | Action::SeekFwd10
            | Action::SeekFwd30
            | Action::SkipTrack
            | Action::PrevPart
            | Action::ZoomIn
            | Action::ZoomOut => self.has_file,
        }
    }
}

/// Klucz Fluent opisu komendy w podpowiedzi ↶ ↷ (np. `history-pause-length`).
pub fn history_key(kind: CommandKind) -> String {
    format!("history-{}", kind.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> ControlInput {
        ControlInput {
            has_file: true,
            tempo: 1.0,
            ..Default::default()
        }
    }

    #[test]
    fn kroki_tempa() {
        assert_eq!(step_tempo(1.0, 1), 1.25);
        assert_eq!(step_tempo(1.0, -1), 0.75);
        assert_eq!(step_tempo(2.0, 1), 2.0);
        assert_eq!(step_tempo(0.25, -1), 0.25);
        assert_eq!(
            step_tempo(1.9, -1),
            1.75,
            "najpierw dopasowanie do siatki (2,0), potem krok"
        );
        assert_eq!(snap_tempo(f64::NAN), 1.0);
        assert_eq!(snap_tempo(0.1), 0.25);
        assert_eq!(snap_tempo(3.0), 2.0);
        // Pełna drabina w obu kierunkach.
        let mut t = 0.25;
        for expected in &TEMPO_STEPS[1..] {
            t = step_tempo(t, 1);
            assert_eq!(t, *expected);
        }
    }

    #[test]
    fn format_tempa_z_separatorem() {
        assert_eq!(format_tempo(1.0, ','), "1,00×");
        assert_eq!(format_tempo(0.75, '.'), "0.75×");
    }

    #[test]
    fn bez_pliku_prawie_wszystko_wylaczone() {
        let s = ControlInput::default();
        assert!(!s.enabled(Action::PlayPause));
        assert!(!s.enabled(Action::SkipTrack));
        assert!(!s.enabled(Action::SeekBack5));
        assert!(s.enabled(Action::OpenFile));
    }

    #[test]
    fn otwieranie_wylaczone_podczas_analizy() {
        let s = ControlInput {
            loading: true,
            ..Default::default()
        };
        assert!(!s.enabled(Action::OpenFile));
    }

    #[test]
    fn pomin_pauze_tylko_w_pauzie() {
        let mut s = input();
        assert!(!s.enabled(Action::SkipPause));
        s.in_pause = true;
        assert!(s.enabled(Action::SkipPause));
        s.has_file = false;
        assert!(!s.enabled(Action::SkipPause));
    }

    #[test]
    fn tempo_na_krancach() {
        let mut s = input();
        s.tempo = 0.25;
        assert!(!s.enabled(Action::TempoDown) && s.enabled(Action::TempoUp));
        s.tempo = 2.0;
        assert!(s.enabled(Action::TempoDown) && !s.enabled(Action::TempoUp));
    }

    #[test]
    fn cofnij_i_ponow_wedlug_historii() {
        let mut s = input();
        assert!(!s.enabled(Action::Undo) && !s.enabled(Action::Redo));
        s.history = HistoryStatus {
            undo: Some(CommandKind::PauseLength),
            redo: None,
            undo_steps: 1,
            redo_steps: 0,
        };
        assert!(s.enabled(Action::Undo) && !s.enabled(Action::Redo));
        s.history.redo = Some(CommandKind::PauseLength);
        assert!(s.enabled(Action::Redo));
    }

    #[test]
    fn nawigacja_plikow_zalezy_od_listy() {
        let mut s = input();
        assert!(!s.enabled(Action::PrevFile) && !s.enabled(Action::NextFile));
        s.has_next_file = true;
        assert!(s.enabled(Action::NextFile));
    }

    #[test]
    fn wykryj_czesci_tylko_z_plikiem() {
        assert!(!ControlInput::default().enabled(Action::DetectParts));
        let mut s = input();
        assert!(s.enabled(Action::DetectParts));
        s.loading = true;
        assert!(!s.enabled(Action::DetectParts), "nie w trakcie wczytywania");
    }

    #[test]
    fn klucz_historii() {
        assert_eq!(
            history_key(CommandKind::PauseLength),
            "history-pause-length"
        );
    }
}
