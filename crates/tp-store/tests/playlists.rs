//! Playlisty, „Wyślij do playlisty” oraz import/eksport `.tpplaylist`.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tp_core::{PauseAction, PauseOverride};
use tp_store::{
    Command, CommandKind, DataDir, Edit, Error, ExportMode, FileRef, ImportLimits, ImportWarning,
    ItemId, MediaId, NewMarker, PlaylistId, SessionState, Store,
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
    /// Drugi, niezależny sklep (inny komputer).
    fn other_store(&self, name: &str) -> Store {
        Store::open(DataDir::new(self.dir.path().join(name))).unwrap()
    }

    fn audio(&self, name: &str, data: &[u8]) -> PathBuf {
        let dir = self.dir.path().join("zrodla");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, data).unwrap();
        p
    }

    fn media(&self, name: &str, data: &[u8]) -> MediaId {
        let p = self.audio(name, data);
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

fn add(store: &mut Store, pl: PlaylistId, media: MediaId) -> ItemId {
    store
        .add_media_to_playlist(pl, media)
        .unwrap()
        .created_items[0]
}

/// Playlista z dwiema pozycjami: pierwsza z pauzami, znacznikami i własną nazwą.
fn sample(e: &mut Env) -> (PlaylistId, ItemId, ItemId, Vec<u8>, Vec<u8>) {
    let a = b"ID3 nagranie pierwsze".to_vec();
    let b = b"RIFF nagranie drugie".to_vec();
    let ma = e.media("Lekcja 1.mp3", &a);
    let mb = e.media("Lekcja 2.wav", &b);
    let pl = e.store.create_playlist("Tydzień 1").unwrap();
    let ia = add(&mut e.store, pl, ma);
    let ib = add(&mut e.store, pl, mb);
    e.store
        .execute(
            pl,
            Command::composite(
                CommandKind::Batch,
                [
                    Edit::SetPause {
                        item: ia,
                        at: 44_100,
                        action: Some(PauseAction::Length { ms: 2500 }),
                    },
                    Edit::SetPause {
                        item: ia,
                        at: 90_000,
                        action: Some(PauseAction::Skip),
                    },
                    Edit::AddMarker {
                        item: ia,
                        marker: NewMarker {
                            at: 1000,
                            label: "Zadanie 1 – „ą”".into(),
                            color: Some(0xFF0000),
                        },
                    },
                    Edit::RenameItem {
                        item: ia,
                        title: Some("Wstęp".into()),
                    },
                ],
            ),
        )
        .unwrap();
    (pl, ia, ib, a, b)
}

/// Zawartość playlisty jako porównywalny opis.
type Snapshot = Vec<(
    Option<String>,
    String,
    Vec<PauseOverride>,
    Vec<(u64, String, Option<u32>)>,
)>;

fn snapshot(store: &Store, pl: PlaylistId) -> Snapshot {
    store
        .items(pl)
        .unwrap()
        .into_iter()
        .map(|it| {
            let media = store.media(it.media).unwrap().unwrap();
            (
                it.title,
                media.sha256,
                store.pause_overrides(it.id).unwrap(),
                store
                    .markers(it.id)
                    .unwrap()
                    .into_iter()
                    .map(|m| (m.at, m.label, m.color))
                    .collect(),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Playlisty
// ---------------------------------------------------------------------------------------------

#[test]
fn tworzenie_lista_kolejnosc_i_usuwanie() {
    let mut e = env();
    let m = e.media("a.mp3", b"ID3 a");
    let p1 = e.store.create_playlist(" Pierwsza ").unwrap();
    let p2 = e.store.create_playlist("Druga").unwrap();
    let p3 = e.store.create_playlist("Trzecia").unwrap();
    let names =
        |s: &Store| -> Vec<String> { s.playlists().unwrap().into_iter().map(|p| p.name).collect() };
    assert_eq!(names(&e.store), ["Pierwsza", "Druga", "Trzecia"]);

    e.store.move_playlist(p3, 0).unwrap();
    assert_eq!(names(&e.store), ["Trzecia", "Pierwsza", "Druga"]);
    e.store.move_playlist(p3, 99).unwrap();
    assert_eq!(names(&e.store), ["Pierwsza", "Druga", "Trzecia"]);
    assert!(matches!(
        e.store.move_playlist(PlaylistId(999), 0),
        Err(Error::NotFound { .. })
    ));

    assert!(matches!(
        e.store.create_playlist("  "),
        Err(Error::InvalidName)
    ));

    let item = add(&mut e.store, p1, m);
    e.store
        .execute(p1, Command::set_pause(item, 5, Some(PauseAction::Skip)))
        .unwrap();
    assert_eq!(e.store.playlist(p1).unwrap().unwrap().item_count, 1);

    assert!(e.store.delete_playlist(p1).unwrap());
    assert!(!e.store.delete_playlist(p1).unwrap());
    assert!(e.store.playlist(p1).unwrap().is_none());
    assert!(e.store.item(item).unwrap().is_none());
    assert!(e.store.pause_overrides(item).unwrap().is_empty());
    assert_eq!(e.store.history_status(p1).unwrap().undo_steps, 0);
    // Nagranie zostaje w bibliotece i nie jest już „w użyciu”.
    assert!(e.store.media(m).unwrap().is_some());
    assert_eq!(e.store.playlists().unwrap().len(), 2);
    let _ = p2;
    e.store.remove_media(m).unwrap();
}

#[test]
fn zmiana_nazwy_playlisty_jest_cofana() {
    let mut e = env();
    let pl = e.store.create_playlist("Stara").unwrap();
    e.store.rename_playlist(pl, "Nowa").unwrap();
    assert_eq!(e.store.playlist(pl).unwrap().unwrap().name, "Nowa");
    e.store.undo(pl).unwrap().unwrap();
    assert_eq!(e.store.playlist(pl).unwrap().unwrap().name, "Stara");
    assert!(matches!(
        e.store.rename_playlist(pl, ""),
        Err(Error::InvalidName)
    ));
}

// ---------------------------------------------------------------------------------------------
// Wyślij do playlisty
// ---------------------------------------------------------------------------------------------

#[test]
fn wyslij_do_playlisty_kopiuje_modyfikacje_niezaleznie() {
    let mut e = env();
    let (src_pl, ia, _ib, ..) = sample(&mut e);
    let target = e.store.create_playlist("Inna").unwrap();

    let out = e.store.send_to_playlist(ia, target).unwrap();
    assert_eq!(out.kind, CommandKind::SendToPlaylist);
    let copy = out.created_items[0];
    assert_ne!(copy, ia);

    let src = snapshot(&e.store, src_pl);
    let dst = snapshot(&e.store, target);
    assert_eq!(dst.len(), 1);
    assert_eq!(dst[0], src[0], "kopia ma te same pauzy, znaczniki i nazwę");

    // Zmiana kopii nie rusza oryginału.
    e.store
        .execute(target, Command::set_pause(copy, 44_100, None))
        .unwrap();
    assert_eq!(e.store.pause_overrides(ia).unwrap().len(), 2);
    assert_eq!(
        e.store.pause_overrides(copy).unwrap(),
        vec![PauseOverride {
            at: 90_000,
            action: PauseAction::Skip
        }]
    );

    // Krok jest w historii playlisty docelowej: cofnięcie usuwa kopię.
    assert_eq!(
        e.store.history_status(target).unwrap().undo,
        Some(CommandKind::PauseRestore)
    );
    e.store.undo(target).unwrap().unwrap();
    e.store.undo(target).unwrap().unwrap();
    assert!(e.store.items(target).unwrap().is_empty());
    assert_eq!(e.store.items(src_pl).unwrap().len(), 2);
    e.store.redo(target).unwrap().unwrap();
    assert_eq!(snapshot(&e.store, target), src[..1]);
}

#[test]
fn wyslij_do_tej_samej_playlisty_i_bledy() {
    let mut e = env();
    let (pl, ia, ..) = sample(&mut e);
    e.store.send_to_playlist(ia, pl).unwrap();
    assert_eq!(e.store.items(pl).unwrap().len(), 3);
    assert!(matches!(
        e.store.send_to_playlist(ItemId(9999), pl),
        Err(Error::NotFound { .. })
    ));
    assert!(matches!(
        e.store.send_to_playlist(ia, PlaylistId(9999)),
        Err(Error::NotFound { .. })
    ));
    assert!(matches!(
        e.store.add_media_to_playlist(pl, MediaId(9999)),
        Err(Error::MediaNotFound)
    ));
    assert_eq!(e.store.items(pl).unwrap().len(), 3);
}

// ---------------------------------------------------------------------------------------------
// session_state a playlisty
// ---------------------------------------------------------------------------------------------

#[test]
fn file_ref_pasuje_do_playlist() {
    let mut e = env();
    let (pl, ia, ib, ..) = sample(&mut e);
    let item_a = e.store.item(ia).unwrap().unwrap();
    let item_b = e.store.item(ib).unwrap().unwrap();
    let loose = e.media("luzem.ogg", b"OggS luzem");

    let mut state = SessionState {
        open_playlist: Some(pl),
        ..SessionState::default()
    };
    state.files.panel = vec![
        FileRef::item(item_a.media, ia),
        FileRef::media(loose),
        FileRef::item(item_b.media, ib),
    ];
    state.files.selected = Some(FileRef::item(item_b.media, ib));
    e.store.save_session(&state).unwrap();
    assert_eq!(e.store.load_session().unwrap().state.files, state.files);

    // Usunięcie playlisty: odwołania do jej pozycji znikają, plik bez pozycji zostaje.
    e.store.delete_playlist(pl).unwrap();
    let restored = e.store.load_session().unwrap();
    assert_eq!(restored.state.open_playlist, None);
    assert_eq!(restored.state.files.panel, vec![FileRef::media(loose)]);
    assert_eq!(restored.state.files.selected, None);
}

// ---------------------------------------------------------------------------------------------
// .tpplaylist: eksport i import
// ---------------------------------------------------------------------------------------------

#[test]
fn eksport_z_nagraniami_i_import_na_innym_komputerze() {
    let mut e = env();
    let (pl, _ia, _ib, a, b) = sample(&mut e);
    let dest = e.file("tydzien1.tpplaylist");
    let report = e
        .store
        .export_playlist(pl, &dest, ExportMode::WithRecordings)
        .unwrap();
    assert_eq!(report.items, 2);
    assert_eq!(report.recordings_included, 2);
    assert!(report.recordings_missing.is_empty());

    let mut other = e.other_store("komputer2");
    let imp = other.import_playlist(&dest).unwrap();
    assert_eq!(imp.name, "Tydzień 1");
    assert_eq!(imp.items, 2);
    assert_eq!(imp.recordings_added, 2);
    assert_eq!(imp.recordings_present, 0);
    assert!(imp.missing.is_empty());
    assert!(imp.warnings.is_empty());
    assert_eq!(snapshot(&other, imp.playlist), snapshot(&e.store, pl));
    assert!(other.missing_media().unwrap().is_empty());
    // Pliki w bibliotece mają treść z archiwum.
    for data in [&a, &b] {
        let rec = other.media_by_hash(&hex(data)).unwrap().unwrap();
        assert_eq!(std::fs::read(other.media_path(&rec)).unwrap(), *data);
    }
    // Import nie jest krokiem cofania.
    let h = other.history_status(imp.playlist).unwrap();
    assert_eq!((h.undo_steps, h.redo_steps), (0, 0));
    assert!(other.undo(imp.playlist).unwrap().is_none());
    // Brak śmieci po imporcie.
    let leftovers = std::fs::read_dir(other.dirs().library_dir())
        .unwrap()
        .filter(|f| {
            f.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with('.')
        })
        .count();
    assert_eq!(leftovers, 0);
    // Eksport nie zostawił pliku tymczasowego.
    let names: Vec<_> = std::fs::read_dir(e.dir.path())
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("export"))
        .collect();
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn eksport_tylko_modyfikacje_i_uzupelnienie_nagran_pozniej() {
    let mut e = env();
    let (pl, _ia, _ib, a, _b) = sample(&mut e);
    let dest = e.file("mala.tpplaylist");
    let report = e
        .store
        .export_playlist(pl, &dest, ExportMode::ModificationsOnly)
        .unwrap();
    assert_eq!(report.recordings_included, 0);
    assert!(std::fs::metadata(&dest).unwrap().len() < 4096);

    // Ten sam komputer: nagrania dopasowane po hashu, nic nie jest kopiowane.
    let same = e.store.import_playlist(&dest).unwrap();
    assert_eq!(same.recordings_present, 2);
    assert_eq!(same.recordings_added, 0);
    assert_ne!(same.playlist, pl);
    assert_eq!(snapshot(&e.store, same.playlist), snapshot(&e.store, pl));
    assert_eq!(e.store.list_media().unwrap().len(), 2);
    assert_eq!(e.store.playlists().unwrap().len(), 2);

    // Inny komputer bez nagrań: pozycje z modyfikacjami są, plików brakuje.
    let mut other = e.other_store("komputer2");
    let imp = other.import_playlist(&dest).unwrap();
    assert_eq!(imp.missing.len(), 2);
    assert_eq!(imp.missing[0].original_name, "Lekcja 1.mp3");
    assert_eq!(other.missing_media().unwrap().len(), 2);
    assert_eq!(snapshot(&other, imp.playlist), snapshot(&e.store, pl));

    // Wskazanie pliku o tej samej treści uzupełnia brakujące nagranie.
    let again = other.import_file(&e.audio("moja_kopia.mp3", &a)).unwrap();
    assert!(again.already_present);
    assert_eq!(other.missing_media().unwrap().len(), 1);
    assert!(other.media_path(&again.media).is_file());
}

#[test]
fn eksport_pomija_brakujace_pliki_biblioteki() {
    let mut e = env();
    let (pl, _ia, _ib, a, _b) = sample(&mut e);
    let rec = e.store.media_by_hash(&hex(&a)).unwrap().unwrap();
    std::fs::remove_file(e.store.media_path(&rec)).unwrap();
    let dest = e.file("x.tpplaylist");
    let report = e
        .store
        .export_playlist(pl, &dest, ExportMode::WithRecordings)
        .unwrap();
    assert_eq!(report.recordings_included, 1);
    assert_eq!(report.recordings_missing, vec![rec.sha256.clone()]);
    // Nadpisanie istniejącego pliku działa.
    e.store
        .export_playlist(pl, &dest, ExportMode::ModificationsOnly)
        .unwrap();
}

#[test]
fn to_samo_nagranie_w_dwoch_pozycjach_trafia_do_archiwum_raz() {
    let mut e = env();
    let m = e.media("a.mp3", b"ID3 a");
    let pl = e.store.create_playlist("Dubel").unwrap();
    add(&mut e.store, pl, m);
    add(&mut e.store, pl, m);
    let dest = e.file("d.tpplaylist");
    let r = e
        .store
        .export_playlist(pl, &dest, ExportMode::WithRecordings)
        .unwrap();
    assert_eq!((r.items, r.recordings_included), (2, 1));
    let mut other = e.other_store("k2");
    let imp = other.import_playlist(&dest).unwrap();
    assert_eq!((imp.items, imp.recordings_added), (2, 1));
    assert_eq!(other.list_media().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Niezaufane pliki
// ---------------------------------------------------------------------------------------------

fn json_with(items: &str) -> String {
    format!(r#"{{"format":"tpplaylist","version":1,"name":"Obca","items":[{items}]}}"#)
}

fn item_json(data: &[u8], ext: &str, extra: &str) -> String {
    format!(
        r#"{{"sha256":"{}","ext":"{ext}","original_name":"..\\..\\evil.{ext}","size_bytes":{}{extra}}}"#,
        hex(data),
        data.len()
    )
}

fn build_zip(path: &Path, json: &str, entries: &[(&str, &[u8], CompressionMethod)]) {
    let mut zip = ZipWriter::new(std::fs::File::create(path).unwrap());
    let o = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("playlist.json", o).unwrap();
    zip.write_all(json.as_bytes()).unwrap();
    for (name, data, method) in entries {
        zip.start_file(
            *name,
            SimpleFileOptions::default().compression_method(*method),
        )
        .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn stored() -> CompressionMethod {
    CompressionMethod::Stored
}

/// Nic nie powstało: ani playlista, ani nagrania, ani pliki w bibliotece.
fn assert_untouched(s: &Store) {
    assert!(s.playlists().unwrap().is_empty());
    assert!(s.list_media().unwrap().is_empty());
    let n = std::fs::read_dir(s.dirs().library_dir()).map_or(0, Iterator::count);
    assert_eq!(n, 0);
}

#[test]
fn odrzuca_wideo_i_nieznane_rozszerzenia() {
    let mut e = env();
    let p = e.file("w.tpplaylist");
    build_zip(&p, &json_with(&item_json(b"x", "mp4", "")), &[]);
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::VideoNotSupported)
    ));
    build_zip(&p, &json_with(&item_json(b"x", "exe", "")), &[]);
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));
    // Jedna pozycja wideo wśród poprawnych odrzuca całość.
    let ok = item_json(b"ok", "mp3", "");
    let bad = item_json(b"bad", "mkv", "");
    build_zip(&p, &json_with(&format!("{ok},{bad}")), &[]);
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::VideoNotSupported)
    ));
    assert_untouched(&e.store);
}

#[test]
fn odrzuca_zle_wersje_i_formaty() {
    let mut e = env();
    let p = e.file("v.tpplaylist");

    let newer = r#"{"format":"tpplaylist","version":4,"name":"x","items":[{"dziwne":"pole"}]}"#;
    build_zip(&p, newer, &[]);
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::PlaylistFileTooNew {
            found: 4,
            supported: 3
        })
    ));
    for bad in [
        r#"{"format":"inny","version":1,"name":"x","items":[]}"#,
        r#"{"format":"tpplaylist","version":0,"name":"x","items":[]}"#,
        r#"{"format":"tpplaylist","name":"x"}"#,
        "nie json",
        "[]",
    ] {
        build_zip(&p, bad, &[]);
        assert!(
            matches!(
                e.store.import_playlist(&p),
                Err(Error::InvalidPlaylistFile(_))
            ),
            "{bad}"
        );
    }
    // Plik bez playlist.json i plik, który nie jest ZIP-em.
    let mut zip = ZipWriter::new(std::fs::File::create(&p).unwrap());
    zip.start_file("inny.txt", SimpleFileOptions::default())
        .unwrap();
    zip.finish().unwrap();
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));
    std::fs::write(&p, b"to nie jest zip").unwrap();
    assert!(matches!(
        e.store.import_playlist(&p),
        Err(Error::InvalidPlaylistFile(_))
    ));
    assert!(matches!(
        e.store.import_playlist(&e.file("nie_ma.tpplaylist")),
        Err(Error::Io { .. })
    ));
    assert_untouched(&e.store);
}

