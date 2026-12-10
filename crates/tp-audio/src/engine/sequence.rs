//! Sekwencja zakresów z różnych nagrań (linia szczegółowa, PLAN.md §13).
//!
//! Sekwencja to lista segmentów: zakres `[start, end)` w ramkach źródła (plik albo gotowy
//! strumień) i przerwa (cisza) po nim. [`SequenceLayout::build`] otwiera źródła w wątku
//! wołającym (błąd od razu, z numerem segmentu) i układa segmenty na wspólnej osi czasu –
//! **osi sekwencji** – w jednym formacie: częstotliwość = najwyższa z częstotliwości źródeł
//! (najwyżej 48 kHz), kanały = 2, jeśli któreś źródło jest stereo, inaczej 1. Segmenty w
//! innej częstotliwości są przeliczane (okienkowany sinc) w wątku wczytującym, w tle.
//!
//! Wszystkie czasy w API odtwarzacza dla sekwencji (pozycja, długość, `seek`, harmonogram)
//! są w ramkach osi sekwencji ([`SequenceLayout::sample_rate`]). Do kursora na widmie
//! nagrania służy [`SequenceLayout::locate`] (segment i ramka jego źródła).

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tp_core::schedule::{ms_to_frames, Schedule};
use tp_core::silence::{Segment, SegmentKind};

use super::reader::CUT_FADE_SECS;
use crate::decode::{AudioStream, DecodeError};

/// Najwyższa częstotliwość osi sekwencji (wyższe źródła są przeliczane w dół).
pub const MAX_SEQUENCE_RATE: u32 = 48_000;

/// Identyfikator źródła w obrębie jednej sekwencji (stały przy [`SequenceLayout::rebuild`]).
pub(crate) type SourceId = u32;

/// Strumień współdzielony przez segmenty sekwencji (np. [`crate::MemoryStream`]).
///
/// Segmenty z klonami tego samego `SharedStream` korzystają z jednego dekodera. Strumień
/// czyta tylko wątek wczytujący sekwencji.
#[derive(Clone)]
pub struct SharedStream(Arc<Mutex<Box<dyn AudioStream>>>);

impl SharedStream {
    pub fn new(stream: impl AudioStream + 'static) -> Self {
        Self::from_box(Box::new(stream))
    }

    pub fn from_box(stream: Box<dyn AudioStream>) -> Self {
        Self(Arc::new(Mutex::new(stream)))
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Box<dyn AudioStream>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn addr(&self) -> usize {
        Arc::as_ptr(&self.0).cast::<()>() as usize
    }
}

impl fmt::Debug for SharedStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SharedStream({:#x})", self.addr())
    }
}

/// Źródło segmentu sekwencji.
#[derive(Clone, Debug)]
pub enum SegmentSource {
    /// Plik dźwiękowy. Otwierany przy budowaniu układu (w wątku wołającym); segmenty z tej
    /// samej ścieżki dzielą dekoder.
    File(PathBuf),
    /// Gotowy strumień.
    Stream(SharedStream),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SourceKey {
    File(PathBuf),
    Stream(usize),
}

impl SegmentSource {
    pub(crate) fn key(&self) -> SourceKey {
        match self {
            Self::File(p) => SourceKey::File(p.clone()),
            Self::Stream(s) => SourceKey::Stream(s.addr()),
        }
    }
}

/// Segment sekwencji: zakres nagrania i przerwa po nim.
#[derive(Clone, Debug)]
pub struct SeqSegment {
    pub source: SegmentSource,
    /// Początek zakresu w ramkach źródła (włącznie).
    pub start: u64,
    /// Koniec zakresu w ramkach źródła (wyłącznie). Za końcem pliku – przycięty.
    pub end: u64,
    /// Cisza po segmencie w milisekundach (0 = następny segment od razu).
    pub gap_ms: u32,
    /// Stały identyfikator wpisu (np. id wiersza linii szczegółowej), używany przy
    /// [`crate::Player::set_sequence`] do odnalezienia grającego segmentu na nowej liście.
    /// 0 = brak – dopasowanie po źródle i zakresie.
    pub id: u64,
}

impl SeqSegment {
    /// Segment z pliku.
    pub fn file(path: impl Into<PathBuf>, start: u64, end: u64, gap_ms: u32) -> Self {
        Self {
            source: SegmentSource::File(path.into()),
            start,
            end,
            gap_ms,
            id: 0,
        }
    }

