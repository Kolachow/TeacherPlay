//! Pliki uszkodzone, nietypowe i wideo w kontenerach dźwiękowych (przegląd 3: P3-W1,
//! P3-W2, P3-D1, P3-D2). Pliki tworzone w katalogu tymczasowym z `tests/fixtures/tone.*`
//! albo od zera; wideo tylko jako minimalne ścieżki dopisane do nagłówków.

use std::f64::consts::PI;
use std::num::{NonZeroU32, NonZeroU8};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tp_audio::{
    decode_all, open, probe, probe_kind, read_to_end, DecodeError, MediaKind, MemoryStream,
    PeakCache, Renderer,
};
use tp_core::schedule::Schedule;

const SR: u32 = 44_100;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Katalog tymczasowy testu (usuwany na końcu przez [`TempDir`]).
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("tp-audio-robust-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, data).unwrap();
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// WAV PCM 16 bit z dowolnymi (także błędnymi) polami nagłówka.
fn wav(rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let data_len = frames * usize::from(channels) * 2;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&rate.wrapping_mul(u32::from(channels) * 2).to_le_bytes());
    v.extend_from_slice(&(channels * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data_len as u32).to_le_bytes());
    for i in 0..frames {
        let s = ((i as f64 * 0.05).sin() * 8000.0) as i16;
        for _ in 0..channels {
            v.extend_from_slice(&s.to_le_bytes());
        }
    }
    v
}

/// OGG/Vorbis: ton 440 Hz z lekkim szumem (mono, 44,1 kHz) – dłuższy niż plik testowy,
/// wiele stron (sam sinus koduje się tak dobrze, że prawie cały plik to nagłówki).
fn vorbis(secs: f64) -> Vec<u8> {
    let n = (secs * f64::from(SR)) as usize;
    let mut seed = 1u32;
    let x: Vec<f32> = (0..n)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = ((seed >> 9) as f32 / (1u32 << 23) as f32 - 0.5) * 0.05;
            (0.3 * (2.0 * PI * 440.0 * i as f64 / f64::from(SR)).sin()) as f32 + noise
        })
        .collect();
    let mut enc = vorbis_enc::EncoderBuilder::new(
        NonZeroU32::new(SR).unwrap(),
        NonZeroU8::new(1).unwrap(),
        Vec::new(),
    )
    .build()
    .unwrap();
    for c in x.chunks(4096) {
        enc.encode_audio_block([c]).unwrap();
    }
    enc.finish().unwrap()
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

fn codec_message(e: DecodeError) -> String {
    match e {
        DecodeError::Codec(m) => m,
        other => panic!("oczekiwano DecodeError::Codec, jest {other:?}"),
    }
}

// ------------------------------------------------------------------ P3-W1

/// Częstotliwość z nagłówka spoza 1–768 kHz: czytelny błąd otwarcia (wcześniej 0/1 Hz
/// wywracały proces w Signalsmith, 2 GHz zawieszało przygotowanie odtwarzania).
#[test]
fn czestotliwosc_spoza_zakresu_odrzucona_przy_otwarciu() {
    let dir = TempDir::new("rate");
    let t0 = Instant::now();
    for rate in [0u32, 1, 999, 768_001, 2_000_000_000] {
        let path = dir.write(&format!("rate{rate}.wav"), &wav(rate, 1, 1000));
        let msg = codec_message(open(&path).err().expect("plik powinien być odrzucony"));
        assert!(msg.contains("sample rate"), "{rate} Hz: {msg}");
        assert!(PeakCache::analyze_file(&path).is_err(), "{rate} Hz");
        assert_eq!(probe_kind(&path), MediaKind::Unsupported, "{rate} Hz");
    }
    for (rate, channels) in [(1_000u32, 1u16), (8_000, 8), (96_000, 3), (768_000, 2)] {
        let path = dir.write(&format!("ok{rate}.wav"), &wav(rate, channels, 4000));
        let info = probe(&path).unwrap_or_else(|e| panic!("{rate} Hz: {e}"));
        assert_eq!((info.sample_rate, info.channels), (rate, channels));
    }
    assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", t0.elapsed());
}

