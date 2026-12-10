//! Rozpoznawanie ścieżek obrazu w kontenerach bez dekodowania (PLAN.md §2, decyzja 1:
//! tylko pliki dźwiękowe).
//!
//! Dekodery rozpoznają wideo tylko po znanych sobie kodekach: Symphonia – avc1, hvc1,
//! av01, vp08/vp09, mp4v; Media Foundation – strumienie, dla których ma typ. Plik z
//! obrazem MJPEG, PNG, H.263, ProRes itp. przemianowany na `.m4a` przeszedłby jako
//! dźwięk. Tu czytamy tylko nagłówki kontenera (kilka odczytów, bez danych nagrania):
//!
//! - MP4/MOV/3GP: ścieżka z `hdlr` = `vide`, `pict` albo `auxv` – dowolny kodek.
//!   Wyjątek: obrazy rozdziałów (ścieżka wskazana przez `tref`/`chap` innej ścieżki, np.
//!   okładki rozdziałów audiobooków i podcastów) – to nie jest film.
//! - ASF (WMA/WMV): obiekt właściwości strumienia typu wideo, JFIF albo „degradable JPEG”.
//!   Okładka w metadanych (`WM/Picture`) nie jest strumieniem i nie przeszkadza.
//! - OGG: strumień Theora/Daala albo wideo OGM na początku pliku.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// Najwięcej pudełek MP4 na jednym poziomie (ochrona przed złośliwymi plikami).
const MAX_BOXES: usize = 4096;
/// Najwięcej bajtów nagłówka ASF, które przeglądamy.
const MAX_ASF_HEADER: u64 = 64 << 20;
/// Najwięcej stron początkowych OGG, które przeglądamy.
const MAX_OGG_BOS_PAGES: usize = 64;

/// Czy plik zawiera ścieżkę obrazu (wideo). Nieznany kontener = `false`
/// (o reszcie decyduje dekoder).
pub(crate) fn has_video(path: &Path) -> io::Result<bool> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let mut head = [0u8; 16];
    let n = read_up_to(&mut f, &mut head)?;
    let head = &head[..n];
    if head.len() == 16 && head == ASF_HEADER {
        return asf_has_video(&mut f, len);
    }
    if head.len() >= 8 && MP4_TOP_BOXES.contains(&&head[4..8]) {
        return mp4_has_video(&mut f, len);
    }
    if head.starts_with(b"OggS") {
        return ogg_has_video(&mut f, len);
    }
    Ok(false)
}

fn read_up_to(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut done = 0;
    while done < buf.len() {
        match f.read(&mut buf[done..])? {
            0 => break,
            n => done += n,
        }
    }
    Ok(done)
}

fn read_at(f: &mut File, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
    f.seek(SeekFrom::Start(pos))?;
    read_up_to(f, buf)
}

// ---------------------------------------------------------------- MP4 / MOV / 3GP

/// Typy pudełek, którymi zaczyna się plik ISO BMFF / QuickTime.
const MP4_TOP_BOXES: &[&[u8]] = &[
    b"ftyp", b"styp", b"moov", b"mdat", b"free", b"skip", b"wide", b"pnot", b"uuid",
];

/// Obsługa ścieżki (`hdlr`) oznaczająca obraz.
const VISUAL_HANDLERS: &[[u8; 4]] = &[*b"vide", *b"pict", *b"auxv"];

#[derive(Clone, Copy)]
struct Mp4Box {
    kind: [u8; 4],
    /// Początek zawartości (za nagłówkiem).
    body: u64,
    /// Koniec pudełka.
    end: u64,
}