#[test]
fn nowsza_wersja_z_dodatkowymi_polami_w_v1_wczytuje_sie() {
    let mut e = env();
    let p = e.file("p.tpplaylist");
    let item = item_json(b"ID3 x", "mp3", r#","nowe_pole":{"a":1}"#);
    build_zip(
        &p,
        &format!(
            r#"{{"format":"tpplaylist","version":1,"name":"N","przyszlosc":true,"items":[{item}]}}"#
        ),
        &[],
    );
    let r = e.store.import_playlist(&p).unwrap();
    assert_eq!(r.items, 1);
}

#[test]
fn nazwy_wpisow_archiwum_nie_sa_sciezkami() {
    let mut e = env();
    let data = b"ID3 prawdziwe";
    let p = e.file("t.tpplaylist");
    let outside = e.dir.path().join("evil.mp3");
    build_zip(
        &p,
        &json_with(&item_json(data, "mp3", "")),
        &[
            ("../evil.mp3", b"zly", stored()),
            ("..\\..\\evil.mp3", b"zly", stored()),
            ("/etc/evil.mp3", b"zly", stored()),
            ("C:/evil.mp3", b"zly", stored()),
            (&format!("audio/../{}.mp3", hex(data)), data, stored()),
            (&format!("audio/{}.mp3", hex(data)), data, stored()),
        ],
    );
    let r = e.store.import_playlist(&p).unwrap();
    assert_eq!(r.recordings_added, 1);
    assert!(!outside.exists());
    assert!(!e.dir.path().join("..").join("evil.mp3").exists());
    // W bibliotece jest tylko plik nazwany hashem; nazwa „z katalogami” to tylko opis.
    let files: Vec<_> = std::fs::read_dir(e.store.dirs().library_dir())
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, vec![format!("{}.mp3", hex(data))]);
    let rec = e.store.media_by_hash(&hex(data)).unwrap().unwrap();
    assert_eq!(rec.original_name, "evil.mp3");
}

