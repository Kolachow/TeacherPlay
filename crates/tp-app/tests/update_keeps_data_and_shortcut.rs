//! Faza 7: „aktualizacja nie rusza danych i skrótu” (PLAN.md §4.1–4.3, §12).
//!
//! Pełny przebieg w katalogach tymczasowych (TEMP = `D:\DevCache\temp`), bez internetu:
//! 1. stara wersja 1.2.0 z prawdziwymi danymi (`Store`: nagranie, playlista, pauza,
//!    znacznik, sesja), atrapy skrótów `.lnk` (pulpit, menu Start);
//! 2. start przez launcher (`tp_launcher::launch::run`, atrapa procesu potwierdza start);
//! 3. sprawdzenie wydania 1.3.0 na lokalnym serwerze HTTP (127.0.0.1, prawdziwy WinHTTP),
//!    pobranie `SHA256SUMS` i archiwum, weryfikacja (SHA-256, rozmiar, zawartość paczki;
//!    podpis Authenticode zastępuje atrapa – plik testowy nie jest podpisany, prawdziwy
//!    podpis sprawdzają testy `tp-update --test flow`), hook kopii bazy z programu
//!    (`tp_app::update::snapshot_hook`), aktywacja w `current.json`;
//! 4. restart przez launcher → nowa wersja 1.3.0 potwierdza start;
//! 5. „Wróć do poprzedniej wersji” (`UpdateUi::roll_back`) → restart przez launcher → 1.2.0;
//! 6. automatyczna aktualizacja przy `pinned` niczego nie pobiera.
//!
//! Po każdym etapie migawka (lista plików i katalogów, rozmiary, SHA-256, czas modyfikacji)
//! wszystkiego poza katalogiem instalacji: katalog danych i skróty.
//!
//! **Dozwolone zmiany (z planu, jawnie):** w katalogu danych przybywa tylko kopia bazy
//! sprzed aktualizacji `snapshots\1.2.0\{teacherplay.db, snapshot.json}` (§4.2 p. 3,
//! notatka Fazy 5 „baner, rollback ze snapshotem”). Powrót przy tym samym schemacie bazy
//! nie przywraca kopii (decyzja autora 10.12.2026), więc po powrocie dane są identyczne.
//! Atrapa programu nie otwiera bazy – zmiany robione przez samo używanie programu nie są
//! przedmiotem testu. Pliki skrótów nie mogą zmienić ani treści, ani czasu modyfikacji.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use tp_app::update::{snapshot_hook, UpdateUi};
use tp_core::PauseAction;
use tp_launcher::client::LaunchContext;
use tp_launcher::launch::{self, ChildProcess, ExitInfo, LaunchOptions, RunOutcome, Spawner};
use tp_launcher::store::APP_EXE;
use tp_launcher::{AppVersion, CurrentState, InstallLayout, StateStore};
use tp_store::{Command, DataDir, FileRef, NewMarker, Store};
use tp_update::winhttp::WinHttpClient;
use tp_update::{
    AutoOutcome, BlockReason, Decision, InstallMode, Observer, PackageVerifier, Phase,
    UpdateConfig, UpdateError, Updater,
};

fn v(s: &str) -> AppVersion {
    s.parse().unwrap()
}

// ---------------------------------------------------------------------------------------------
// Migawka katalogów
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Dir,
    File {
        size: u64,
        sha256: String,
        modified: SystemTime,
    },
}

type Snapshot = BTreeMap<PathBuf, Entry>;

/// Wszystko pod `root` poza `skip` (ścieżki względne).
fn snapshot(root: &Path, skip: &Path) -> Snapshot {
    fn walk(root: &Path, dir: &Path, skip: &Path, out: &mut Snapshot) {
        for e in fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            if p == skip {
                continue;
            }
            let rel = p.strip_prefix(root).unwrap().to_path_buf();
            let meta = e.metadata().unwrap();
            if meta.is_dir() {
                out.insert(rel, Entry::Dir);
                walk(root, &p, skip, out);
            } else {
                out.insert(
                    rel,
                    Entry::File {
                        size: meta.len(),
                        sha256: tp_store::hash_file(&p).unwrap(),
                        modified: meta.modified().unwrap(),
                    },
                );
            }
        }
    }
    let mut out = Snapshot::new();
    walk(root, root, skip, &mut out);
    out
}

