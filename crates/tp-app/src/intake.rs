//! Sprawdzanie plików przed dodaniem do biblioteki (przegląd 3, P3-W4) i kolejka plików
//! upuszczonych w trakcie innego zadania (P3-D3).
//!
//! Plik jest kopiowany do biblioteki dopiero wtedy, gdy `tp_audio::probe` go otworzy
//! (nagłówki i pierwszy fragment, bez dekodowania całości). Wideo z rozszerzeniem dźwiękowym,
//! pusty plik albo śmieci nie trafiają ani do `library\`, ani na listę. Import
//! `.tpplaylist` sprawdza nowe nagrania po rozpakowaniu: jedno wideo albo nieczytelne
//! nagranie odrzuca cały plik playlisty (jak nieznane rozszerzenie w `tp-store`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tp_audio::DecodeError;
use tp_store::{AudioKind, ImportReport, MediaId, MediaRecord, Store};

/// Powód odrzucenia pliku.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rejected {
    /// Plik wideo (rozszerzenie albo ścieżka obrazu w środku).
    Video,
    /// Nieobsługiwane rozszerzenie (małymi literami).
    Unsupported(String),
    /// Nie da się odczytać jako dźwięku (opis błędu dekodera).
    Unreadable(String),
}

/// Czy plik można dodać do biblioteki: rozszerzenie dźwiękowe i treść, którą otwiera
/// dekoder.
pub fn probe(path: &Path) -> Result<(), Rejected> {
    AudioKind::from_path(path).map_err(|e| match e {
        tp_store::Error::VideoNotSupported => Rejected::Video,
        tp_store::Error::UnsupportedFormat(ext) => Rejected::Unsupported(ext),
        e => Rejected::Unreadable(e.to_string()),
    })?;
    // Sonda `tp-audio`: nagłówki i pierwszy fragment (wykrywa też ścieżkę obrazu, P3-D2).
    match tp_audio::probe(path) {
        Ok(_) => Ok(()),
        Err(DecodeError::VideoNotSupported) => Err(Rejected::Video),
        Err(DecodeError::UnsupportedFormat(ext)) => Err(Rejected::Unsupported(ext)),
        Err(e) => Err(Rejected::Unreadable(e.to_string())),
    }
}

/// Dodaje pliki do biblioteki: każdy najpierw [`probe`], potem kopia (`import_file`).
/// Zwraca dodane nagrania i odrzucone pliki z powodem.
pub fn import_files(
    store: &Store,
    paths: &[PathBuf],
) -> (Vec<MediaRecord>, Vec<(PathBuf, Rejected)>) {
    let mut media = Vec::new();
    let mut rejected = Vec::new();
    for path in paths {
        if let Err(e) = probe(path) {
            rejected.push((path.clone(), e));
            continue;
        }
        match store.import_file(path) {
            Ok(o) => media.push(o.media),
            Err(e) => rejected.push((
                path.clone(),
                match e {
                    tp_store::Error::VideoNotSupported => Rejected::Video,
                    tp_store::Error::UnsupportedFormat(ext) => Rejected::Unsupported(ext),
                    e => Rejected::Unreadable(e.to_string()),
                },
            )),
        }
    }
    (media, rejected)
}

/// Wszystkie nagrania w bibliotece (przed importem playlisty, do [`vet_imported_playlist`]).
pub fn media_ids(store: &Store) -> HashSet<MediaId> {
    store
        .list_media()
        .map(|list| list.into_iter().map(|m| m.id).collect())
        .unwrap_or_default()
}

/// Po imporcie `.tpplaylist`: nagrania nowe w bibliotece (spoza `before`) muszą dać się
/// otworzyć. Gdy któreś nie daje się otworzyć, zaimportowana playlista i jej nowe
/// nagrania są usuwane, a wynik to powód odrzucenia.
///
/// Nowe są **wszystkie** nagrania dodane do biblioteki przez import, nie tylko nagrania
/// pozycji: od formatu 2 paczka wnosi też nagrania używane wyłącznie przez linię
/// szczegółową i zapisane listy fragmentów (W2 z przeglądu Fazy 9). Import działa jako
/// zadanie w tle, gdy inne dodawanie plików czeka w kolejce, więc różnica `po − przed` to
/// dokładnie nagrania z paczki.
pub fn vet_imported_playlist(
    store: &Store,
    before: &HashSet<MediaId>,
    report: &ImportReport,
) -> Result<(), Rejected> {
    let mut fresh: Vec<MediaId> = store
        .list_media()
        .map_err(|e| Rejected::Unreadable(e.to_string()))?
        .into_iter()
        .map(|m| m.id)
        .filter(|m| !before.contains(m))
        .collect();
    fresh.sort_by_key(|m| m.0);
    let mut rejected = None;
    for id in &fresh {
        let Ok(Some(media)) = store.media(*id) else {
            continue;
        };
        if let Err(e) = probe(&store.media_path(&media)) {
            rejected = Some(e);
            break;
        }
    }
    let Some(rejected) = rejected else {
        return Ok(());
    };
    // Sprzątanie: playlista bez historii (kaskadowo z linią i listami), potem wszystkie
    // nowe nagrania – także te tylko z części linii i list.
    let _ = store.delete_playlist(report.playlist);
    for id in fresh {
        let _ = store.remove_media(id);
    }
    Err(rejected)
}