/// Nagłówki pudełek w zakresie `[start, end)` (bez czytania zawartości).
fn boxes(f: &mut File, start: u64, end: u64) -> io::Result<Vec<Mp4Box>> {
    let mut out = Vec::new();
    let mut pos = start;
    while pos + 8 <= end && out.len() < MAX_BOXES {
        let mut h = [0u8; 16];
        if read_at(f, pos, &mut h[..8])? < 8 {
            break;
        }
        let size32 = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
        let kind = [h[4], h[5], h[6], h[7]];
        let (header, size) = match size32 {
            0 => (8, end - pos),
            1 => {
                if pos + 16 > end || read_at(f, pos + 8, &mut h[8..16])? < 8 {
                    break;
                }
                (
                    16,
                    u64::from_be_bytes(h[8..16].try_into().unwrap_or([0; 8])),
                )
            }
            s => (8, u64::from(s)),
        };
        if size < header {
            break; // uszkodzony nagłówek – dalej nie da się iść
        }
        let box_end = pos.saturating_add(size).min(end);
        out.push(Mp4Box {
            kind,
            body: pos + header,
            end: box_end,
        });
        pos = box_end;
    }
    Ok(out)
}

struct Mp4Track {
    id: Option<u32>,
    handler: Option<[u8; 4]>,
    chapters: Vec<u32>,
}

fn mp4_has_video(f: &mut File, len: u64) -> io::Result<bool> {
    let mut tracks = Vec::new();
    for top in boxes(f, 0, len)? {
        if &top.kind != b"moov" {
            continue;
        }
        for trak in boxes(f, top.body, top.end)? {
            if &trak.kind == b"trak" {
                tracks.push(mp4_track(f, trak)?);
            }
        }
    }
    let chapters: Vec<u32> = tracks.iter().flat_map(|t| t.chapters.clone()).collect();
    Ok(tracks.iter().any(|t| {
        t.handler.is_some_and(|h| VISUAL_HANDLERS.contains(&h))
            && !t.id.is_some_and(|id| chapters.contains(&id))
    }))
}