/// Różnice: (dodane, usunięte, zmienione).
fn diff(before: &Snapshot, after: &Snapshot) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let added = after
        .keys()
        .filter(|k| !before.contains_key(*k))
        .cloned()
        .collect();
    let removed = before
        .keys()
        .filter(|k| !after.contains_key(*k))
        .cloned()
        .collect();
    let changed = before
        .iter()
        .filter(|(k, e)| after.get(*k).is_some_and(|a| a != *e))
        .map(|(k, _)| k.clone())
        .collect();
    (added, removed, changed)
}

// ---------------------------------------------------------------------------------------------
// Serwer wydań (127.0.0.1) i archiwum
// ---------------------------------------------------------------------------------------------

struct Server {
    base: String,
    routes: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let routes: Arc<Mutex<BTreeMap<String, Vec<u8>>>> = Arc::default();
        let requests: Arc<Mutex<Vec<String>>> = Arc::default();
        let (r2, q2) = (Arc::clone(&routes), Arc::clone(&requests));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (r3, q3) = (Arc::clone(&r2), Arc::clone(&q2));
                std::thread::spawn(move || serve(stream, &r3, &q3));
            }
        });
        Server {
            base,
            routes,
            requests,
        }
    }

    fn body(&self, path: &str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(path.to_string(), body);
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn serve(
    mut stream: TcpStream,
    routes: &Mutex<BTreeMap<String, Vec<u8>>>,
    requests: &Mutex<Vec<String>>,
) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
            break;
        }
    }
    requests.lock().unwrap().push(path.clone());
    let body = routes.lock().unwrap().get(&path).cloned();
    let (status, body) = match body {
        Some(b) => ("200 OK", b),
        None => ("404 Not Found", b"nie ma".to_vec()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
    let _ = stream.flush();
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Archiwum ZIP bez kompresji (metoda Stored – dozwolona przez tp-update), bez dodatkowych
/// zależności testu.
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data) in entries {
        let offset = out.len() as u32;
        let (crc, len, n) = (crc32(data), data.len() as u32, name.len() as u16);
        let mut common = Vec::new();
        common.extend_from_slice(&20u16.to_le_bytes()); // wersja potrzebna
        common.extend_from_slice(&0u16.to_le_bytes()); // flagi
        common.extend_from_slice(&0u16.to_le_bytes()); // Stored
        common.extend_from_slice(&0u16.to_le_bytes()); // czas
        common.extend_from_slice(&0x21u16.to_le_bytes()); // data 1980-01-01
        common.extend_from_slice(&crc.to_le_bytes());
        common.extend_from_slice(&len.to_le_bytes());
        common.extend_from_slice(&len.to_le_bytes());
        common.extend_from_slice(&n.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes()); // pole dodatkowe
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // wersja twórcy
        central.extend_from_slice(&common);
        central.extend_from_slice(&[0; 6]); // komentarz, dysk, atrybuty wewnętrzne
        central.extend_from_slice(&0u32.to_le_bytes()); // atrybuty zewnętrzne
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let (cd_offset, cd_len, count) = (out.len() as u32, central.len() as u32, entries.len() as u16);
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn sha256_hex(dir: &Path, bytes: &[u8]) -> String {
    let p = dir.join("hash.tmp");
    fs::write(&p, bytes).unwrap();
    let h = tp_store::hash_file(&p).unwrap();
    fs::remove_file(p).unwrap();
    h
}

// ---------------------------------------------------------------------------------------------
// Atrapy: weryfikator podpisu, obserwator, proces programu
// ---------------------------------------------------------------------------------------------

/// Zawartość paczki jak w produkcji (`check_version_dir`); podpis – atrapa (plik testowy
/// nie jest podpisany).
struct PackageOnlyVerifier;

impl PackageVerifier for PackageOnlyVerifier {
    fn verify(&self, dir: &Path, _version: &AppVersion) -> Result<(), UpdateError> {
        tp_launcher::package::check_version_dir(dir)
            .map_err(|e| UpdateError::UnsafeArchive(e.to_string()))
    }
}

#[derive(Default)]
struct Phases(Mutex<Vec<String>>);

impl Observer for Phases {
    fn phase(&self, p: Phase) {
        let name = format!("{p:?}");
        let name = name
            .split(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap()
            .to_string();
        let mut v = self.0.lock().unwrap();
        if v.last() != Some(&name) {
            v.push(name);
        }
    }
}

/// Atrapa `teacherplay-app.exe`: potwierdza start (jak tp-app po utworzeniu okna) i kończy
/// się kodem 0. Zapamiętuje wersję i kontekst uruchomienia (zmienne od launchera).
#[derive(Default)]
struct FakeApp {
    launched: Vec<(String, LaunchContext)>,
}

struct FakeChild(Option<LaunchContext>);

impl ChildProcess for FakeChild {
    fn try_wait(&mut self) -> io::Result<Option<ExitInfo>> {
        if let Some(ctx) = self.0.take() {
            ctx.confirm_started().unwrap();
        }
        Ok(Some(ExitInfo {
            success: true,
            code: Some(0),
        }))
    }
}

impl Spawner for FakeApp {
    type Child = FakeChild;
    fn spawn(
        &mut self,
        exe: &Path,
        _args: &[OsString],
        env: &[(OsString, OsString)],
    ) -> io::Result<FakeChild> {
        assert!(
            exe.is_file(),
            "launcher uruchamia nieistniejący plik {exe:?}"
        );
        let ver = exe.parent().unwrap().file_name().unwrap();
        let ctx = LaunchContext::from_env_with(|k| {
            env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        })
        .expect("zmienne launchera");
        self.launched
            .push((ver.to_string_lossy().into_owned(), ctx.clone()));
        Ok(FakeChild(Some(ctx)))
    }
}

fn launch_opts() -> LaunchOptions {
    LaunchOptions {
        startup_timeout: Duration::from_secs(5),
        poll_interval: Duration::from_millis(5),
        ..LaunchOptions::default()
    }
}

/// Uruchomienie przez launcher; zwraca kontekst, z którym wystartował program.
fn launcher_start(layout: &InstallLayout, expected: &str) -> LaunchContext {
    let mut app = FakeApp::default();
    let rep = launch::run(layout, &[], &mut app, &launch_opts()).unwrap();
    assert_eq!(rep.outcome, Some(RunOutcome::Confirmed(v(expected))));
    assert_eq!(app.launched.len(), 1, "jeden proces programu");
    let (ver, ctx) = app.launched.pop().unwrap();
    assert_eq!(ver, expected);
    ctx
}

// ---------------------------------------------------------------------------------------------
// Dane użytkownika i skróty
// ---------------------------------------------------------------------------------------------

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tp-audio/tests/fixtures/tone.wav")
}

/// Minimalny nagłówek Shell Link (MS-SHLLINK: rozmiar 0x4C + CLSID) – atrapa skrótu.
fn fake_lnk(target: &Path) -> Vec<u8> {
    let mut b = vec![0u8; 0x4C];
    b[0] = 0x4C;
    b[4..20].copy_from_slice(&[
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ]);
    b.extend_from_slice(target.to_string_lossy().as_bytes()); // do rozpoznania w hex
    b
}

/// Dane starej wersji: nagranie w bibliotece, playlista z pozycją, zmiana pauzy, znacznik,
/// sesja zapisana przy zamknięciu.
fn make_user_data(dirs: &DataDir) -> usize {
    let mut store = Store::open(dirs.clone()).unwrap();
    let media = store.import_file(&fixture()).unwrap().media;
    let pl = store.create_playlist("Lekcja 5 – nagrania").unwrap();
    let item = store
        .add_media_to_playlist(pl, media.id)
        .unwrap()
        .created_items[0];
    store
        .execute(
            pl,
            Command::set_pause(item, 11_025, Some(PauseAction::Length { ms: 2_500 })),
        )
        .unwrap();
    store
        .execute(
            pl,
            Command::add_marker(
                item,
                NewMarker {
                    at: 30_000,
                    label: "Zadanie 2a".into(),
                    color: None,
                },
            ),
        )
        .unwrap();
    store.set_setting("update.seen_version", "1.2.0").unwrap();
    let mut session = store.load_session().unwrap().state;
    session.files.panel = vec![FileRef::item(media.id, item)];
    session.files.selected = Some(FileRef::item(media.id, item));
    session.open_playlist = Some(pl);
    session.playback.tempo = 0.75;
    store.save_session_on_exit(&session).unwrap();
    store.list_media().unwrap().len()
}

/// Liczba wierszy – na kopii pliku w osobnym katalogu: nawet połączenie tylko do odczytu
/// zostawia przy bazie w trybie WAL pliki `-shm`/`-wal`, a to zmieniłoby migawkę.
fn count_rows(db: &Path, table: &str) -> i64 {
    let tmp = tempfile::tempdir().unwrap();
    let copy = tmp.path().join("kopia.db");
    fs::copy(db, &copy).unwrap();
    let c = rusqlite::Connection::open(&copy).unwrap();
    c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// Test
// ---------------------------------------------------------------------------------------------

#[test]
fn aktualizacja_i_powrot_nie_ruszaja_danych_ani_skrotu() {
    let root = tempfile::Builder::new()
        .prefix("tp-update-keeps-")
        .tempdir()
        .unwrap();
    let root = root.path();
    // Instalacja per-user (§4.1): launcher, `current.json`, `versions\`.
    let install = root.join("Local").join("Programs").join("TeacherPlay");
    fs::create_dir_all(install.join("versions").join("1.2.0")).unwrap();
    fs::write(install.join("TeacherPlay.exe"), b"MZ launcher").unwrap();
    fs::write(
        install.join("versions").join("1.2.0").join(APP_EXE),
        b"MZ app 1.2.0",
    )
    .unwrap();
    let layout = InstallLayout::single_dir(&install);
    let state = StateStore::new(&install);
    state
        .update(|s| *s = CurrentState::new(v("1.2.0"), None))
        .unwrap();

    // Dane (%APPDATA%\TeacherPlay) i skróty (pulpit, menu Start).
    let data = root.join("Roaming").join("TeacherPlay");
    let dirs = DataDir::new(&data);
    let media_count = make_user_data(&dirs);
    let desktop = root.join("Desktop").join("TeacherPlay.lnk");
    let start_menu = root
        .join("Roaming")
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("TeacherPlay.lnk");
    for lnk in [&desktop, &start_menu] {
        fs::create_dir_all(lnk.parent().unwrap()).unwrap();
        fs::write(lnk, fake_lnk(&install.join("TeacherPlay.exe"))).unwrap();
    }
    let launcher_before = snapshot(&install, &install.join("versions"))
        .remove(Path::new("TeacherPlay.exe"))
        .unwrap();
    let s0 = snapshot(root, &install);
    assert!(s0.contains_key(Path::new(r"Roaming\TeacherPlay\teacherplay.db")));
    assert!(s0
        .keys()
        .any(|k| k.starts_with(r"Roaming\TeacherPlay\library")));

    // 1. Start starej wersji przez launcher.
    let ctx_old = launcher_start(&layout, "1.2.0");

    // 2. Wydanie 1.3.0 na serwerze lokalnym (kształt jak GitHub Releases).
    let srv = Server::start();
    let zip_name = "teacherplay-app-1.3.0.zip";
    let zip = stored_zip(&[
        (APP_EXE, b"MZ app 1.3.0".as_slice()),
        ("LICENSE", b"GPL-3.0-or-later".as_slice()),
    ]);
    let sums = format!("{}  {zip_name}\n", sha256_hex(root, &zip));
    srv.body(
        "/repos/Kolachow/TeacherPlay/releases/latest",
        format!(
            r#"{{"tag_name":"v1.3.0","draft":false,"prerelease":false,"assets":[
                {{"name":"{zip_name}","size":{},"state":"uploaded"}},
                {{"name":"SHA256SUMS","size":{},"state":"uploaded"}}]}}"#,
            zip.len(),
            sums.len()
        )
        .into_bytes(),
    );
    let dl = "/Kolachow/TeacherPlay/releases/download/v1.3.0";
    srv.body(&format!("{dl}/SHA256SUMS"), sums.into_bytes());
    srv.body(&format!("{dl}/{zip_name}"), zip);

    let updater_for = |ctx: &LaunchContext| {
        let mut config = UpdateConfig::github(ctx.version.clone());
        config.api_base = srv.base.clone();
        config.download_base = srv.base.clone();
        config.allow_insecure_loopback = true;
        let client = WinHttpClient::with_insecure_loopback(&config.user_agent).unwrap();
        Updater::new(
            config,
            ctx.store(),
            Arc::new(client),
            Arc::new(PackageOnlyVerifier),
        )
        .with_before_activate(snapshot_hook(Some(dirs.clone())))
    };

    // 3. Sprawdzenie → pobranie → weryfikacja → hook (kopia bazy) → aktywacja.
    let up = updater_for(&ctx_old);
    let phases = Phases::default();
    let check = up.check(&phases).unwrap();
    assert_eq!(check.decision, Decision::Install);
    let release = check.release.unwrap();
    assert_eq!(release.version, v("1.3.0"));
    let installed = up.install(&release, InstallMode::Auto, &phases).unwrap();
    assert!(installed.downloaded);
    assert_eq!(
        *phases.0.lock().unwrap(),
        ["Checking", "Downloading", "Verifying", "Installing"],
        "etapy aktualizacji"
    );
    assert_eq!(
        srv.requests(),
        [
            "/repos/Kolachow/TeacherPlay/releases/latest".to_string(),
            format!("{dl}/SHA256SUMS"),
            format!("{dl}/{zip_name}"),
        ]
    );
    let s = state.read().unwrap().state;
    assert_eq!(
        (s.active.clone(), s.previous.clone()),
        (v("1.3.0"), Some(v("1.2.0")))
    );
    assert_eq!(
        fs::read(install.join("versions").join("1.3.0").join(APP_EXE)).unwrap(),
        b"MZ app 1.3.0"
    );

    // Dane i skróty po aktualizacji: jedyna dozwolona zmiana – kopia bazy 1.2.0 (katalog
    // `snapshots\` tworzy już `Store::open`).
    let s1 = snapshot(root, &install);
    let allowed_added: Vec<PathBuf> = [
        r"Roaming\TeacherPlay\snapshots\1.2.0",
        r"Roaming\TeacherPlay\snapshots\1.2.0\snapshot.json",
        r"Roaming\TeacherPlay\snapshots\1.2.0\teacherplay.db",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    let (added, removed, changed) = diff(&s0, &s1);
    assert_eq!(added, allowed_added, "po aktualizacji przybyło");
    assert!(removed.is_empty(), "po aktualizacji zniknęło: {removed:?}");
    assert!(
        changed.is_empty(),
        "po aktualizacji zmieniło się: {changed:?}"
    );
    // Kopia zawiera te same dane co baza.
    let copy = data.join("snapshots").join("1.2.0").join("teacherplay.db");
    for table in [
        "media",
        "playlist",
        "playlist_item",
        "segment_override",
        "marker",
    ] {
        assert_eq!(
            count_rows(&copy, table),
            count_rows(&dirs.db_path(), table),
            "kopia bazy: tabela {table}"
        );
    }
    assert_eq!(count_rows(&copy, "media"), media_count as i64);

    // 4. Restart przez launcher – nowa wersja.
    let ctx_new = launcher_start(&layout, "1.3.0");
    assert_eq!(snapshot(root, &install), s1, "start nowej wersji");

    // 5. „Wróć do poprzedniej wersji” w nowej wersji → restart przez launcher.
    let mut ui = UpdateUi::new(Some(ctx_new));
    assert!(ui.request_roll_back(), "powrót dostępny");
    assert_eq!(ui.roll_back().unwrap(), v("1.2.0"));
    let s = state.read().unwrap().state;
    assert_eq!((s.active.clone(), s.pinned), (v("1.2.0"), true));
    let ctx_back = launcher_start(&layout, "1.2.0");

    // 6. Stara wersja przy `pinned`: wydanie widoczne, ale bez pobierania.
    let before = srv.requests().len();
    let out = updater_for(&ctx_back).run_auto(&Phases::default()).unwrap();
    assert!(
        matches!(
            out,
            AutoOutcome::Blocked {
                reason: BlockReason::Pinned,
                ..
            }
        ),
        "{out:?}"
    );
    assert_eq!(srv.requests().len(), before + 1, "tylko zapytanie do API");

    // Po powrocie: dane i skróty jak po aktualizacji (ten sam schemat – bez przywracania).
    let s2 = snapshot(root, &install);
    let (added, removed, changed) = diff(&s1, &s2);
    assert!(
        added.is_empty() && removed.is_empty() && changed.is_empty(),
        "po powrocie: dodane {added:?}, usunięte {removed:?}, zmienione {changed:?}"
    );
    for lnk in [&desktop, &start_menu] {
        let rel = lnk.strip_prefix(root).unwrap();
        assert_eq!(s0.get(rel), s2.get(rel), "skrót {rel:?}");
    }
    // Launcher (cel skrótu) nietknięty; obie wersje na dysku (najwyżej 2, §4.1).
    let launcher_after = snapshot(&install, &install.join("versions"))
        .remove(Path::new("TeacherPlay.exe"))
        .unwrap();
    assert_eq!(launcher_before, launcher_after, "launcher");
    let mut versions: Vec<String> = fs::read_dir(install.join("versions"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    versions.sort();
    assert_eq!(versions, ["1.2.0", "1.3.0"]);
    // Baza otwiera się w starej wersji bez przywracania kopii i bez utraty danych.
    let opened =
        Store::open_for_app(dirs.clone(), &UpdateUi::new(Some(ctx_old)).open_options()).unwrap();
    assert!(opened.restored.is_none());
    assert_eq!(opened.store.list_media().unwrap().len(), media_count);
    assert_eq!(opened.store.playlists().unwrap().len(), 1);
}