    /// Segment z gotowego strumienia.
    pub fn stream(stream: &SharedStream, start: u64, end: u64, gap_ms: u32) -> Self {
        Self {
            source: SegmentSource::Stream(stream.clone()),
            start,
            end,
            gap_ms,
            id: 0,
        }
    }

    pub fn with_id(mut self, id: u64) -> Self {
        self.id = id;
        self
    }
}

/// Miejsce w sekwencji.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqPos {
    /// Ramka osi sekwencji (`Time(0)` = początek).
    Time(u64),
    /// Ramka źródła segmentu nr `segment` (np. znacznik postawiony na linii szczegółowej);
    /// poza zakresem segmentu – przycięta do niego.
    Source { segment: usize, frame: u64 },
}

/// Błąd budowania sekwencji: którego segmentu dotyczy i co się stało.
#[derive(Debug)]
pub struct SequenceError {
    /// Indeks segmentu na liście przekazanej do budowania.
    pub segment: usize,
    pub error: DecodeError,
}

impl fmt::Display for SequenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "segment {}: {}", self.segment, self.error)
    }
}

impl std::error::Error for SequenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Otwarte źródło sekwencji.
#[derive(Clone)]
pub(crate) struct SourceSlot {
    pub key: SourceKey,
    pub id: SourceId,
    pub stream: SharedStream,
    pub rate: u32,
    pub channels: u16,
    pub frames: Option<u64>,
}

/// Segment ułożony na osi sekwencji.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeqEntry {
    /// Początek dźwięku na osi sekwencji.
    pub start: u64,
    /// Długość dźwięku w ramkach osi sekwencji.
    pub len: u64,
    /// Przerwa po segmencie w ramkach osi sekwencji.
    pub gap: u64,
    /// Zakres źródła (po przycięciu do długości pliku) i jego częstotliwość.
    pub source_start: u64,
    pub source_end: u64,
    pub source_rate: u32,
    /// [`SeqSegment::id`].
    pub id: u64,
    pub(crate) source: SourceId,
    /// Wyciszenie na początku/końcu (nie ma go, gdy segment jest ciągiem dalszym poprzedniego:
    /// to samo źródło, styk zakresów, przerwa 0).
    pub(crate) fade_in: bool,
    pub(crate) fade_out: bool,
}

impl SeqEntry {
    /// Koniec dźwięku (= początek przerwy).
    pub fn end(&self) -> u64 {
        // `assemble` pilnuje, by `start + len + gap` mieściło się w `u64`; nasycenie
        // to tylko zabezpieczenie (bez alokacji, wołane też w wątku audio).
        self.start.saturating_add(self.len)
    }

    /// Koniec przerwy (= początek następnego segmentu).
    pub fn gap_end(&self) -> u64 {
        self.end().saturating_add(self.gap)
    }

    /// Ramka źródła dla przesunięcia `off` (ramki osi sekwencji od początku segmentu).
    pub(crate) fn source_at(&self, off: u64, rate: u32) -> u64 {
        let off = off.min(self.len);
        let src = if self.source_rate == rate {
            off
        } else {
            mul_div_round(off, u64::from(self.source_rate), u64::from(rate))
        };
        self.source_start.saturating_add(src).min(self.source_end)
    }

    /// Przesunięcie (ramki osi sekwencji) dla ramki źródła.
    pub(crate) fn offset_of(&self, frame: u64, rate: u32) -> u64 {
        let f = frame.clamp(self.source_start, self.source_end) - self.source_start;
        let off = if self.source_rate == rate {
            f
        } else {
            mul_div_round(f, u64::from(rate), u64::from(self.source_rate))
        };
        off.min(self.len)
    }