/// Pliki czekające, aż skończy się bieżące zadanie w tle (np. import dużego pliku albo
/// eksport playlisty).
#[derive(Debug, Default)]
pub struct PathQueue {
    paths: Vec<PathBuf>,
    open: bool,
}

impl PathQueue {
    /// Dopisuje pliki (bez powtórzeń). `open` – po dodaniu otworzyć pierwszy plik.
    pub fn push(&mut self, paths: Vec<PathBuf>, open: bool) {
        for p in paths {
            if !self.paths.contains(&p) {
                self.paths.push(p);
            }
        }
        self.open |= open;
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Wszystkie czekające pliki (kolejka zostaje pusta).
    pub fn take(&mut self) -> Option<(Vec<PathBuf>, bool)> {
        if self.paths.is_empty() {
            return None;
        }
        let open = std::mem::take(&mut self.open);
        Some((std::mem::take(&mut self.paths), open))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tp-audio/tests/fixtures")
            .join(name)
    }

    #[test]
    fn dzwiek_przechodzi() {
        for name in ["tone.wav", "tone.mp3", "tone.flac", "tone.ogg", "tone.m4a"] {
            assert_eq!(probe(&fixture(name)), Ok(()), "{name}");
        }
    }

    #[test]
    fn wideo_smieci_i_pusty_plik_odrzucone() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("film.mp4");
        std::fs::copy(fixture("tone.m4a"), &video).unwrap();
        assert_eq!(probe(&video), Err(Rejected::Video));
        let text = dir.path().join("notatki.txt");
        std::fs::write(&text, "x").unwrap();
        assert_eq!(probe(&text), Err(Rejected::Unsupported("txt".into())));
        for (name, data) in [
            ("pusty.mp3", Vec::new()),
            ("smieci.m4a", vec![0x5Au8; 4096]),
        ] {
            let p = dir.path().join(name);
            std::fs::write(&p, data).unwrap();
            assert!(
                matches!(probe(&p), Err(Rejected::Unreadable(_))),
                "{name}: {:?}",
                probe(&p)
            );
        }
        assert!(matches!(
            probe(&dir.path().join("brak.wav")),
            Err(Rejected::Unreadable(_))
        ));
    }