/// Obrona w głębi: strumień spoza `open` (np. w pamięci) z nierealną częstotliwością albo
/// próbkami NaN/1e30 nie wywraca ani nie zawiesza time-stretchu (kod C++), a wyjście jest
/// skończone.
#[test]
fn time_stretch_odporny_na_zle_dane_strumienia() {
    let t0 = Instant::now();
    for rate in [0u32, 1, 2_000_000_000] {
        let x: Vec<f32> = (0..20_000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let n = x.len() as u64;
        let mut r = Renderer::new(
            Box::new(MemoryStream::new(x, rate, 1)),
            Arc::new(Schedule::identity(n, rate.max(1))),
        );
        let mut out = vec![vec![0.0f32; 1024]];
        for tempo in [0.75, 2.0, 0.25] {
            r.set_tempo(tempo);
            for _ in 0..4 {
                let c = r.render(&mut out, 1024);
                assert!(out[0][..c.frames].iter().all(|v| v.is_finite()));
            }
        }
    }
    // Uszkodzony plik zmiennoprzecinkowy: NaN, nieskończoność, wartości rzędu 1e30.
    let mut x: Vec<f32> = (0..SR as usize)
        .map(|i| (i as f32 * 0.06).sin() * 0.5)
        .collect();
    for (k, v) in x.iter_mut().enumerate().skip(5000).step_by(97) {
        *v = match k % 3 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            _ => 1e30,
        };
    }
    let n = x.len() as u64;
    let mut r = Renderer::new(
        Box::new(MemoryStream::new(x, SR, 1)),
        Arc::new(Schedule::identity(n, SR)),
    );
    r.set_tempo(0.75);
    r.seek(0);
    let mut out = vec![vec![0.0f32; 1024]];
    loop {
        let c = r.render(&mut out, 1024);
        assert!(
            out[0][..c.frames]
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 64.0),
            "wyjście nieskończone albo skrajne"
        );
        if c.frames == 0 || c.end {
            break;
        }
    }
    assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", t0.elapsed());
}

// ------------------------------------------------------------------ P3-W2

/// 2000 bajtów śmieci w 1/3 pliku (jak w uprzęży przeglądu).
fn corrupt_middle(data: &[u8]) -> Vec<u8> {
    let mut d = data.to_vec();
    let a = d.len() / 3;
    let b = (a + 2000).min(d.len());
    for (k, x) in d[a..b].iter_mut().enumerate() {
        *x = (k * 37 % 251) as u8;
    }
    d
}

/// Uszkodzony środek nie blokuje otwarcia, odczytu ani analizy w żadnym z 6 formatów;
/// w M4A zły pakiet AAC (wcześniej „unsupported feature: aac: program config” przerywał
/// analizę) jest zastępowany ciszą tej samej długości – oś czasu się nie przesuwa.
#[test]
fn uszkodzony_srodek_nie_blokuje_otwarcia() {
    let dir = TempDir::new("corrupt");
    let mut files: Vec<(String, Vec<u8>)> = ["mp3", "wav", "flac", "m4a"]
        .iter()
        .map(|e| {
            (
                format!("tone.{e}"),
                std::fs::read(fixture(&format!("tone.{e}"))).unwrap(),
            )
        })
        .collect();
    if cfg!(windows) {
        files.push((
            "tone.wma".into(),
            std::fs::read(fixture("tone.wma")).unwrap(),
        ));
    }
    // OGG testowy ma jedną stronę z dźwiękiem; tu dłuższy, żeby uszkodzenie trafiło w dane.
    files.push(("long.ogg".into(), vorbis(4.0)));

    for (name, data) in &files {
        let ext = name.rsplit('.').next().unwrap();
        let orig = dir.write(name, data);
        let bad = dir.write(&format!("corrupt.{ext}"), &corrupt_middle(data));
        let original = decode_all(&orig).unwrap();
        let mut s = open(&bad).unwrap_or_else(|e| panic!("{name}: open: {e}"));
        let damaged = read_to_end(s.as_mut()).unwrap_or_else(|e| panic!("{name}: odczyt: {e}"));
        let cache =
            PeakCache::analyze_file(&bad).unwrap_or_else(|e| panic!("{name}: analiza: {e}"));
        assert_eq!(cache.total_frames() as usize, damaged.frames(), "{name}");
        eprintln!(
            "{name}: {} z {} ramek po uszkodzeniu",
            damaged.frames(),
            original.frames()
        );
        assert!(damaged.frames() > 0, "{name}");
        assert!(damaged.samples.iter().all(|v| v.is_finite()), "{name}");
    }

    // M4A: ta sama długość i identyczny dźwięk za uszkodzeniem (0,9–1,2 s tonu).
    let orig = decode_all(&dir.0.join("tone.m4a")).unwrap();
    let bad = decode_all(&dir.0.join("corrupt.m4a")).unwrap();
    assert_eq!(
        bad.frames(),
        orig.frames(),
        "cisza zamiast złych pakietów AAC"
    );
    let tail = (0.9 * f64::from(SR)) as usize..(1.2 * f64::from(SR)) as usize;
    let d = max_diff(&bad.samples[tail.clone()], &orig.samples[tail]);
    assert!(d < 1e-4, "dźwięk za uszkodzeniem przesunięty (różnica {d})");
    let head = 0..(0.3 * f64::from(SR)) as usize;
    assert!(max_diff(&bad.samples[head.clone()], &orig.samples[head]) < 1e-6);
}