#[test]
fn nagranie_z_zlym_hashem_jest_pomijane() {
    let mut e = env();
    let p = e.file("h.tpplaylist");
    let declared = b"ID3 deklarowane";
    build_zip(
        &p,
        &json_with(&item_json(declared, "mp3", "")),
        &[(
            &format!("audio/{}.mp3", hex(declared)),
            b"ID3 podmienione",
            stored(),
        )],
    );
    let r = e.store.import_playlist(&p).unwrap();
    assert_eq!(r.recordings_added, 0);
    assert_eq!(r.missing.len(), 1);
    assert_eq!(
        r.warnings,
        vec![ImportWarning::RecordingCorrupt {
            sha256: hex(declared)
        }]
    );
    let rec = e.store.media_by_hash(&hex(declared)).unwrap().unwrap();
    assert!(!e.store.media_path(&rec).exists());
    let n = std::fs::read_dir(e.store.dirs().library_dir())
        .unwrap()
        .count();
    assert_eq!(n, 0, "brak plików, także tymczasowych");
}

#[test]
fn limity_rozmiaru_i_liczby_elementow() {
    let mut e = env();
    let p = e.file("l.tpplaylist");
    let data = vec![0u8; 100_000];
    let json = json_with(&item_json(&data, "wav", ""));
    // „Zip bomb”: mały plik po kompresji, duża treść po rozpakowaniu.
    build_zip(
        &p,
        &json,
        &[(
            &format!("audio/{}.wav", hex(&data)),
            &data,
            CompressionMethod::Deflated,
        )],
    );
    assert!(std::fs::metadata(&p).unwrap().len() < 5_000);
    let small = ImportLimits {
        max_recording_bytes: 50_000,
        ..ImportLimits::default()
    };
    let r = e.store.import_playlist_with(&p, &small).unwrap();
    assert_eq!(
        r.warnings,
        vec![ImportWarning::RecordingTooLarge { sha256: hex(&data) }]
    );
    assert_eq!(r.recordings_added, 0);
    // Łączny budżet nagrań.
    let total = ImportLimits {
        max_total_recording_bytes: 50_000,
        ..ImportLimits::default()
    };
    let r = e.store.import_playlist_with(&p, &total).unwrap();
    assert!(matches!(
        r.warnings[0],
        ImportWarning::RecordingTooLarge { .. }
    ));
    // Z normalnymi limitami nagranie przechodzi.
    // Wcześniejsze importy zostawiły wpis bez pliku – teraz plik jest uzupełniany z archiwum.
    assert_eq!(e.store.import_playlist(&p).unwrap().recordings_added, 1);
    assert!(e.store.missing_media().unwrap().is_empty());

    // Pozostałe limity: twarde błędy bez skutków ubocznych.
    let mut clean = env();
    let expect_too_large = |limits: ImportLimits, path: &Path, s: &mut Store| {
        assert!(matches!(
            s.import_playlist_with(path, &limits),
            Err(Error::PlaylistFileTooLarge(_))
        ));
    };
    expect_too_large(
        ImportLimits {
            max_archive_bytes: 10,
            ..ImportLimits::default()
        },
        &p,
        &mut clean.store,
    );
    expect_too_large(
        ImportLimits {
            max_entries: 0,
            ..ImportLimits::default()
        },
        &p,
        &mut clean.store,
    );
    expect_too_large(
        ImportLimits {
            max_json_bytes: 20,
            ..ImportLimits::default()
        },
        &p,
        &mut clean.store,
    );
    expect_too_large(
        ImportLimits {
            max_items: 0,
            ..ImportLimits::default()
        },
        &p,
        &mut clean.store,
    );
    let many = item_json(
        b"ID3",
        "mp3",
        r#","markers":[{"at":1},{"at":2},{"at":3}],"pauses":[{"at":1,"action":"skip"}]"#,
    );
    build_zip(&p, &json_with(&many), &[]);
    expect_too_large(
        ImportLimits {
            max_modifications: 3,
            ..ImportLimits::default()
        },
        &p,
        &mut clean.store,
    );
    assert_untouched(&clean.store);
}