    /// Prawdziwe wideo z rozszerzeniem dźwiękowym (np. MP4 H.264 jako `.m4a`, WMV jako
    /// `.wma`) – pliki spoza repozytorium, katalog w `TP_VIDEO_SAMPLES`.
    #[test]
    #[ignore = "wymaga TP_VIDEO_SAMPLES z plikami wideo o rozszerzeniu dźwiękowym"]
    fn wideo_z_rozszerzeniem_dzwiekowym() {
        let dir = PathBuf::from(std::env::var_os("TP_VIDEO_SAMPLES").expect("TP_VIDEO_SAMPLES"));
        let mut n = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            assert_eq!(probe(&path), Err(Rejected::Video), "{}", path.display());
            n += 1;
        }
        assert!(n > 0);
    }

    fn store(dir: &Path) -> Store {
        Store::open(tp_store::DataDir::new(dir)).unwrap()
    }

    fn library_files(store: &Store) -> usize {
        std::fs::read_dir(store.dirs().library_dir())
            .map(|d| d.count())
            .unwrap_or(0)
    }

    #[test]
    fn import_kopiuje_tylko_dzwiek() {
        let data = tempfile::tempdir().unwrap();
        let src = tempfile::tempdir().unwrap();
        let junk = src.path().join("film.m4a");
        std::fs::write(&junk, vec![0u8; 10_000]).unwrap();
        let store = store(data.path());
        let (media, rejected) = import_files(&store, &[fixture("tone.wav"), junk.clone()]);
        assert_eq!(media.len(), 1);
        assert_eq!(rejected.len(), 1);
        assert_eq!(rejected[0].0, junk);
        assert_eq!(store.list_media().unwrap().len(), 1);
        assert_eq!(
            library_files(&store),
            1,
            "śmieci nie skopiowane do biblioteki"
        );
    }

    #[test]
    fn import_playlisty_z_nagraniem_nie_dzwiekowym_odrzucony() {
        use tp_store::ExportMode;
        // Playlista z „nagraniem” bez dźwięku, utworzona z pominięciem sprawdzenia.
        let src_data = tempfile::tempdir().unwrap();
        let src = tempfile::tempdir().unwrap();
        let junk = src.path().join("film.m4a");
        std::fs::write(&junk, vec![0u8; 10_000]).unwrap();
        let mut a = store(src_data.path());
        let good = a.import_file(&fixture("tone.wav")).unwrap().media;
        let bad = a.import_file(&junk).unwrap().media;
        let pl = a.create_playlist("Lekcja").unwrap();
        a.add_media_to_playlist(pl, good.id).unwrap();
        a.add_media_to_playlist(pl, bad.id).unwrap();
        let file = src.path().join("lekcja.tpplaylist");
        a.export_playlist(pl, &file, ExportMode::WithRecordings)
            .unwrap();

        let data = tempfile::tempdir().unwrap();
        let mut b = store(data.path());
        let before = media_ids(&b);
        let report = b.import_playlist(&file).unwrap();
        assert!(matches!(
            vet_imported_playlist(&b, &before, &report),
            Err(Rejected::Unreadable(_))
        ));
        assert!(b.playlists().unwrap().is_empty());
        assert!(b.list_media().unwrap().is_empty());
        assert_eq!(library_files(&b), 0);

        // Ta sama playlista bez złego nagrania przechodzi.
        let ok_file = src.path().join("ok.tpplaylist");
        let pl2 = a.create_playlist("Dobra").unwrap();
        a.add_media_to_playlist(pl2, good.id).unwrap();
        a.export_playlist(pl2, &ok_file, ExportMode::WithRecordings)
            .unwrap();
        let before = media_ids(&b);
        let report = b.import_playlist(&ok_file).unwrap();
        assert_eq!(vet_imported_playlist(&b, &before, &report), Ok(()));
        assert_eq!(b.list_media().unwrap().len(), 1);
    }

    /// W2 (przegląd Fazy 9): nagranie, które nie jest pozycją, a tylko częścią linii
    /// szczegółowej albo zapisanej listy, też przechodzi przez sondę; po odrzuceniu
    /// w bibliotece nie zostaje żadne nagranie z paczki.
    #[test]
    fn import_playlisty_sprawdza_nagrania_linii_i_zapisanych_list() {
        use tp_core::FrameRange;
        use tp_store::{Command, ExportMode, NewDetailPart};

        let src_data = tempfile::tempdir().unwrap();
        let src = tempfile::tempdir().unwrap();
        let mut a = store(src_data.path());
        let good = a.import_file(&fixture("tone.wav")).unwrap().media;
        let other_good = a.import_file(&fixture("tone.flac")).unwrap().media;
        let range = FrameRange::new(0, 1000).unwrap();
        let mut junk_media = Vec::new();
        for (i, data) in [vec![0u8; 10_000], vec![0x5Au8; 8192]]
            .into_iter()
            .enumerate()
        {
            let junk = src.path().join(format!("smieci{i}.m4a"));
            std::fs::write(&junk, data).unwrap();
            junk_media.push(a.import_file(&junk).unwrap().media);
        }

        // Zła treść tylko w linii (pozycja to dobre nagranie) albo tylko w zapisanej
        // liście (linia z innym dobrym nagraniem, które też nie jest pozycją).
        for (case, bad) in junk_media.iter().enumerate() {
            let pl = a.create_playlist(&format!("Lekcja {case}")).unwrap();
            a.add_media_to_playlist(pl, good.id).unwrap();
            let part = |m: MediaId| NewDetailPart::new(m, range);
            if case == 0 {
                a.execute(pl, Command::detail_add_parts([part(bad.id)], None))
                    .unwrap();
            } else {
                a.execute(pl, Command::detail_add_parts([part(bad.id)], None))
                    .unwrap();
                a.execute(pl, Command::detail_list_save("Fragmenty 1"))
                    .unwrap();
                a.execute(pl, Command::detail_clear()).unwrap();
                a.execute(pl, Command::detail_add_parts([part(other_good.id)], None))
                    .unwrap();
            }
            let file = src.path().join(format!("lekcja{case}.tpplaylist"));
            a.export_playlist(pl, &file, ExportMode::WithRecordings)
                .unwrap();

            let data = tempfile::tempdir().unwrap();
            let mut b = store(data.path());
            let before = media_ids(&b);
            let report = b.import_playlist(&file).unwrap();
            assert!(report.detail_items > 0, "{case}");
            assert!(
                matches!(
                    vet_imported_playlist(&b, &before, &report),
                    Err(Rejected::Unreadable(_))
                ),
                "{case}"
            );
            assert!(b.playlists().unwrap().is_empty(), "{case}");
            assert!(b.list_media().unwrap().is_empty(), "{case}");
            assert_eq!(library_files(&b), 0, "{case}: śmieci w library\\");

            // Nagrania, które już były w bibliotece, zostają.
            let kept = b.import_file(&fixture("tone.wav")).unwrap().media;
            let before = media_ids(&b);
            let report = b.import_playlist(&file).unwrap();
            assert!(vet_imported_playlist(&b, &before, &report).is_err());
            let left: Vec<MediaId> = b.list_media().unwrap().iter().map(|m| m.id).collect();
            assert_eq!(left, vec![kept.id], "{case}");
        }
    }

    #[test]
    fn kolejka_bez_powtorzen() {
        let mut q = PathQueue::default();
        assert!(q.take().is_none());
        q.push(vec!["a.mp3".into(), "b.mp3".into()], false);
        q.push(vec!["b.mp3".into(), "c.mp3".into()], true);
        let (paths, open) = q.take().unwrap();
        assert_eq!(paths.len(), 3);
        assert!(open);
        assert!(q.is_empty() && q.take().is_none());
    }
}