// ------------------------------------------------------------------ P3-D1

/// Ucięty OGG (koniec w środku jedynej strony z dźwiękiem) otwiera się i gra do miejsca
/// ucięcia: te same próbki co w pełnym pliku, długość = to, co da się zdekodować,
/// przewijanie zgodne z odczytem po kolei. Ucięcie w nagłówkach – czytelny błąd.
#[test]
fn uciety_ogg_gra_do_miejsca_uciecia() {
    let dir = TempDir::new("trunc-ogg");
    let data = std::fs::read(fixture("tone.ogg")).unwrap();
    let full = decode_all(&fixture("tone.ogg")).unwrap();

    let path = dir.write("trunc95.ogg", &data[..data.len() * 95 / 100]);
    let mut s = open(&path).unwrap_or_else(|e| panic!("ucięty OGG: {e}"));
    let total = s.info().total_frames.expect("długość po naprawie");
    let got = read_to_end(s.as_mut()).unwrap();
    eprintln!(
        "ucięty OGG: {} z {} ramek ({:.2} s)",
        got.frames(),
        full.frames(),
        got.duration_secs()
    );
    assert_eq!(got.frames() as u64, total);
    assert!(got.duration_secs() > 1.0, "{} s", got.duration_secs());
    assert!(got.frames() < full.frames());
    let n = got.frames();
    assert!(max_diff(&got.samples, &full.samples[..n]) < 1e-6);
    assert_eq!(
        PeakCache::analyze_file(&path).unwrap().total_frames(),
        total
    );

    // Przewinięcie (0,75 s i 1,1 s) daje to samo co odczyt po kolei w tym miejscu – także
    // w naprawionej stronie.
    for secs in [0.75, 1.1] {
        let mut s = open(&path).unwrap();
        let at = (secs * f64::from(SR)) as usize;
        s.seek(at as u64).unwrap();
        let mut buf = Vec::new();
        let k = s.read_chunk(&mut buf).unwrap();
        assert!(k > 0);
        let d = max_diff(&buf, &full.samples[at..at + k]);
        assert!(d < 1e-6, "przewinięcie do {secs} s: różnica {d}");
    }

    // Dłuższe nagranie ucięte w środku pierwszej strony z dźwiękiem.
    let long = vorbis(3.0);
    let path = dir.write("long-trunc.ogg", &long[..long.len() * 15 / 100]);
    let got = decode_all(&path).unwrap_or_else(|e| panic!("długi ucięty OGG: {e}"));
    assert!(got.frames() > 0);

    // Ucięte nagłówki: nie ma czego grać – błąd, bez paniki.
    let path = dir.write("trunc30.ogg", &data[..data.len() * 30 / 100]);
    assert!(open(&path).is_err());
    assert_eq!(probe_kind(&path), MediaKind::Unsupported);
}