    /// Ten sam wpis listy: po [`SeqSegment::id`], a bez id – po źródle i zakresie.
    fn same_entry(&self, other: &Self) -> bool {
        if self.id != 0 || other.id != 0 {
            return self.id == other.id;
        }
        (self.source, self.source_start, self.source_end)
            == (other.source, other.source_start, other.source_end)
    }
}

/// Gdzie na osi sekwencji jest dany czas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeqLocation {
    /// Segment, który gra, albo po którym trwa przerwa.
    pub segment: usize,
    /// Ramka źródła tego segmentu (w przerwie – koniec zakresu).
    pub source_frame: u64,
    /// Trwa przerwa po segmencie.
    pub in_gap: bool,
    /// Ramki osi sekwencji od początku segmentu.
    pub offset: u64,
}

/// Fragment osi sekwencji (do porównywania układów).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PieceKind {
    Sound(usize),
    Gap,
    End,
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    kind: PieceKind,
    end: u64,
}

/// Układ sekwencji: format, segmenty na osi sekwencji i otwarte źródła.
#[derive(Clone)]
pub struct SequenceLayout {
    sample_rate: u32,
    channels: u16,
    entries: Vec<SeqEntry>,
    len: u64,
    sources: Vec<SourceSlot>,
    next_id: SourceId,
}

impl fmt::Debug for SequenceLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SequenceLayout")
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .field("len", &self.len)
            .field("entries", &self.entries)
            .finish()
    }
}

fn mul_div_round(v: u64, num: u64, den: u64) -> u64 {
    let den = u128::from(den.max(1));
    let q = (u128::from(v) * u128::from(num) + den / 2) / den;
    // Wynik ponad `u64::MAX` (zakres z importu przy nieznanej długości nagrania) – nasycenie
    // zamiast obcięcia bitów.
    u64::try_from(q).unwrap_or(u64::MAX)
}

fn open_source(source: &SegmentSource, id: SourceId) -> Result<SourceSlot, DecodeError> {
    let stream = match source {
        SegmentSource::File(path) => SharedStream::from_box(crate::decode::open(path)?),
        SegmentSource::Stream(s) => s.clone(),
    };
    let info = stream.lock().info().clone();
    crate::decode::check_stream_params(info.sample_rate, usize::from(info.channels))?;
    Ok(SourceSlot {
        key: source.key(),
        id,
        stream,
        rate: info.sample_rate,
        channels: info.channels,
        frames: info.total_frames,
    })
}

impl SequenceLayout {
    /// Otwiera źródła (pliki – w wątku wołającym) i układa segmenty.
    pub fn build(segments: &[SeqSegment]) -> Result<Arc<Self>, SequenceError> {
        Self::assemble(segments, &[], 1, None)
    }

    /// Nowa lista segmentów z tymi samymi, już otwartymi źródłami (nowe pliki są otwierane
    /// tutaj). Format zostaje, chyba że nowe źródło wymaga wyższej częstotliwości albo
    /// stereo – wtedy [`Self::same_format`] zwraca `false`.
    pub fn rebuild(&self, segments: &[SeqSegment]) -> Result<Arc<Self>, SequenceError> {
        Self::assemble(
            segments,
            &self.sources,
            self.next_id,
            Some((self.sample_rate, self.channels)),
        )
    }

