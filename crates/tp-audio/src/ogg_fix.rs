//! Ucięty plik OGG (P3-D1): ostatnia strona jest niepełna.
//!
//! Symphonia czyta strony OGG w całości (z sumą kontrolną). Gdy plik urywa się w środku
//! *pierwszej* strony z dźwiękiem (krótkie nagranie, przerwane kopiowanie), sonda kończy
//! się „unexpected end of file” i nie da się zagrać niczego. Przy dłuższych plikach
//! Symphonia sama kończy na ostatniej pełnej stronie.
//!
//! Naprawa w pamięci (plik na dysku się nie zmienia): z niepełnej strony zostają tylko
//! pełne pakiety, strona dostaje znacznik końca strumienia, nową pozycję (granule) i sumę
//! kontrolną. Pozycję liczymy w dwóch przejściach: najpierw strona z tymczasową, bardzo
//! dużą pozycją (nic nie jest obcinane), z której Symphonia poda długości pakietów, potem
//! właściwa pozycja = koniec poprzedniej strony + suma długości.

use std::ops::Range;

/// Pliki większe niż to nie są naprawiane (sonda zawodzi tylko, gdy ucięta jest pierwsza
/// strona z dźwiękiem, więc taki plik to nagłówki i jedna strona – zwykle kilka–kilkadziesiąt KB).
pub(crate) const MAX_REPAIR_BYTES: u64 = 64 << 20;

/// Tymczasowa pozycja strony w pierwszym przejściu – dużo większa niż suma pakietów
/// jednej strony, więc nic nie jest obcinane z końca.
pub(crate) const PROVISIONAL_GRANULE: u64 = 1 << 40;

const HEADER_LEN: usize = 27;

/// Niepełna ostatnia strona i to, co da się z niej uratować.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TruncatedTail {
    /// Początek niepełnej strony w pliku.
    cut: usize,
    /// Wartości segmentów pełnych pakietów.
    lacing: Vec<u8>,
    /// Zakres danych tych pakietów w pliku.
    body: Range<usize>,
    /// Pozycja (granule) ostatniej pełnej strony tego strumienia przed ucięciem.
    pub(crate) prev_granule: u64,
}

/// Szuka niepełnej ostatniej strony. `None` – plik nie jest ucięty w środku strony, jest
/// uszkodzony inaczej albo z niepełnej strony nie da się uratować żadnego pakietu.
pub(crate) fn find_truncated_tail(data: &[u8]) -> Option<TruncatedTail> {
    let mut pos = 0usize;
    let mut granules: Vec<(u32, u64)> = Vec::new();
    loop {
        if pos == data.len() {
            return None; // kończy się równo na granicy strony
        }
        let header = data.get(pos..pos + HEADER_LEN)?;
        if &header[..4] != b"OggS" || header[4] != 0 {
            return None;
        }
        let serial = u32::from_le_bytes(header[14..18].try_into().ok()?);
        let nseg = usize::from(header[26]);
        let lacing = data.get(pos + HEADER_LEN..pos + HEADER_LEN + nseg)?;
        let body_start = pos + HEADER_LEN + nseg;
        let body_len: usize = lacing.iter().map(|&l| usize::from(l)).sum();
        if body_start + body_len <= data.len() {
            let granule = u64::from_le_bytes(header[6..14].try_into().ok()?);
            if granule != u64::MAX {
                match granules.iter_mut().find(|(s, _)| *s == serial) {
                    Some(g) => g.1 = granule,
                    None => granules.push((serial, granule)),
                }
            }
            pos = body_start + body_len;
            continue;
        }
        // Niepełna strona: zostają segmenty do końca ostatniego pełnego pakietu.
        let available = data.len() - body_start;
        let mut sum = 0usize;
        let mut keep = None;
        for (i, &l) in lacing.iter().enumerate() {
            sum += usize::from(l);
            if sum > available {
                break;
            }
            if l < 255 {
                keep = Some((i + 1, sum));
            }
        }
        let (segments, bytes) = keep?;
        let prev_granule = granules
            .iter()
            .find(|(s, _)| *s == serial)
            .map_or(0, |g| g.1);
        return Some(TruncatedTail {
            cut: pos,
            lacing: lacing[..segments].to_vec(),
            body: body_start..body_start + bytes,
            prev_granule,
        });
    }
}