// ------------------------------------------------------------------ P3-D2

fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut v = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(kind);
    v.extend_from_slice(payload);
    v
}

fn full_box(kind: &[u8; 4], flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut p = flags.to_be_bytes().to_vec(); // wersja 0 + flagi
    p.extend_from_slice(payload);
    bx(kind, &p)
}

/// Pudełka (typ, początek, koniec) w zakresie.
fn children(d: &[u8], start: usize, end: usize) -> Vec<([u8; 4], usize, usize)> {
    let mut out = Vec::new();
    let mut p = start;
    while p + 8 <= end {
        let size = u32::from_be_bytes(d[p..p + 4].try_into().unwrap()) as usize;
        out.push((d[p + 4..p + 8].try_into().unwrap(), p, p + size));
        p += size;
    }
    out
}

/// Minimalna ścieżka obrazu: `hdlr` = `vide`, wpis próbki `codec` (np. `jpeg` – MJPEG,
/// którego Symphonia nie zna), bez próbek.
fn video_trak(id: u32, codec: &[u8; 4]) -> Vec<u8> {
    let mut tkhd = vec![0u8; 80];
    tkhd[8..12].copy_from_slice(&id.to_be_bytes());
    tkhd[76..80].copy_from_slice(&(240u32 << 16).to_be_bytes());
    let mdhd = [&[0u8; 8][..], &1000u32.to_be_bytes(), &[0u8; 8]].concat();
    let mut hdlr = vec![0u8; 4];
    hdlr.extend_from_slice(b"vide");
    hdlr.extend_from_slice(&[0; 12]);
    hdlr.extend_from_slice(b"VideoHandler\0");
    let mut entry = vec![0u8; 78];
    entry[7] = 1; // data_reference_index
    entry[24..26].copy_from_slice(&320u16.to_be_bytes());
    entry[26..28].copy_from_slice(&240u16.to_be_bytes());
    entry[28..32].copy_from_slice(&0x0048_0000u32.to_be_bytes());
    entry[32..36].copy_from_slice(&0x0048_0000u32.to_be_bytes());
    entry[40..42].copy_from_slice(&1u16.to_be_bytes());
    entry[74..76].copy_from_slice(&24u16.to_be_bytes());
    entry[76..78].copy_from_slice(&0xFFFFu16.to_be_bytes());
    let stsd = full_box(
        b"stsd",
        0,
        &[&1u32.to_be_bytes()[..], &bx(codec, &entry)].concat(),
    );
    let stbl = bx(
        b"stbl",
        &[
            stsd,
            full_box(b"stts", 0, &0u32.to_be_bytes()),
            full_box(b"stsc", 0, &0u32.to_be_bytes()),
            full_box(b"stsz", 0, &[0u8; 8]),
            full_box(b"stco", 0, &0u32.to_be_bytes()),
        ]
        .concat(),
    );
    let dinf = bx(
        b"dinf",
        &full_box(
            b"dref",
            0,
            &[&1u32.to_be_bytes()[..], &full_box(b"url ", 1, &[])].concat(),
        ),
    );
    let minf = bx(
        b"minf",
        &[full_box(b"vmhd", 1, &[0u8; 8]), dinf, stbl].concat(),
    );
    let mdia = bx(
        b"mdia",
        &[
            full_box(b"mdhd", 0, &mdhd),
            full_box(b"hdlr", 0, &hdlr),
            minf,
        ]
        .concat(),
    );
    bx(b"trak", &[full_box(b"tkhd", 7, &tkhd), mdia].concat())
}