    fn assemble(
        segments: &[SeqSegment],
        known: &[SourceSlot],
        mut next_id: SourceId,
        format: Option<(u32, u16)>,
    ) -> Result<Arc<Self>, SequenceError> {
        let mut sources: Vec<SourceSlot> = Vec::new();
        let mut slot_of = Vec::with_capacity(segments.len());
        for (i, seg) in segments.iter().enumerate() {
            let key = seg.source.key();
            let idx = if let Some(p) = sources.iter().position(|s| s.key == key) {
                p
            } else {
                let slot = match known.iter().find(|s| s.key == key) {
                    Some(s) => s.clone(),
                    None => {
                        let s = open_source(&seg.source, next_id)
                            .map_err(|error| SequenceError { segment: i, error })?;
                        next_id += 1;
                        s
                    }
                };
                sources.push(slot);
                sources.len() - 1
            };
            slot_of.push(idx);
        }

        let need_rate = sources
            .iter()
            .map(|s| s.rate)
            .max()
            .unwrap_or(44_100)
            .min(MAX_SEQUENCE_RATE);
        let need_ch = sources.iter().map(|s| s.channels).max().unwrap_or(1).min(2);
        let (rate, channels) = match format {
            Some((r, c)) => (r.max(need_rate), c.max(need_ch)),
            None => (need_rate, need_ch),
        };

        let mut entries: Vec<SeqEntry> = Vec::with_capacity(segments.len());
        let mut t = 0u64;
        for (seg, &k) in segments.iter().zip(&slot_of) {
            let s = &sources[k];
            let limit = s.frames.unwrap_or(u64::MAX);
            let start = seg.start.min(limit);
            let end = seg.end.min(limit).max(start);
            let len = if s.rate == rate {
                end - start
            } else {
                mul_div_round(end - start, u64::from(rate), u64::from(s.rate))
            };
            // Suma długości bez przepełnienia (D2 z przeglądu Fazy 9): segment, który nie
            // mieści się na osi, jest przycinany do jej końca, więc `start + len + gap`
            // zawsze mieści się w `u64` (`end`, `gap_end` bez nasycania w praktyce).
            let room = u64::MAX - t;
            let len = len.min(room);
            let gap = ms_to_frames(seg.gap_ms, rate).min(room - len);
            entries.push(SeqEntry {
                start: t,
                len,
                gap,
                source_start: start,
                source_end: end,
                source_rate: s.rate,
                id: seg.id,
                source: s.id,
                fade_in: true,
                fade_out: true,
            });
            t += len + gap; // ≤ u64::MAX z przycięcia wyżej
        }
        for i in 1..entries.len() {
            let (a, b) = (entries[i - 1], entries[i]);
            if a.gap == 0
                && a.source == b.source
                && a.source_end == b.source_start
                && a.len > 0
                && b.len > 0
            {
                entries[i - 1].fade_out = false;
                entries[i].fade_in = false;
            }
        }
        Ok(Arc::new(Self {
            sample_rate: rate,
            channels,
            entries,
            len: t,
            sources,
            next_id,
        }))
    }

    /// Częstotliwość osi sekwencji (i wyjścia).
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Kanały wyjścia sekwencji (1 albo 2).
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Długość sekwencji (z przerwami) w ramkach osi sekwencji.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn duration_secs(&self) -> f64 {
        self.len as f64 / f64::from(self.sample_rate)
    }

    /// Segmenty w kolejności listy (ten sam indeks co w liście wejściowej).
    pub fn entries(&self) -> &[SeqEntry] {
        &self.entries
    }

    /// Taki sam format (częstotliwość i kanały) – zmianę listy da się zastosować w trakcie.
    pub fn same_format(&self, other: &Self) -> bool {
        self.sample_rate == other.sample_rate && self.channels == other.channels
    }

    /// Długość wyciszenia na granicach segmentów (ramki osi sekwencji).
    pub(crate) fn fade_frames(&self) -> u64 {
        (CUT_FADE_SECS * f64::from(self.sample_rate))
            .round()
            .max(1.0) as u64
    }

    pub(crate) fn source(&self, id: SourceId) -> Option<&SourceSlot> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub(crate) fn has_source(&self, id: SourceId) -> bool {
        self.source(id).is_some()
    }