/// Plik z naprawioną ostatnią stroną: pozycja `granule`, `last` = znacznik końca strumienia.
pub(crate) fn repaired(data: &[u8], tail: &TruncatedTail, granule: u64, last: bool) -> Vec<u8> {
    let page_start = tail.cut;
    let mut out = Vec::with_capacity(page_start + HEADER_LEN + tail.lacing.len() + tail.body.len());
    out.extend_from_slice(&data[..page_start]);
    let mut header = [0u8; HEADER_LEN];
    header.copy_from_slice(&data[page_start..page_start + HEADER_LEN]);
    if last {
        header[5] |= 0x04;
    }
    header[6..14].copy_from_slice(&granule.to_le_bytes());
    header[22..26].fill(0);
    // `lacing` ma najwyżej tyle elementów, ile było w oryginalnej stronie (≤ 255).
    header[26] = tail.lacing.len() as u8;
    out.extend_from_slice(&header);
    out.extend_from_slice(&tail.lacing);
    out.extend_from_slice(&data[tail.body.clone()]);
    let crc = ogg_crc(&out[page_start..]);
    out[page_start + 22..page_start + 26].copy_from_slice(&crc.to_le_bytes());
    out
}

/// Suma kontrolna strony OGG (CRC-32, wielomian 0x04C11DB7, bez odbicia, start 0).
pub(crate) fn ogg_crc(page: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &b in page {
        crc ^= u32::from(b) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strona OGG z podanymi pakietami (każdy < 255 bajtów).
    fn page(serial: u32, seq: u32, granule: u64, flags: u8, packets: &[&[u8]]) -> Vec<u8> {
        let mut p = b"OggS".to_vec();
        p.push(0);
        p.push(flags);
        p.extend_from_slice(&granule.to_le_bytes());
        p.extend_from_slice(&serial.to_le_bytes());
        p.extend_from_slice(&seq.to_le_bytes());
        p.extend_from_slice(&[0; 4]);
        p.push(packets.len() as u8);
        p.extend(packets.iter().map(|x| x.len() as u8));
        for x in packets {
            p.extend_from_slice(x);
        }
        let crc = ogg_crc(&p);
        p[22..26].copy_from_slice(&crc.to_le_bytes());
        p
    }

    #[test]
    fn crc_zgodna_z_plikiem_testowym() {
        let data = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.ogg"),
        )
        .unwrap();
        // Pierwsza strona: 27 bajtów nagłówka + 1 segment + 30 bajtów.
        let mut first = data[..58].to_vec();
        let stored = u32::from_le_bytes(first[22..26].try_into().unwrap());
        first[22..26].fill(0);
        assert_eq!(ogg_crc(&first), stored);
    }

    #[test]
    fn ratuje_pelne_pakiety_z_niepelnej_strony() {
        let mut data = page(7, 0, 0, 0x02, &[b"naglowek"]);
        data.extend(page(7, 1, 500, 0, &[b"abc", b"defg"]));
        let full = page(7, 2, 900, 0, &[b"pakiet1", b"pakiet2", b"pakiet3"]);
        let cut_at = data.len();
        // Ucięte w środku trzeciego pakietu.
        data.extend_from_slice(&full[..full.len() - 3]);
        let tail = find_truncated_tail(&data).unwrap();
        assert_eq!(tail.cut, cut_at);
        assert_eq!(tail.lacing, vec![7, 7]);
        assert_eq!(tail.prev_granule, 500);

        let fixed = repaired(&data, &tail, 777, true);
        let expect = page(7, 2, 777, 0x04, &[b"pakiet1", b"pakiet2"]);
        assert_eq!(&fixed[..cut_at], &data[..cut_at]);
        assert_eq!(&fixed[cut_at..], &expect[..]);
    }

    #[test]
    fn plik_pelny_albo_bez_pelnego_pakietu_bez_naprawy() {
        let mut data = page(1, 0, 0, 0x02, &[b"x"]);
        data.extend(page(1, 1, 10, 0x04, &[b"yy"]));
        assert_eq!(find_truncated_tail(&data), None);
        // Ucięte w pierwszym pakiecie strony – nic do uratowania.
        let more = page(1, 2, 20, 0, &[b"zzzzzz"]);
        data.extend_from_slice(&more[..more.len() - 2]);
        assert_eq!(find_truncated_tail(&data), None);
        // Ucięty sam nagłówek strony.
        let mut data = page(1, 0, 0, 0x02, &[b"x"]);
        data.extend_from_slice(b"OggS\0");
        assert_eq!(find_truncated_tail(&data), None);
    }
}