#[test]
fn json_o_deklarowanym_malym_rozmiarze_ale_duzej_tresci_jest_ograniczony() {
    // Pauzy z samymi spacjami: duży po rozpakowaniu, malutki w ZIP-ie.
    let mut e = env();
    let p = e.file("j.tpplaylist");
    let json = format!("{}{}", json_with(""), " ".repeat(1_000_000));
    build_zip(&p, &json, &[]);
    let limits = ImportLimits {
        max_json_bytes: 100_000,
        ..ImportLimits::default()
    };
    assert!(matches!(
        e.store.import_playlist_with(&p, &limits),
        Err(Error::PlaylistFileTooLarge(_))
    ));
}

#[test]
fn niepoprawne_dane_pozycji() {
    let mut e = env();
    let p = e.file("n.tpplaylist");
    for bad_hash in ["abc", &"g".repeat(64), &"a".repeat(65), "../../x"] {
        let j = json_with(&format!(r#"{{"sha256":"{bad_hash}","ext":"mp3"}}"#));
        build_zip(&p, &j, &[]);
        assert!(
            matches!(
                e.store.import_playlist(&p),
                Err(Error::InvalidPlaylistFile(_))
            ),
            "{bad_hash}"
        );
    }
    assert_untouched(&e.store);
}

#[test]
fn niepoprawne_pauzy_i_znaczniki_sa_pomijane_z_ostrzezeniem() {
    let mut e = env();
    let p = e.file("o.tpplaylist");
    let extra = format!(
        r#","title":"  \u0007Tytuł\n ","pauses":[
            {{"at":10,"action":"length","ms":1500}},
            {{"at":10,"action":"skip"}},
            {{"at":20,"action":"length"}},
            {{"at":30,"action":"eksplozja"}},
            {{"at":{},"action":"skip"}}],
          "markers":[
            {{"at":5,"label":"ok\u0000x","color":16711680}},
            {{"at":6,"label":"zły kolor","color":99999999}},
            {{"at":{},"label":"za daleko"}}]"#,
        u64::MAX,
        u64::MAX
    );
    build_zip(&p, &json_with(&item_json(b"ID3 q", "mp3", &extra)), &[]);
    let r = e.store.import_playlist(&p).unwrap();
    assert_eq!(
        r.warnings,
        vec![
            ImportWarning::InvalidPause { item: 0 },
            ImportWarning::InvalidPause { item: 0 },
            ImportWarning::InvalidPause { item: 0 },
            ImportWarning::InvalidMarker { item: 0 },
        ]
    );
    let items = e.store.items(r.playlist).unwrap();
    assert_eq!(items[0].title.as_deref(), Some("Tytuł"));
    // Ostatnia pauza dla tej samej ramki wygrywa.
    assert_eq!(
        e.store.pause_overrides(items[0].id).unwrap(),
        vec![PauseOverride {
            at: 10,
            action: PauseAction::Skip
        }]
    );
    let markers = e.store.markers(items[0].id).unwrap();
    assert_eq!(markers.len(), 2);
    assert_eq!(markers[0].label, "okx");
    assert_eq!(markers[0].color, Some(0xFF0000));
    assert_eq!(markers[1].color, None);
}

#[test]
fn nazwa_playlisty_z_pliku_jest_oczyszczana_lub_zastepowana() {
    let mut e = env();
    let p = e.file("Moja lista.tpplaylist");
    for (name, expect) in [
        ("  Klasa 3\u{0007}b  ", "Klasa 3b"),
        ("", "Moja lista"),
        ("\n\t", "Moja lista"),
    ] {
        let j = format!(
            r#"{{"format":"tpplaylist","version":1,"name":{},"items":[]}}"#,
            serde_json::to_string(name).unwrap()
        );
        build_zip(&p, &j, &[]);
        let r = e.store.import_playlist(&p).unwrap();
        assert_eq!(r.name, expect);
        assert_eq!(e.store.playlist(r.playlist).unwrap().unwrap().name, expect);
    }
}

#[test]
fn zaszyfrowane_lub_uszkodzone_nagranie_nie_psuje_importu() {
    let mut e = env();
    let p = e.file("u.tpplaylist");
    let data = b"ID3 uszkodzone nagranie".to_vec();
    build_zip(
        &p,
        &json_with(&item_json(&data, "mp3", "")),
        &[(&format!("audio/{}.mp3", hex(&data)), &data, stored())],
    );
    // Psujemy bajt treści nagrania (CRC przestaje się zgadzać).
    let mut bytes = std::fs::read(&p).unwrap();
    let pos = bytes
        .windows(data.len())
        .position(|w| w == data.as_slice())
        .unwrap();
    bytes[pos + 4] ^= 0xFF;
    std::fs::write(&p, &bytes).unwrap();
    let r = e.store.import_playlist(&p).unwrap();
    assert_eq!(r.recordings_added, 0);
    assert_eq!(r.missing.len(), 1);
    assert_eq!(r.warnings.len(), 1);
    assert_eq!(e.store.list_media().unwrap().len(), 1);
}

fn item_with_size(data: &[u8], size: u64, extra: &str) -> String {
    format!(
        r#"{{"sha256":"{}","ext":"mp3","original_name":"n.mp3","size_bytes":{size}{extra}}}"#,
        hex(data)
    )
}

fn library_names(s: &Store) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(s.dirs().library_dir())
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Przegląd Fazy 7, D6: rozmiar w bazie to rzeczywisty rozmiar pliku, nie `size_bytes`
/// z `playlist.json`; nagranie bez pliku ma 0, uzupełniane przy dodaniu pliku.
#[test]
fn import_zapisuje_rzeczywisty_rozmiar_nagrania() {
    let mut e = env();
    let (a, b) = (
        b"ID3 nagranie A".to_vec(),
        b"ID3 nagranie B, dluzsze".to_vec(),
    );
    let huge = 1_000_000_000_000_000_000u64;
    let p = e.file("rozmiar.tpplaylist");
    let entry_a = format!("audio/{}.mp3", hex(&a));
    build_zip(
        &p,
        &json_with(&format!(
            "{},{}",
            item_with_size(&a, huge, ""),
            item_with_size(&b, huge, "")
        )),
        &[(&entry_a, &a, stored())],
    );
    let report = e.store.import_playlist(&p).unwrap();
    assert_eq!((report.recordings_added, report.missing.len()), (1, 1));
    let size = |s: &Store, data: &[u8]| s.media_by_hash(&hex(data)).unwrap().unwrap().size_bytes;
    assert_eq!(size(&e.store, &a), a.len() as u64);
    assert_eq!(size(&e.store, &b), 0, "nagranie bez pliku");

    // Plik o tej treści wskazany później – rozmiar uzupełniony.
    let got = e.store.import_file(&e.audio("b.mp3", &b)).unwrap();
    assert!(got.already_present);
    assert_eq!(got.media.size_bytes, b.len() as u64);
    assert_eq!(size(&e.store, &b), b.len() as u64);

    // Wpis bez pliku uzupełniony z archiwum innej playlisty – też rzeczywisty rozmiar.
    let c = b"ID3 nagranie C".to_vec();
    let only_c = e.file("c.tpplaylist");
    build_zip(&only_c, &json_with(&item_with_size(&c, huge, "")), &[]);
    e.store.import_playlist(&only_c).unwrap();
    let with_c = e.file("c2.tpplaylist");
    let entry_c = format!("audio/{}.mp3", hex(&c));
    build_zip(
        &with_c,
        &json_with(&item_with_size(&c, huge, "")),
        &[(&entry_c, &c, stored())],
    );
    assert_eq!(
        e.store.import_playlist(&with_c).unwrap().recordings_added,
        1
    );
    assert_eq!(size(&e.store, &c), c.len() as u64);
}

/// Przegląd Fazy 7, D5/D6: błąd w trakcie zapisu do bazy (tu wymuszony wyzwalaczem przy
/// wstawianiu znacznika) nie zostawia niczego: playlisty, nowych wpisów, plików w
/// bibliotece – także pliku dołożonego do istniejącego wpisu bez pliku.
#[test]
fn nieudany_import_niczego_nie_zostawia() {
    let mut e = env();
    let (a, b) = (b"ID3 nagranie A".to_vec(), b"ID3 nagranie B".to_vec());
    // A: wpis bez pliku (z wcześniejszego importu bez nagrań).
    let first = e.file("bez.tpplaylist");
    build_zip(&first, &json_with(&item_with_size(&a, 1, "")), &[]);
    let pl = e.store.import_playlist(&first).unwrap().playlist;
    let media_before = e.store.list_media().unwrap();
    let files_before = library_names(&e.store);

    e.store
        .conn()
        .execute_batch(
            "CREATE TEMP TRIGGER awaria BEFORE INSERT ON marker
             BEGIN SELECT RAISE(ABORT, 'awaria testowa'); END;",
        )
        .unwrap();
    let p = e.file("pelna.tpplaylist");
    let (entry_a, entry_b) = (
        format!("audio/{}.mp3", hex(&a)),
        format!("audio/{}.mp3", hex(&b)),
    );
    build_zip(
        &p,
        &json_with(&format!(
            "{},{}",
            item_with_size(&a, 1, ""),
            item_with_size(&b, 1, r#","markers":[{"at":5,"label":"x"}]"#)
        )),
        &[(&entry_a, &a, stored()), (&entry_b, &b, stored())],
    );
    assert!(e.store.import_playlist(&p).is_err());

    let ids: Vec<_> = e.store.playlists().unwrap().iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![pl]);
    assert_eq!(e.store.list_media().unwrap(), media_before);
    assert_eq!(library_names(&e.store), files_before);
    assert_eq!(e.store.missing_media().unwrap().len(), 1);
}
