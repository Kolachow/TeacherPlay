//! Czytnik harmonogramu: ramki źródła w kolejności harmonogramu.
//!
//! Zamienia odcinki odtwarzania ([`tp_core::schedule::Item`]) na ciągły strumień próbek
//! (planarnie, 1–2 kanały): fragmenty źródła z dekodera, wstawiona cisza jako zera,
//! pominięcia jako przeskok dekodera. Na każdym cięciu (pominięta/skrócona pauza,
//! przejście do wstawionej ciszy) nakłada krótkie wyciszenie i narastanie, żeby nie
//! było trzasków.

use std::sync::Arc;

use tp_core::schedule::{ItemKind, Schedule};

use super::ranges::{RangePlan, Timeline};
use crate::decode::{AudioStream, DecodeError, MAX_SAMPLE_RATE, MIN_SAMPLE_RATE};

/// Najwięcej kanałów przetwarzania (stereo). Pliki wielokanałowe są miksowane do stereo.
pub(crate) const MAX_CHANNELS: usize = 2;

/// Długość wyciszenia na cięciach harmonogramu.
pub(crate) const CUT_FADE_SECS: f64 = 0.005;

/// Największa wartość próbki przekazywana dalej (pliki zmiennoprzecinkowe mogą mieć
/// zapas ponad 1,0; wartości rzędu 1e30 z uszkodzonego pliku są obcinane).
const MAX_SAMPLE_ABS: f32 = 16.0;

pub(crate) struct SchedReader {
    stream: Box<dyn AudioStream>,
    schedule: Arc<Schedule>,
    /// Odcinki czytane naprawdę: cały harmonogram albo tylko zakresy planu.
    timeline: Timeline,
    src_channels: usize,
    channels: usize,
    /// Czas harmonogramu następnej ramki.
    pos: u64,
    /// Bufor dekodera (przeplatany, kanały źródła).
    dec: Vec<f32>,
    dec_off: usize,
    dec_frames: usize,
    /// Ramka źródła odpowiadająca `dec[dec_off]`.
    dec_src: u64,
    /// Ramka źródła, na której dekoder zgłosił koniec.
    eof_at: Option<u64>,
    fade: u64,
    error: Option<DecodeError>,
    /// Częstotliwość dla całego silnika (wyjście, przenikania, time-stretch).
    sample_rate: u32,
}

impl SchedReader {
    pub(crate) fn new(stream: Box<dyn AudioStream>, schedule: Arc<Schedule>) -> Self {
        let info = stream.info();
        let src_channels = usize::from(info.channels.max(1));
        // `decode::open` odrzuca częstotliwości spoza zakresu (P3-W1). Strumień z innego
        // źródła (np. w pamięci) z 0 Hz albo 2 GHz nie może jednak wywrócić ani zawiesić
        // silnika: bufory przenikania, wyrównania, time-stretchu i wyjścia liczone są z tej
        // wartości – poza zakresem gra po prostu w złym tempie.
        let sample_rate = info.sample_rate.clamp(MIN_SAMPLE_RATE, MAX_SAMPLE_RATE);
        let fade = (CUT_FADE_SECS * f64::from(sample_rate)).round().max(1.0) as u64;
        Self {
            stream,
            timeline: Timeline::full(&schedule),
            schedule,
            src_channels,
            channels: src_channels.min(MAX_CHANNELS),
            sample_rate,
            pos: 0,
            dec: Vec::new(),
            dec_off: 0,
            dec_frames: 0,
            dec_src: 0,
            eof_at: None,
            fade,
            error: None,
        }
    }