    /// Indeks wpisu dla czasu `t` (ostatni wpis z początkiem ≤ t; wpisy o zerowej długości
    /// są pomijane, chyba że to koniec osi).
    fn index_at(&self, t: u64) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        Some(
            self.entries
                .partition_point(|e| e.start <= t)
                .saturating_sub(1),
        )
    }

    /// Segment i ramka źródła dla czasu `t` osi sekwencji (`None` – pusta sekwencja).
    pub fn locate(&self, t: u64) -> Option<SeqLocation> {
        let t = t.min(self.len);
        let i = self.index_at(t)?;
        let e = &self.entries[i];
        let offset = t - e.start;
        let in_gap = offset >= e.len && e.gap > 0;
        Some(SeqLocation {
            segment: i,
            source_frame: e.source_at(offset, self.sample_rate),
            in_gap,
            offset,
        })
    }

    /// Czas osi sekwencji dla miejsca.
    pub fn time_of(&self, pos: SeqPos) -> u64 {
        match pos {
            SeqPos::Time(t) => t.min(self.len),
            SeqPos::Source { segment, frame } => match self.entries.get(segment) {
                Some(e) => e
                    .start
                    .saturating_add(e.offset_of(frame, self.sample_rate))
                    .min(self.len),
                None => self.len,
            },
        }
    }

    /// Harmonogram silnika: dźwięk segmentów jako fragmenty, przerwy jako pauzy (dzięki
    /// temu „Pomiń pauzę” przeskakuje przerwę, a „następny/poprzedni fragment” – segmenty).
    pub fn schedule(&self) -> Schedule {
        let mut segs: Vec<Segment> = Vec::with_capacity(self.entries.len() * 2);
        for e in &self.entries {
            if e.len > 0 {
                segs.push(Segment {
                    kind: SegmentKind::Sound,
                    start: e.start,
                    end: e.end(),
                });
            }
            if e.gap > 0 {
                match segs.last_mut() {
                    Some(s) if s.kind == SegmentKind::Pause && s.end == e.end() => {
                        s.end = e.gap_end();
                    }
                    _ => segs.push(Segment {
                        kind: SegmentKind::Pause,
                        start: e.end(),
                        end: e.gap_end(),
                    }),
                }
            }
        }
        Schedule::from_segments(&segs, self.sample_rate, self.len, &[])
    }

    /// Fragment osi w czasie `t`.
    fn piece_at(&self, t: u64) -> Piece {
        let end = Piece {
            kind: PieceKind::End,
            end: u64::MAX,
        };
        if t >= self.len {
            return end;
        }
        let Some(i) = self.index_at(t) else {
            return end;
        };
        let e = &self.entries[i];
        if t < e.end() {
            Piece {
                kind: PieceKind::Sound(i),
                end: e.end(),
            }
        } else {
            Piece {
                kind: PieceKind::Gap,
                end: e.gap_end(),
            }
        }
    }

    /// Odpowiednik wpisu `i` na nowej liście (ten sam id, a bez id – to samo źródło i
    /// zakres; przy powtórzeniach – to samo wystąpienie po kolei).
    fn match_entry(&self, i: usize, new: &Self) -> Option<usize> {
        let e = &self.entries[i];
        let occ = self.entries[..i].iter().filter(|x| x.same_entry(e)).count();
        let found: Vec<usize> = new
            .entries
            .iter()
            .enumerate()
            .filter(|(_, x)| x.same_entry(e))
            .map(|(k, _)| k)
            .collect();
        found.get(occ).or(found.last()).copied()
    }

    /// Czas na nowej osi odpowiadający czasowi `t` tej osi: to samo miejsce (ta sama ramka
    /// źródła) w tym samym segmencie – także po zmianie kolejności albo zakresu segmentu
    /// (poza nowym zakresem – jego najbliższy brzeg). Gdy segmentu już nie ma – początek
    /// pierwszego z następnych, który został (albo koniec nowej sekwencji).
    pub fn map_time(&self, new: &Self, t: u64) -> u64 {
        let Some(loc) = self.locate(t) else {
            return 0;
        };
        let same_rate = self.sample_rate == new.sample_rate;
        let e = &self.entries[loc.segment];
        if let Some(j) = self.match_entry(loc.segment, new) {
            let n = &new.entries[j];
            if loc.offset < e.len || e.gap == 0 && loc.offset == e.len {
                let same_axis = same_rate
                    && n.source == e.source
                    && n.source_start == e.source_start
                    && n.source_rate == e.source_rate;
                let off = if same_axis {
                    loc.offset.min(n.len)
                } else {
                    n.offset_of(loc.source_frame, new.sample_rate)
                };
                return n.start.saturating_add(off);
            }
            let g = loc.offset - e.len;
            let g = if same_rate {
                g
            } else {
                mul_div_round(g, u64::from(new.sample_rate), u64::from(self.sample_rate))
            };
            return n.end().saturating_add(g.min(n.gap));
        }
        (loc.segment + 1..self.entries.len())
            .find_map(|k| self.match_entry(k, new))
            .map_or(new.len, |j| new.entries[j].start)
    }

    /// Czy na odcinku `[a, b)` tej osi nowy układ gra dokładnie to samo, przesunięte o `d`
    /// (wtedy zmianę listy można zastosować bez przerwy w dźwięku).
    pub(crate) fn same_content(&self, new: &Self, a: u64, b: u64, d: i64) -> bool {
        if !self.same_format(new) {
            return false;
        }
        let fade = self.fade_frames();
        // Co najmniej miejsce `a`: tam dźwięk przechodzi ze starej osi na nową.
        let b = b.max(a.saturating_add(1));
        let mut t = a;
        while t < b {
            let Some(nt) = t.checked_add_signed(d) else {
                return false;
            };
            let (p, q) = (self.piece_at(t), new.piece_at(nt));
            let same = match (p.kind, q.kind) {
                (PieceKind::Sound(i), PieceKind::Sound(j)) => {
                    let (e, f) = (&self.entries[i], &new.entries[j]);
                    // Ten sam początek źródła – zawartość segmentu na osi jest ta sama (koniec
                    // może się różnić, byle dalej niż zmieniany fragment).
                    let (o0, o1) = (t - e.start, p.end.min(b) - e.start);
                    e.source == f.source
                        && e.source_start == f.source_start
                        && e.source_rate == f.source_rate
                        && o0 == nt - f.start
                        && o1 <= f.len
                        && (o0 >= fade || e.fade_in == f.fade_in)
                        && (o1.saturating_add(fade) <= e.len.min(f.len)
                            || e.fade_out == f.fade_out && e.len == f.len)
                }
                (PieceKind::Gap, PieceKind::Gap) | (PieceKind::End, PieceKind::End) => true,
                _ => false,
            };
            if !same {
                return false;
            }
            let step = (p.end - t).min(q.end - nt);
            t = t.saturating_add(step);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryStream;

    fn stream(rate: u32, ch: u16, frames: usize) -> SharedStream {
        SharedStream::new(MemoryStream::new(
            vec![0.0f32; frames * usize::from(ch)],
            rate,
            ch,
        ))
    }

    #[test]
    fn uklad_format_i_mapowanie() {
        let a = stream(44_100, 2, 441_000);
        let b = stream(48_000, 1, 480_000);
        let segs = vec![
            SeqSegment::stream(&a, 44_100, 88_200, 500),
            SeqSegment::stream(&b, 0, 48_000, 0),
            SeqSegment::stream(&a, 88_200, 132_300, 0),
        ];
        let l = SequenceLayout::build(&segs).unwrap();
        assert_eq!((l.sample_rate(), l.channels()), (48_000, 2));
        let e = l.entries();
        assert_eq!(e[0].len, 48_000); // 1 s 44,1 kHz → 48 kHz
        assert_eq!(e[0].gap, 24_000);
        assert_eq!(e[1].start, 72_000);
        assert_eq!(e[2].start, 120_000);
        assert_eq!(l.len(), 168_000);
        // Segment 2 nie jest ciągiem dalszym segmentu 0 (inny poprzednik) – wyciszenia są.
        assert!(e[2].fade_in && e[0].fade_out);
        let loc = l.locate(30_000).unwrap();
        assert_eq!((loc.segment, loc.in_gap, loc.offset), (0, false, 30_000));
        assert_eq!(loc.source_frame, 44_100 + 27_563);
        assert!(l.locate(60_000).unwrap().in_gap);
        assert_eq!(
            l.time_of(SeqPos::Source {
                segment: 2,
                frame: 110_250
            }),
            120_000 + 24_000
        );
        // Harmonogram: przerwa jako pauza – „Pomiń pauzę” trafia w początek segmentu 1.
        let s = l.schedule();
        assert_eq!(s.len(), l.len());
        assert_eq!(s.skip_pause_target(50_000), Some(72_000));
        assert_eq!(s.next_sound_target(10), 72_000);

        // Zmiana kolejności: segment 0 na koniec.
        let moved = vec![segs[1].clone(), segs[2].clone(), segs[0].clone()];
        let m = l.rebuild(&moved).unwrap();
        assert!(l.same_format(&m));
        assert_eq!(m.entries()[2].start, 48_000 + 48_000);
        assert_eq!(l.map_time(&m, 1000), 96_000 + 1000);
        assert!(l.same_content(&m, 1000, 20_000, 96_000));
        assert!(l.same_content(&m, 1000, 60_000, 96_000)); // z przerwą po nim
        assert!(!l.same_content(&m, 1000, 80_000, 96_000)); // dalej: inny segment / koniec
                                                            // Ciągły segment: wyciszenia znikają.
        let cont = vec![
            SeqSegment::stream(&a, 0, 44_100, 0),
            SeqSegment::stream(&a, 44_100, 88_200, 0),
        ];
        let c = SequenceLayout::build(&cont).unwrap();
        assert!(!c.entries()[0].fade_out && !c.entries()[1].fade_in);
        assert_eq!(c.sample_rate(), 44_100);
        // Usunięty segment – początek następnego, który został.
        let removed = vec![segs[0].clone(), segs[2].clone()];
        let r = l.rebuild(&removed).unwrap();
        assert_eq!(l.map_time(&r, 80_000), r.entries()[1].start);
    }

    /// Strumień bez znanej długości (jak MP3 bez nagłówka długości).
    struct Unknown(crate::decode::StreamInfo);

    impl AudioStream for Unknown {
        fn info(&self) -> &crate::decode::StreamInfo {
            &self.0
        }
        fn read_chunk(&mut self, out: &mut Vec<f32>) -> Result<usize, DecodeError> {
            out.clear();
            Ok(0)
        }
        fn seek(&mut self, _frame: u64) -> Result<(), DecodeError> {
            Ok(())
        }
        fn position(&self) -> u64 {
            0
        }
    }

    /// Zakresy do `u64::MAX` przy nieznanej długości nagrania i przeliczaniu częstotliwości:
    /// suma długości nie przepełnia się (wcześniej panika w kompilacji testowej), oś kończy
    /// się na `u64::MAX`, a mapowanie czasu działa.
    #[test]
    fn dlugie_zakresy_bez_przepelnienia_sumy() {
        let info = crate::decode::StreamInfo {
            format: crate::AudioFormat::Mp3,
            backend: crate::Backend::Memory,
            sample_rate: 22_050,
            channels: 1,
            total_frames: None,
        };
        let a = SharedStream::new(Unknown(info));
        let b = stream(48_000, 1, 48_000);
        let huge = u64::MAX - 10;
        let segs = vec![
            SeqSegment::stream(&a, 0, huge, 600_000),
            SeqSegment::stream(&a, 1, huge, 600_000),
            SeqSegment::stream(&b, 0, 48_000, 0),
        ];
        let l = SequenceLayout::build(&segs).unwrap();
        assert_eq!(l.sample_rate(), 48_000);
        assert_eq!(l.len(), u64::MAX);
        for e in l.entries() {
            assert!(e.start <= e.end() && e.end() <= e.gap_end());
        }
        assert_eq!(l.entries()[0].end(), u64::MAX);
        assert_eq!(l.entries()[2].len, 0);
        let s = l.schedule();
        assert_eq!(s.len(), u64::MAX);
        assert!(l.locate(u64::MAX).is_some());
        assert_eq!(
            l.time_of(SeqPos::Source {
                segment: 1,
                frame: huge
            }),
            u64::MAX
        );
        let m = l.rebuild(&segs[1..]).unwrap();
        let _ = l.map_time(&m, u64::MAX - 1);
        assert!(!l.same_content(&m, u64::MAX - 1, u64::MAX, 0));
    }
}