/// `tone.m4a` z dopisaną ścieżką obrazu (id 2); `chapters` – ścieżka dźwięku wskazuje ją
/// jako obrazy rozdziałów (`tref`/`chap`). `moov` jest w pliku za `mdat`, więc przesunięcia
/// danych się nie zmieniają.
fn m4a_with_video(codec: &[u8; 4], chapters: bool) -> Vec<u8> {
    let d = std::fs::read(fixture("tone.m4a")).unwrap();
    let (_, ms, me) = children(&d, 0, d.len())
        .into_iter()
        .find(|(k, _, _)| k == b"moov")
        .unwrap();
    assert_eq!(me, d.len(), "moov na końcu pliku");
    let mut moov = Vec::new();
    for (kind, s, e) in children(&d, ms + 8, me) {
        if &kind == b"trak" && chapters {
            let tref = bx(b"tref", &bx(b"chap", &2u32.to_be_bytes()));
            moov.extend(bx(b"trak", &[&d[s + 8..e], &tref[..]].concat()));
        } else {
            moov.extend_from_slice(&d[s..e]);
        }
    }
    moov.extend(video_trak(2, codec));
    [&d[..ms], &bx(b"moov", &moov)[..]].concat()
}

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> [u8; 16] {
    let (a, b, c) = (d1.to_le_bytes(), d2.to_le_bytes(), d3.to_le_bytes());
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5],
        d4[6], d4[7],
    ]
}

const ASF_STREAM_PROPERTIES: [u8; 16] = guid(
    0xB7DC_0791,
    0xA9B7,
    0x11CF,
    [0x8E, 0xE6, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65],
);
const ASF_VIDEO_MEDIA: [u8; 16] = guid(
    0xBC19_EFC0,
    0x5B4D,
    0x11CF,
    [0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B],
);
const ASF_JFIF_MEDIA: [u8; 16] = guid(
    0xB61B_E100,
    0x5B4E,
    0x11CF,
    [0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B],
);
const ASF_NO_ERROR_CORRECTION: [u8; 16] = guid(
    0x20FB_5700,
    0x5B55,
    0x11CF,
    [0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B],
);

/// `tone.wma` z dopisanym do nagłówka strumieniem obrazu (nr 5, bez pakietów danych).
fn wma_with_stream(kind: [u8; 16]) -> Vec<u8> {
    let d = std::fs::read(fixture("tone.wma")).unwrap();
    let type_specific: Vec<u8> = if kind == ASF_VIDEO_MEDIA {
        let mut t = Vec::new();
        t.extend_from_slice(&320u32.to_le_bytes());
        t.extend_from_slice(&240u32.to_le_bytes());
        t.push(2);
        t.extend_from_slice(&40u16.to_le_bytes());
        let mut bih = vec![0u8; 40];
        bih[0..4].copy_from_slice(&40u32.to_le_bytes());
        bih[4..8].copy_from_slice(&320u32.to_le_bytes());
        bih[8..12].copy_from_slice(&240u32.to_le_bytes());
        bih[12..14].copy_from_slice(&1u16.to_le_bytes());
        bih[14..16].copy_from_slice(&24u16.to_le_bytes());
        bih[16..20].copy_from_slice(b"MJPG");
        t.extend(bih);
        t
    } else {
        [&320u32.to_le_bytes()[..], &240u32.to_le_bytes(), &[0u8; 4]].concat()
    };
    let mut obj = Vec::new();
    obj.extend_from_slice(&ASF_STREAM_PROPERTIES);
    obj.extend_from_slice(&0u64.to_le_bytes()); // rozmiar – niżej
    obj.extend_from_slice(&kind);
    obj.extend_from_slice(&ASF_NO_ERROR_CORRECTION);
    obj.extend_from_slice(&0u64.to_le_bytes());
    obj.extend_from_slice(&(type_specific.len() as u32).to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes());
    obj.extend_from_slice(&5u16.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes());
    obj.extend(type_specific);
    let len = obj.len() as u64;
    obj[16..24].copy_from_slice(&len.to_le_bytes());

    let header_size = u64::from_le_bytes(d[16..24].try_into().unwrap());
    let count = u32::from_le_bytes(d[24..28].try_into().unwrap());
    let mut out = d[..30].to_vec();
    out[16..24].copy_from_slice(&(header_size + len).to_le_bytes());
    out[24..28].copy_from_slice(&(count + 1).to_le_bytes());
    out.extend(obj);
    out.extend_from_slice(&d[30..]);
    out
}