fn mp4_track(f: &mut File, trak: Mp4Box) -> io::Result<Mp4Track> {
    let mut t = Mp4Track {
        id: None,
        handler: None,
        chapters: Vec::new(),
    };
    for b in boxes(f, trak.body, trak.end)? {
        match &b.kind {
            b"tkhd" => {
                let mut v = [0u8; 1];
                if read_at(f, b.body, &mut v)? == 1 {
                    // wersja 0: czasy 32-bitowe, wersja 1: 64-bitowe; potem track_ID.
                    let at = b.body + if v[0] == 1 { 20 } else { 12 };
                    let mut id = [0u8; 4];
                    if at + 4 <= b.end && read_at(f, at, &mut id)? == 4 {
                        t.id = Some(u32::from_be_bytes(id));
                    }
                }
            }
            b"tref" => {
                for r in boxes(f, b.body, b.end)? {
                    if &r.kind == b"chap" {
                        let n = ((r.end - r.body) / 4).min(256) as usize;
                        let mut ids = vec![0u8; n * 4];
                        let got = read_at(f, r.body, &mut ids)?;
                        let (words, _) = ids[..got].as_chunks::<4>();
                        t.chapters
                            .extend(words.iter().map(|c| u32::from_be_bytes(*c)));
                    }
                }
            }
            b"mdia" => {
                for m in boxes(f, b.body, b.end)? {
                    if &m.kind == b"hdlr" && m.body + 12 <= m.end {
                        // wersja i flagi (4), pre_defined (4), handler_type (4).
                        let mut h = [0u8; 4];
                        if read_at(f, m.body + 8, &mut h)? == 4 {
                            t.handler = Some(h);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(t)
}

// ---------------------------------------------------------------- ASF (WMA / WMV)

/// GUID w kolejności bajtów ASF (pierwsze trzy pola little-endian).
const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> [u8; 16] {
    let a = d1.to_le_bytes();
    let b = d2.to_le_bytes();
    let c = d3.to_le_bytes();
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5],
        d4[6], d4[7],
    ]
}

/// ASF_Header_Object.
const ASF_HEADER: [u8; 16] = guid(
    0x75B2_2630,
    0x668E,
    0x11CF,
    [0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C],
);
/// ASF_Stream_Properties_Object.
pub(crate) const ASF_STREAM_PROPERTIES: [u8; 16] = guid(
    0xB7DC_0791,
    0xA9B7,
    0x11CF,
    [0x8E, 0xE6, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65],
);
/// ASF_Video_Media.
pub(crate) const ASF_VIDEO_MEDIA: [u8; 16] = guid(
    0xBC19_EFC0,
    0x5B4D,
    0x11CF,
    [0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B],
);
/// ASF_JFIF_Media (obrazy JPEG).
pub(crate) const ASF_JFIF_MEDIA: [u8; 16] = guid(
    0xB61B_E100,
    0x5B4E,
    0x11CF,
    [0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B],
);
/// ASF_Degradable_JPEG_Media.
const ASF_DEGRADABLE_JPEG_MEDIA: [u8; 16] = guid(
    0x3590_7DE0,
    0xE415,
    0x11CF,
    [0xA9, 0x17, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B],
);

fn asf_has_video(f: &mut File, len: u64) -> io::Result<bool> {
    let mut h = [0u8; 24];
    if read_at(f, 0, &mut h)? < 24 {
        return Ok(false);
    }
    let size = u64::from_le_bytes(h[16..24].try_into().unwrap_or([0; 8]));
    let size = size.min(len).min(MAX_ASF_HEADER) as usize;
    let mut header = vec![0u8; size];
    let got = read_at(f, 0, &mut header)?;
    header.truncate(got);
    // Obiekty właściwości strumienia leżą w nagłówku albo (w rozszerzonych właściwościach)
    // w obiekcie rozszerzenia nagłówka – szukamy ich GUID w całym nagłówku. Za GUID i
    // rozmiarem (24 bajty) jest GUID typu strumienia.
    let mut i = 0;
    while i + 40 <= header.len() {
        if header[i..i + 16] == ASF_STREAM_PROPERTIES {
            let kind = &header[i + 24..i + 40];
            if kind == ASF_VIDEO_MEDIA
                || kind == ASF_JFIF_MEDIA
                || kind == ASF_DEGRADABLE_JPEG_MEDIA
            {
                return Ok(true);
            }
            i += 40;
        } else {
            i += 1;
        }
    }
    Ok(false)
}

// ---------------------------------------------------------------- OGG

/// Początki pakietu identyfikacyjnego strumieni obrazu w OGG.
const OGG_VIDEO_IDS: &[&[u8]] = &[b"\x80theora", b"\x80daala", b"\x01video"];

fn ogg_has_video(f: &mut File, len: u64) -> io::Result<bool> {
    // Strony początkowe (BOS) wszystkich strumieni są na początku pliku, przed danymi.
    let mut pos = 0u64;
    for _ in 0..MAX_OGG_BOS_PAGES {
        let mut h = [0u8; 27];
        if pos + 27 > len || read_at(f, pos, &mut h)? < 27 || &h[..4] != b"OggS" {
            break;
        }
        if h[5] & 0x02 == 0 {
            break; // pierwsza strona danych – koniec stron początkowych
        }
        let nseg = usize::from(h[26]);
        let mut lacing = vec![0u8; nseg];
        if read_at(f, pos + 27, &mut lacing)? < nseg {
            break;
        }
        let body_len: u64 = lacing.iter().map(|&l| u64::from(l)).sum();
        let mut first = [0u8; 8];
        let got = read_at(f, pos + 27 + nseg as u64, &mut first)?;
        let first = &first[..got.min(body_len as usize)];
        if OGG_VIDEO_IDS.iter().any(|id| first.starts_with(id)) {
            return Ok(true);
        }
        pos += 27 + nseg as u64 + body_len;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_asf_w_kolejnosci_bajtow_pliku() {
        assert_eq!(
            ASF_HEADER,
            [
                0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62,
                0xCE, 0x6C
            ]
        );
    }
}