    pub(crate) fn channels(&self) -> usize {
        self.channels
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub(crate) fn schedule(&self) -> &Arc<Schedule> {
        &self.schedule
    }

    /// Długość osi czytania (harmonogram albo plan zakresów).
    pub(crate) fn len(&self) -> u64 {
        self.timeline.len()
    }

    pub(crate) fn position(&self) -> u64 {
        self.pos
    }

    pub(crate) fn fade_frames(&self) -> u64 {
        self.fade
    }

    /// Ustawia czas następnej ramki (dekoder przewija się dopiero przy odczycie).
    pub(crate) fn seek(&mut self, t: u64) {
        self.pos = t.min(self.timeline.len());
    }

    /// Podmienia harmonogram (bez planu zakresów) i ustawia pozycję w nowym czasie (bufor
    /// dekodera zostaje).
    pub(crate) fn set_schedule(&mut self, schedule: Arc<Schedule>, pos: u64) {
        self.timeline = Timeline::full(&schedule);
        self.schedule = schedule;
        self.pos = pos.min(self.timeline.len());
    }

    /// Czyta tylko zakresy planu (czas planu) albo – `None` – cały harmonogram.
    pub(crate) fn set_plan(&mut self, plan: Option<&RangePlan>) {
        self.timeline = match plan {
            Some(p) => Timeline::planned(&self.schedule, p),
            None => Timeline::full(&self.schedule),
        };
        self.pos = self.pos.min(self.timeline.len());
    }

    /// Zapomina zdekodowany zapas (źródło zmieniło oś czasu, np. nowy układ sekwencji).
    pub(crate) fn forget_decoded(&mut self) {
        self.dec_frames = 0;
        self.dec_off = 0;
        self.eof_at = None;
    }

    /// Pierwszy błąd dekodera od ostatniego wywołania (fragment zastąpiono ciszą).
    pub(crate) fn take_error(&mut self) -> Option<DecodeError> {
        self.error.take()
    }

    /// Wpisuje do `out[c][at..at + n]` kolejne ramki harmonogramu. Zwraca liczbę ramek;
    /// mniej niż `n` tylko na końcu harmonogramu (reszty nie rusza).
    pub(crate) fn read(&mut self, out: &mut [Vec<f32>], at: usize, n: usize) -> usize {
        let mut done = 0;
        while done < n {
            let Some(idx) = self.timeline.item_index_at(self.pos) else {
                break;
            };
            let item = self.timeline.items()[idx];
            let off = self.pos - item.start;
            let take = ((item.len - off) as usize).min(n - done);
            match item.kind {
                ItemKind::Silence => {
                    for ch in out.iter_mut().take(self.channels) {
                        ch[at + done..at + done + take].fill(0.0);
                    }
                }
                ItemKind::Source { from } => {
                    self.read_source(from + off, out, at + done, take);
                    let cut_in = self.cut_before(idx);
                    let cut_out = self.cut_after(idx);
                    if cut_in || cut_out {
                        self.apply_fades(out, at + done, take, off, item.len, cut_in, cut_out);
                    }
                }
            }
            self.pos += take as u64;
            done += take;
        }
        done
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_fades(
        &self,
        out: &mut [Vec<f32>],
        at: usize,
        take: usize,
        off: u64,
        len: u64,
        cut_in: bool,
        cut_out: bool,
    ) {
        let f = self.fade;
        for k in 0..take {
            let o = off + k as u64;
            let mut g = 1.0f64;
            if cut_in && o < f {
                g *= raised_cosine((o as f64 + 0.5) / f as f64);
            }
            let rem = len - o;
            if cut_out && rem <= f {
                g *= raised_cosine((rem as f64 - 0.5) / f as f64);
            }
            if g < 1.0 {
                for ch in out.iter_mut().take(self.channels) {
                    ch[at + k] *= g as f32;
                }
            }
        }
    }

    /// Przed odcinkiem źródła jest cięcie (nie jest ciągiem dalszym poprzedniego).
    fn cut_before(&self, idx: usize) -> bool {
        let items = self.timeline.items();
        let Some(from) = items[idx].source_from() else {
            return false;
        };
        if idx == 0 {
            return from != 0;
        }
        let prev = &items[idx - 1];
        prev.source_from().is_none_or(|pf| pf + prev.len != from)
    }

    /// Po odcinku źródła jest cięcie.
    fn cut_after(&self, idx: usize) -> bool {
        let items = self.timeline.items();
        let item = &items[idx];
        let Some(from) = item.source_from() else {
            return false;
        };
        let end_src = from + item.len;
        match items.get(idx + 1) {
            None => end_src < self.timeline.source_frames(),
            Some(next) => next.source_from() != Some(end_src),
        }
    }

    /// Kopiuje `take` ramek źródła od ramki `src` (z miksowaniem kanałów).
    fn read_source(&mut self, src: u64, out: &mut [Vec<f32>], at: usize, take: usize) {
        let mut written = 0;
        while written < take {
            let want = src + written as u64;
            if self.eof_at.is_some_and(|e| want >= e) {
                self.zero(out, at + written, take - written);
                return;
            }
            let buffered = (self.dec_frames - self.dec_off) as u64;
            let in_buffer = want >= self.dec_src && want < self.dec_src + buffered;
            if !in_buffer {
                if !self.refill(want) {
                    self.zero(out, at + written, take - written);
                    return;
                }
                if want < self.dec_src {
                    // Dekoder zaczął za celem (niedokładny seek): luka jako cisza.
                    let gap = ((self.dec_src - want) as usize).min(take - written);
                    self.zero(out, at + written, gap);
                    written += gap;
                }
                continue;
            }
            if want > self.dec_src {
                // Pominięcie wewnątrz bufora.
                self.dec_off += (want - self.dec_src) as usize;
                self.dec_src = want;
            }
            let avail = (self.dec_frames - self.dec_off).min(take - written);
            self.copy_frames(out, at + written, avail);
            self.sanitize(out, at + written, avail);
            self.dec_off += avail;
            self.dec_src += avail as u64;
            written += avail;
        }
    }

    /// Dekoduje kolejny fragment, z którego da się odczytać ramkę `want` (krótkie skoki do
    /// przodu – czytanie dalej, dłuższe i wstecz – seek dekodera). `false` = koniec albo
    /// błąd (reszta prośby zostanie ciszą).
    fn refill(&mut self, want: u64) -> bool {
        let pos = self.stream.position();
        let forward_limit = u64::from(self.sample_rate()) / 2;
        let read_on = want >= pos && want - pos <= forward_limit;
        if !read_on {
            if let Err(e) = self.stream.seek(want) {
                self.error.get_or_insert(e);
                return false;
            }
        }
        let start = self.stream.position();
        match self.stream.read_chunk(&mut self.dec) {
            Ok(0) => {
                self.eof_at = Some(start.min(want));
                self.dec_frames = 0;
                self.dec_off = 0;
                false
            }
            Ok(frames) => {
                self.dec_frames = frames;
                self.dec_off = 0;
                self.dec_src = start;
                true
            }
            Err(e) => {
                self.error.get_or_insert(e);
                self.dec_frames = 0;
                self.dec_off = 0;
                false
            }
        }
    }

    /// Próbki z pliku trafiają dalej do time-stretchu (C++) i na urządzenie: NaN/inf
    /// (uszkodzony plik zmiennoprzecinkowy) → cisza, skrajne wartości ograniczone, żeby
    /// energia w FFT nie przekroczyła zakresu f32. Zwykły dźwięk (|x| ≤ 1) się nie zmienia.
    fn sanitize(&self, out: &mut [Vec<f32>], at: usize, n: usize) {
        for ch in out.iter_mut().take(self.channels) {
            for v in &mut ch[at..at + n] {
                if !v.is_finite() {
                    *v = 0.0;
                } else if v.abs() > MAX_SAMPLE_ABS {
                    *v = v.clamp(-MAX_SAMPLE_ABS, MAX_SAMPLE_ABS);
                }
            }
        }
    }

    fn zero(&self, out: &mut [Vec<f32>], at: usize, n: usize) {
        for ch in out.iter_mut().take(self.channels) {
            ch[at..at + n].fill(0.0);
        }
    }

    fn copy_frames(&self, out: &mut [Vec<f32>], at: usize, n: usize) {
        let sc = self.src_channels;
        let src = &self.dec[self.dec_off * sc..(self.dec_off + n) * sc];
        match (sc, self.channels) {
            (1, _) => out[0][at..at + n].copy_from_slice(src),
            (2, _) => {
                let (l, r) = out.split_at_mut(1);
                for ((fr, l), r) in src
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(&mut l[0][at..at + n])
                    .zip(&mut r[0][at..at + n])
                {
                    *l = fr[0];
                    *r = fr[1];
                }
            }
            _ => {
                // Wielokanałowe: przód L/R + środek (kanał 2) po -3 dB.
                let (l, r) = out.split_at_mut(1);
                for ((fr, l), r) in src
                    .chunks_exact(sc)
                    .zip(&mut l[0][at..at + n])
                    .zip(&mut r[0][at..at + n])
                {
                    let c = fr[2] * std::f32::consts::FRAC_1_SQRT_2;
                    *l = fr[0] + c;
                    *r = fr[1] + c;
                }
            }
        }
    }
}

/// 0 → 0, 1 → 1, gładko (połówka cosinusa).
fn raised_cosine(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    0.5 - 0.5 * (std::f64::consts::PI * x).cos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryStream;
    use tp_core::schedule::{PauseAction, PauseOverride};
    use tp_core::silence::{Segment, SegmentKind};

    const SR: u32 = 1000;

    /// Źródło mono: wartość próbki = numer ramki / 10 000 (łatwo sprawdzić, skąd pochodzi).
    fn ramp(frames: usize) -> Box<dyn AudioStream> {
        let s: Vec<f32> = (0..frames).map(|i| i as f32 / 10_000.0).collect();
        Box::new(MemoryStream::new(s, SR, 1).with_chunk_frames(64))
    }

    fn segments() -> Vec<Segment> {
        use SegmentKind::*;
        vec![
            Segment {
                kind: Sound,
                start: 0,
                end: 1000,
            },
            Segment {
                kind: Pause,
                start: 1000,
                end: 2000,
            },
            Segment {
                kind: Sound,
                start: 2000,
                end: 3000,
            },
        ]
    }

    fn read_all(r: &mut SchedReader) -> Vec<f32> {
        let mut out = vec![vec![0.0; 10_000]];
        let n = r.read(&mut out, 0, 10_000);
        out[0].truncate(n);
        out.swap_remove(0)
    }

    #[test]
    fn bez_modyfikacji_kopia_zrodla() {
        let s = Arc::new(Schedule::from_segments(&segments(), SR, 3000, &[]));
        let mut r = SchedReader::new(ramp(3000), s);
        let v = read_all(&mut r);
        assert_eq!(v.len(), 3000);
        for (i, x) in v.iter().enumerate() {
            assert_eq!(*x, i as f32 / 10_000.0);
        }
    }

    #[test]
    fn pominieta_pauza_skok_z_wyciszeniem() {
        let segs = segments();
        let ov = [PauseOverride::for_segment(&segs[1], PauseAction::Skip)];
        let s = Arc::new(Schedule::from_segments(&segs, SR, 3000, &ov));
        let mut r = SchedReader::new(ramp(3000), s);
        let fade = r.fade_frames() as usize; // 5 ramek przy 1 kHz
        let v = read_all(&mut r);
        assert_eq!(v.len(), 2000);
        // Środek fragmentów bez zmian.
        assert_eq!(v[500], 0.05);
        assert_eq!(v[1500], 0.25);
        // Ostatnia ramka przed cięciem i pierwsza po nim wyciszone.
        assert!(v[999] < 0.0999 * 0.2);
        assert!(v[1000] < 0.2 * 0.2);
        assert_eq!(v[999 - fade], (999 - fade) as f32 / 10_000.0);
        assert_eq!(v[1000 + fade], (2000 + fade) as f32 / 10_000.0);
    }

    #[test]
    fn wydluzona_pauza_wstawia_cisze() {
        let segs = segments();
        let ov = [PauseOverride::for_segment(
            &segs[1],
            PauseAction::Length { ms: 1500 },
        )];
        let s = Arc::new(Schedule::from_segments(&segs, SR, 3000, &ov));
        let mut r = SchedReader::new(ramp(3000), s);
        let v = read_all(&mut r);
        assert_eq!(v.len(), 3500);
        assert_eq!(v[1500], 0.15); // oryginalna pauza
        assert!(v[2100..2500].iter().all(|&x| x == 0.0)); // wstawiona cisza
        assert_eq!(v[3000], 0.25); // fragment po pauzie
    }

    #[test]
    fn odczyt_po_kawalku_i_seek() {
        let segs = segments();
        let ov = [PauseOverride::for_segment(
            &segs[1],
            PauseAction::Length { ms: 300 },
        )];
        let s = Arc::new(Schedule::from_segments(&segs, SR, 3000, &ov));
        let mut whole = SchedReader::new(ramp(3000), s.clone());
        let expected = read_all(&mut whole);
        // Te same dane czytane kawałkami nieregularnej długości.
        let mut r = SchedReader::new(ramp(3000), s.clone());
        let mut out = vec![vec![0.0; 2300]];
        let mut at = 0;
        for n in [7usize, 300, 1, 999, 64, 2000] {
            at += r.read(&mut out, at, n.min(2300 - at));
        }
        assert_eq!(at, 2300);
        assert_eq!(out[0], expected);
        // Seek w środek i dalej.
        r.seek(1250);
        let mut out = vec![vec![0.0; 100]];
        assert_eq!(r.read(&mut out, 0, 100), 100);
        assert_eq!(&out[0][..], &expected[1250..1350]);
    }

    #[test]
    fn stereo_i_wielokanalowe() {
        let st: Vec<f32> = (0..200).flat_map(|i| [i as f32, -(i as f32)]).collect();
        let mut r = SchedReader::new(
            Box::new(MemoryStream::new(st, SR, 2)),
            Arc::new(Schedule::identity(200, SR)),
        );
        let mut out = vec![vec![0.0; 200], vec![0.0; 200]];
        assert_eq!(r.read(&mut out, 0, 200), 200);
        assert_eq!((out[0][10], out[1][10]), (10.0, -10.0));

        let six: Vec<f32> = (0..100)
            .flat_map(|_| [1.0, 2.0, 1.0, 0.0, 0.0, 0.0])
            .collect();
        let mut r = SchedReader::new(
            Box::new(MemoryStream::new(six, SR, 6)),
            Arc::new(Schedule::identity(100, SR)),
        );
        assert_eq!(r.channels(), 2);
        assert_eq!(r.read(&mut out, 0, 100), 100);
        let c = std::f32::consts::FRAC_1_SQRT_2;
        assert!((out[0][5] - (1.0 + c)).abs() < 1e-6 && (out[1][5] - (2.0 + c)).abs() < 1e-6);
    }

    #[test]
    fn krotszy_plik_niz_harmonogram_daje_cisze() {
        let s = Arc::new(Schedule::identity(500, SR));
        let mut r = SchedReader::new(ramp(300), s);
        let v = read_all(&mut r);
        assert_eq!(v.len(), 500);
        assert_eq!(v[299], 0.0299);
        assert!(v[300..].iter().all(|&x| x == 0.0));
    }
}