fn ogg_crc(page: &[u8]) -> u32 {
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

/// `tone.ogg` z dodatkowym strumieniem Theora (sama strona początkowa).
fn ogg_with_theora() -> Vec<u8> {
    let mut packet = b"\x80theora".to_vec();
    packet.extend_from_slice(&[3, 2, 1, 0, 20, 0, 15]);
    packet.resize(42, 0);
    let mut page = b"OggS\0\x02".to_vec();
    page.extend_from_slice(&0u64.to_le_bytes());
    page.extend_from_slice(&0x7777u32.to_le_bytes());
    page.extend_from_slice(&0u32.to_le_bytes());
    page.extend_from_slice(&[0; 4]);
    page.push(1);
    page.push(packet.len() as u8);
    page.extend(packet);
    let crc = ogg_crc(&page);
    page[22..26].copy_from_slice(&crc.to_le_bytes());
    [page, std::fs::read(fixture("tone.ogg")).unwrap()].concat()
}

/// Ścieżka obrazu w kontenerze dźwiękowym jest wideo bez względu na kodek: MJPEG/PNG/H.263
/// w MP4 (Symphonia ich nie rozpoznawała), strumień JFIF/wideo w ASF, Theora w OGG.
/// Obrazy rozdziałów (`chap`) nie są wideo.
#[test]
fn obraz_w_kontenerze_dzwiekowym_to_wideo() {
    let dir = TempDir::new("video");
    let mut cases = vec![
        ("mjpeg.m4a", m4a_with_video(b"jpeg", false)),
        ("png.m4a", m4a_with_video(b"png ", false)),
        ("h263.aac", m4a_with_video(b"s263", false)),
        ("theora.ogg", ogg_with_theora()),
    ];
    if cfg!(windows) {
        cases.push(("jfif.wma", wma_with_stream(ASF_JFIF_MEDIA)));
        cases.push(("mjpg.wma", wma_with_stream(ASF_VIDEO_MEDIA)));
    }
    for (name, data) in &cases {
        let path = dir.write(name, data);
        assert!(
            matches!(open(&path), Err(DecodeError::VideoNotSupported)),
            "{name}: {:?}",
            open(&path).map(|s| s.info().clone())
        );
        assert!(matches!(
            PeakCache::analyze_file(&path),
            Err(DecodeError::VideoNotSupported)
        ));
        assert_eq!(probe_kind(&path), MediaKind::Video, "{name}");
    }

    // Obrazy rozdziałów (audiobook, podcast) – nadal dźwięk.
    let path = dir.write("chapters.m4a", &m4a_with_video(b"jpeg", true));
    let audio = decode_all(&path).unwrap_or_else(|e| panic!("rozdziały: {e}"));
    assert!((audio.duration_secs() - 1.5).abs() < 0.12);
    assert_eq!(probe_kind(&path), MediaKind::Audio);
}

/// `probe_kind` (dla UI: odrzucenie przed skopiowaniem do biblioteki).
#[test]
fn probe_kind_rozpoznaje_dzwiek_wideo_i_reszte() {
    let mut names = vec!["tone.wav", "tone.flac", "tone.ogg", "tone.mp3", "tone.m4a"];
    if cfg!(windows) {
        names.push("tone.wma");
    }
    for name in names {
        assert_eq!(probe_kind(&fixture(name)), MediaKind::Audio, "{name}");
        let info = probe(&fixture(name)).unwrap();
        assert_eq!(info.sample_rate, SR, "{name}");
    }
    let dir = TempDir::new("kind");
    assert_eq!(probe_kind(Path::new("lekcja.mp4")), MediaKind::Video);
    assert_eq!(
        probe_kind(&dir.write("notatki.txt", b"abc")),
        MediaKind::Unsupported
    );
    assert_eq!(
        probe_kind(&dir.write("pusty.mp3", b"")),
        MediaKind::Unsupported
    );
    assert_eq!(
        probe_kind(&dir.write("naglowek.wav", &wav(44_100, 2, 0))),
        MediaKind::Unsupported
    );
    assert_eq!(probe_kind(&dir.0.join("brak.mp3")), MediaKind::Unsupported);
}
