//! Granice linii szczegółowej (przegląd Fazy 9, D1 i D2): import dużej linii i wielu
//! zapisanych list w czasie liniowym, zgodność limitów eksportu i importu, górna granica
//! zakresów części z importu i z API. Wszystko w katalogach tymczasowych.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tp_core::{FrameRange, PlayFrom, MAX_DETAIL_ITEMS, MAX_SOURCE_FRAMES};
use tp_store::{
    Command, DataDir, Error, ExportMode, ImportWarning, MediaId, MediaInfo, PlaylistId, Store,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

struct Env {
    store: Store,
    // Ostatnie pole: pola są zwalniane w kolejności deklaracji, więc sklep (otwarta
    // baza SQLite) musi się zamknąć przed usunięciem katalogu tymczasowego (Windows).
    dir: tempfile::TempDir,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(DataDir::new(dir.path().join("dane"))).unwrap();
    Env { dir, store }
}

impl Env {
    fn media(&self, name: &str, data: &[u8]) -> MediaId {
        let src = self.dir.path().join("zrodla");
        std::fs::create_dir_all(&src).unwrap();
        let p = src.join(name);
        std::fs::write(&p, data).unwrap();
        self.store.import_file(&p).unwrap().media.id
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

fn hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Linia: (hash, początek, koniec, przerwa, znacznik startu).
type LineState = Vec<(String, u64, u64, u32, Option<u64>)>;

fn line_state(line: &tp_core::DetailLine) -> LineState {
    line.items
        .iter()
        .map(|i| {
            let start = line.start.filter(|m| m.item == i.id).map(|m| m.at);
            (
                i.recording.as_str().to_owned(),
                i.range.start,
                i.range.end,
                i.gap_after_ms,
                start,
            )
        })
        .collect()
}

fn state(store: &Store, pl: PlaylistId) -> (LineState, Vec<(String, LineState)>) {
    (
        line_state(&store.detail_line(pl).unwrap()),
        store
            .detail_lists(pl)
            .unwrap()
            .into_iter()
            .map(|l| (l.name, line_state(&l.line)))
            .collect(),
    )
}

// ---------------------------------------------------------------------------------------------
// D1: duży eksport wraca importem, w czasie liniowym
// ---------------------------------------------------------------------------------------------

/// 40 zapisanych list po 1000 części i linia z 1000 częściami (przed poprawką: eksport się
/// udawał, a import odrzucał `playlist.json` ponad limit; przy 25 listach import trwał
/// 8,5 s w release przez kwadratowe wstawianie).
#[test]
fn duzy_eksport_linii_i_list_wraca_importem_w_czasie_liniowym() {
    const LISTS: usize = 40;
    let mut e = env();
    let a = e.media("Lekcja 1 – rozmowa.mp3", b"ID3 lekcja 1");
    let b = e.media("Lekcja 2 – czytanie.mp3", b"ID3 lekcja 2");
    let pl = e.store.create_playlist("Duża").unwrap();
    let parts: Vec<(MediaId, FrameRange)> = (0..MAX_DETAIL_ITEMS as u64)
        .map(|i| {
            let m = if i % 2 == 0 { a } else { b };
            (m, FrameRange::new(i * 1_000, i * 1_000 + 900).unwrap())
        })
        .collect();
    e.store
        .execute(pl, Command::detail_add_many(parts, None))
        .unwrap();
    for i in 0..LISTS {
        e.store
            .execute(
                pl,
                Command::detail_list_save(format!("Fragmenty {}", i + 1)),
            )
            .unwrap();
    }
    let first = e.store.detail_line(pl).unwrap().items[500].id;
    e.store
        .execute(
            pl,
            Command::detail_set_start(Some(tp_core::StartMarker {
                item: first,
                at: 500_450,
            })),
        )
        .unwrap();
    let before = state(&e.store, pl);
    assert_eq!(before.1.len(), LISTS);

    let p = e.file("duza.tpplaylist");
    let exp = e
        .store
        .export_playlist(pl, &p, ExportMode::ModificationsOnly)
        .unwrap();
    assert_eq!(exp.detail_items, (LISTS + 1) * MAX_DETAIL_ITEMS);

    let t = Instant::now();
    let imp = e.store.import_playlist(&p).unwrap();
    let took = t.elapsed();
    eprintln!(
        "import {} części ({LISTS} list + linia): {took:?}",
        imp.detail_items
    );
    assert_eq!(imp.detail_items, (LISTS + 1) * MAX_DETAIL_ITEMS);
    assert_eq!(imp.detail_lists, LISTS);
    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
    assert_eq!(state(&e.store, imp.playlist), before);
    // Próg z dużym zapasem na wolne CI (debug); wstawianie kwadratowe przekraczało go
    // wielokrotnie, a linia jest gotowa w ułamku sekundy w release.
    assert!(
        took < Duration::from_secs(30),
        "import trwał {took:?} (oczekiwany czas liniowy)"
    );
}

// ---------------------------------------------------------------------------------------------
// D2: zakresy części mają górną granicę
// ---------------------------------------------------------------------------------------------

fn build_zip(path: &Path, json: &str) {
    let mut zip = ZipWriter::new(std::fs::File::create(path).unwrap());
    zip.start_file(
        "playlist.json",
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(json.as_bytes()).unwrap();
    zip.finish().unwrap();
}

fn part_json(data: &[u8], start: &str, end: &str) -> String {
    format!(
        r#"{{"sha256":"{}","ext":"mp3","original_name":"x.mp3","start":{start},"end":{end},"gap_ms":0}}"#,
        hex(data)
    )
}

fn doc(items: &[String], start: &str) -> String {
    format!(
        r#"{{"format":"tpplaylist","version":2,"name":"Obca","items":[],"detail":{{"items":[{}],"start":{start}}}}}"#,
        items.join(",")
    )
}

#[test]
fn spreparowane_zakresy_z_importu_sa_odrzucane_albo_przycinane() {
    let mut e = env();
    let unknown = b"ID3 dlugosc nieznana".to_vec();
    let known = b"ID3 dlugosc znana".to_vec();
    e.media("nieznana.mp3", &unknown);
    let k = e.media("znana.mp3", &known);
    // 10 s przy 8 kHz = 80 000 ramek.
    e.store
        .set_media_info(
            k,
            MediaInfo {
                duration_ms: 10_000,
                sample_rate: 8_000,
                channels: 1,
            },
        )
        .unwrap();
    let max = MAX_SOURCE_FRAMES.to_string();
    let over = (MAX_SOURCE_FRAMES + 1).to_string();
    let i64max = i64::MAX.to_string();
    let items = [
        part_json(&unknown, "0", &i64max), // 0: ponad granicę
        part_json(&unknown, &(i64::MAX - 1).to_string(), &i64max), // 1: ponad granicę
        part_json(&unknown, "0", &over),   // 2: ponad granicę
        part_json(&unknown, "500", "100"), // 3: początek > koniec
        part_json(&unknown, "0", &max),    // 4: dokładnie na granicy
        part_json(&known, "1000", "1000000"), // 5: przycięta do 80 000
        part_json(&known, "90000", "100000"), // 6: za końcem nagrania
        part_json(&known, "0", "4000"),    // 7: bez zmian
    ];
    // Znacznik startu na części 5 poza jej długością po przycięciu.
    let p = e.file("obcy.tpplaylist");
    build_zip(&p, &doc(&items, r#"{"item":5,"at":500000}"#));
    let imp = e.store.import_playlist(&p).unwrap();
    for item in [0, 1, 2, 3, 6] {
        assert!(
            imp.warnings
                .contains(&ImportWarning::InvalidDetailItem { list: None, item }),
            "część {item}: {:?}",
            imp.warnings
        );
    }
    assert!(imp
        .warnings
        .contains(&ImportWarning::InvalidDetailStart { list: None }));
    let line = e.store.detail_line(imp.playlist).unwrap();
    let ranges: Vec<(u64, u64)> = line
        .items
        .iter()
        .map(|i| (i.range.start, i.range.end))
        .collect();
    assert_eq!(
        ranges,
        vec![(0, MAX_SOURCE_FRAMES), (1_000, 80_000), (0, 4_000)]
    );
    assert!(line.start.is_none());

    // Plan odtwarzania: długość sekwencji bez przepełnienia.
    let plan = e
        .store
        .detail_sequence(imp.playlist, PlayFrom::Beginning)
        .unwrap();
    assert_eq!(plan.segments.len(), 3);
    assert!(plan
        .segments
        .iter()
        .all(|s| s.end_frame <= MAX_SOURCE_FRAMES));
    assert!(plan.len_frames_at(48_000).is_some());

    // Wartości ujemne i spoza u64 – plik odrzucony jako nieprawidłowy, bez paniki.
    for (s, en) in [("-1", "10"), ("0", "-5"), ("0", "18446744073709551616")] {
        build_zip(&p, &doc(&[part_json(&unknown, s, en)], "null"));
        assert!(
            matches!(
                e.store.import_playlist(&p),
                Err(Error::InvalidPlaylistFile(_))
            ),
            "{s}..{en}"
        );
    }
}

#[test]
fn zakresy_z_api_sa_sprawdzane_i_przycinane_do_dlugosci_nagrania() {
    let mut e = env();
    let u = e.media("nieznana.mp3", b"ID3 u");
    let k = e.media("znana.mp3", b"ID3 k");
    e.store
        .set_media_info(
            k,
            MediaInfo {
                duration_ms: 1_000,
                sample_rate: 48_000,
                channels: 2,
            },
        )
        .unwrap();
    let pl = e.store.create_playlist("API").unwrap();
    // Zakresy zbudowane ręcznie z pól (omijają `FrameRange::new`).
    for (start, end) in [
        (0, i64::MAX as u64),
        (0, u64::MAX),
        (0, MAX_SOURCE_FRAMES + 1),
        (10, 5),
        (7, 7),
    ] {
        let res = e
            .store
            .execute(pl, Command::detail_add(u, FrameRange { start, end }, None));
        assert!(
            matches!(res, Err(Error::InvalidDetailItem(_))),
            "{start}..{end}: {res:?}"
        );
    }
    // Znana długość (48 000 ramek): koniec przycięty, początek za końcem – błąd.
    e.store
        .execute(
            pl,
            Command::detail_add(k, FrameRange::new(1_000, 96_000).unwrap(), None),
        )
        .unwrap();
    let res = e.store.execute(
        pl,
        Command::detail_add(k, FrameRange::new(48_000, 50_000).unwrap(), None),
    );
    assert!(matches!(res, Err(Error::InvalidDetailItem(_))), "{res:?}");
    let line = e.store.detail_line(pl).unwrap();
    assert_eq!(line.len(), 1);
    assert_eq!(line.items[0].range, FrameRange::new(1_000, 48_000).unwrap());
}
