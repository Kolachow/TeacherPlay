//! „Sprawdź aktualizacje teraz” (PLAN.md §13) na serwerze wydań 127.0.0.1 z prawdziwym
//! WinHTTP: wynik „najnowsza wersja”, nowa wersja pobrana w tle jak przy automatycznym
//! sprawdzeniu („Uruchom ponownie”), `pinned` – tylko informacja bez pobierania, brak
//! sieci – „Brak połączenia z GitHub” bez banera błędu, brak równoległych sprawdzeń
//! (także z automatycznym przy starcie). Katalogi tymczasowe; nic poza nimi.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tp_app::update::{Banner, CheckStatus, UpdateUi, UpdaterFactory};
use tp_launcher::client::LaunchContext;
use tp_launcher::store::APP_EXE;
use tp_launcher::{AppVersion, CurrentState, StateStore};
use tp_update::winhttp::WinHttpClient;
use tp_update::{BlockReason, PackageVerifier, UpdateConfig, UpdateError, Updater};

const LATEST: &str = "/repos/Kolachow/TeacherPlay/releases/latest";

fn v(s: &str) -> AppVersion {
    s.parse().unwrap()
}

// ---------------------------------------------------------------------------------------------
// Serwer wydań (127.0.0.1)
// ---------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Server {
    base: String,
    routes: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    requests: Arc<Mutex<Vec<String>>>,
    /// Opóźnienie odpowiedzi na zapytanie o najnowsze wydanie.
    delay: Arc<Mutex<Duration>>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let srv = Server {
            base: format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port()),
            routes: Arc::default(),
            requests: Arc::default(),
            delay: Arc::default(),
        };
        let s2 = srv.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let s3 = s2.clone();
                std::thread::spawn(move || s3.serve(stream));
            }
        });
        srv
    }

    fn body(&self, path: &str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(path.to_string(), body);
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn serve(&self, mut stream: TcpStream) {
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
        self.requests.lock().unwrap().push(path.clone());
        if path == LATEST {
            let delay = *self.delay.lock().unwrap();
            std::thread::sleep(delay);
        }
        let body = self.routes.lock().unwrap().get(&path).cloned();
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

    /// Wydanie `ver` (kształt jak GitHub Releases): API, `SHA256SUMS`, archiwum.
    fn publish(&self, tmp: &Path, ver: &str) {
        let zip_name = format!("teacherplay-app-{ver}.zip");
        let zip = stored_zip(&[(APP_EXE, format!("MZ app {ver}").as_bytes())]);
        let sums = format!("{}  {zip_name}\n", sha256_hex(tmp, &zip));
        self.body(
            LATEST,
            format!(
                r#"{{"tag_name":"v{ver}","draft":false,"prerelease":false,"assets":[
                    {{"name":"{zip_name}","size":{},"state":"uploaded"}},
                    {{"name":"SHA256SUMS","size":{},"state":"uploaded"}}]}}"#,
                zip.len(),
                sums.len()
            )
            .into_bytes(),
        );
        let dl = format!("/Kolachow/TeacherPlay/releases/download/v{ver}");
        self.body(&format!("{dl}/SHA256SUMS"), sums.into_bytes());
        self.body(&format!("{dl}/{zip_name}"), zip);
    }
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

/// Archiwum ZIP bez kompresji (metoda Stored).
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data) in entries {
        let offset = out.len() as u32;
        let (crc, len, n) = (crc32(data), data.len() as u32, name.len() as u16);
        let mut common = Vec::new();
        common.extend_from_slice(&20u16.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common.extend_from_slice(&0x21u16.to_le_bytes());
        common.extend_from_slice(&crc.to_le_bytes());
        common.extend_from_slice(&len.to_le_bytes());
        common.extend_from_slice(&len.to_le_bytes());
        common.extend_from_slice(&n.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&common);
        central.extend_from_slice(&[0; 6]);
        central.extend_from_slice(&0u32.to_le_bytes());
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

/// Zawartość paczki jak w produkcji; podpis – atrapa (plik testowy nie jest podpisany).
struct PackageOnlyVerifier;

impl PackageVerifier for PackageOnlyVerifier {
    fn verify(&self, dir: &Path, _version: &AppVersion) -> Result<(), UpdateError> {
        tp_launcher::package::check_version_dir(dir)
            .map_err(|e| UpdateError::UnsafeArchive(e.to_string()))
    }
}

// ---------------------------------------------------------------------------------------------
// Instalacja w katalogu tymczasowym
// ---------------------------------------------------------------------------------------------

struct Install {
    root: tempfile::TempDir,
    ctx: LaunchContext,
}

impl Install {
    /// Per-user: `current.json` (aktywna `active`) i `versions\<active>\`.
    fn new(active: &str, pinned: bool) -> Install {
        let root = tempfile::Builder::new()
            .prefix("tp-check-now-")
            .tempdir()
            .unwrap();
        let dir = root.path().join("TeacherPlay");
        let exe = dir.join("versions").join(active).join(APP_EXE);
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, format!("MZ app {active}")).unwrap();
        StateStore::new(&dir)
            .update(|s| {
                *s = CurrentState::new(v(active), None);
                s.pinned = pinned;
            })
            .unwrap();
        let ctx = LaunchContext {
            state_dir: dir,
            version: v(active),
            launch_id: None,
            launcher_exe: None,
        };
        Install { root, ctx }
    }

    fn state(&self) -> CurrentState {
        self.ctx.store().read().unwrap().state
    }

    fn versions(&self) -> Vec<String> {
        let mut out: Vec<String> = fs::read_dir(self.ctx.state_dir.join("versions"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        out.sort();
        out
    }

    /// Okno programu z aktualizatorem wskazującym `base` (serwer na 127.0.0.1).
    fn ui(&self, base: &str) -> UpdateUi {
        let base = base.to_owned();
        let factory: UpdaterFactory = Arc::new(move |ctx: &LaunchContext| {
            let mut config = UpdateConfig::github(ctx.version.clone());
            config.api_base = base.clone();
            config.download_base = base.clone();
            config.allow_insecure_loopback = true;
            let client = WinHttpClient::with_insecure_loopback(&config.user_agent)?;
            Ok(Updater::new(
                config,
                ctx.store(),
                Arc::new(client),
                Arc::new(PackageOnlyVerifier),
            ))
        });
        UpdateUi::new(Some(self.ctx.clone())).with_updater_factory(factory)
    }
}

/// Czeka na koniec sprawdzania (wynik inny niż „w trakcie”).
fn wait(ui: &UpdateUi) -> CheckStatus {
    let start = Instant::now();
    loop {
        if let Some(s) = ui.check_status() {
            if !s.busy() {
                return s;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "sprawdzanie trwa zbyt długo: {:?}",
            ui.check_status()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn no_repaint() -> tp_app::update::Repaint {
    Arc::new(|| {})
}

// ---------------------------------------------------------------------------------------------
// Testy
// ---------------------------------------------------------------------------------------------

#[test]
fn najnowsza_wersja() {
    let inst = Install::new("1.2.0", false);
    let srv = Server::start();
    srv.publish(inst.root.path(), "1.2.0");
    let mut ui = inst.ui(&srv.base);
    assert_eq!(ui.settings().check, None, "przed kliknięciem bez wyniku");
    assert!(ui.check_now());
    assert_eq!(
        wait(&ui),
        CheckStatus::UpToDate {
            version: "1.2.0".into()
        }
    );
    assert_eq!(srv.requests(), [LATEST]);
    assert_eq!(inst.versions(), ["1.2.0"]);
    // Kolejne kliknięcie – nowe sprawdzenie.
    assert!(ui.check_now());
    wait(&ui);
    assert_eq!(srv.requests(), [LATEST, LATEST]);
}

#[test]
fn nowa_wersja_jak_przy_automatycznym_sprawdzeniu() {
    let inst = Install::new("1.2.0", false);
    let srv = Server::start();
    srv.publish(inst.root.path(), "1.3.0");
    let mut ui = inst.ui(&srv.base);
    assert!(ui.check_now());
    assert_eq!(
        wait(&ui),
        CheckStatus::Ready {
            version: "1.3.0".into()
        }
    );
    // Pobrana w tle i aktywna od następnego uruchomienia; baner „Uruchom ponownie”.
    let s = inst.state();
    assert_eq!((s.active, s.previous), (v("1.3.0"), Some(v("1.2.0"))));
    assert_eq!(inst.versions(), ["1.2.0", "1.3.0"]);
    assert!(ui.settings().restart_ready);
    assert!(ui
        .banners()
        .iter()
        .any(|b| matches!(b, Banner::Installed { .. })));
    assert_eq!(srv.requests().len(), 3, "API, SHA256SUMS, archiwum");
    // Ponowne kliknięcie nie sprawdza drugi raz (nowa wersja czeka na restart).
    assert!(!ui.check_now());
    assert_eq!(
        ui.check_status(),
        Some(CheckStatus::Ready {
            version: "1.3.0".into()
        })
    );
    assert_eq!(srv.requests().len(), 3);
}

#[test]
fn pinned_tylko_informuje() {
    let inst = Install::new("1.2.0", true);
    let srv = Server::start();
    srv.publish(inst.root.path(), "1.3.0");
    let mut ui = inst.ui(&srv.base);
    assert!(ui.check_now());
    let st = wait(&ui);
    assert_eq!(
        st,
        CheckStatus::Available {
            version: "1.3.0".into(),
            reason: BlockReason::Pinned
        }
    );
    assert_eq!(st.key(), "upd-check-paused");
    // Nic nie pobrano ani nie zainstalowano.
    assert_eq!(srv.requests(), [LATEST]);
    let s = inst.state();
    assert_eq!((s.active, s.pinned), (v("1.2.0"), true));
    assert_eq!(inst.versions(), ["1.2.0"]);
    assert!(!ui.settings().restart_ready);
}

#[test]
fn brak_sieci() {
    let inst = Install::new("1.2.0", false);
    // Port, na którym nikt nie słucha (127.0.0.1).
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut ui = inst.ui(&format!("http://127.0.0.1:{port}"));
    assert!(ui.check_now());
    let st = wait(&ui);
    assert_eq!(st, CheckStatus::Offline);
    assert_eq!(st.key(), "upd-check-offline");
    // Wynik tylko przy przycisku – bez banera błędu (sala bez internetu).
    assert!(ui.banners().is_empty(), "{:?}", ui.banners());
    assert_eq!(inst.versions(), ["1.2.0"]);
    // Przycisk znów aktywny – można spróbować ponownie.
    assert!(!ui.settings().check.unwrap().busy());
}

#[test]
fn bez_rownoleglych_sprawdzen() {
    let inst = Install::new("1.2.0", false);
    let srv = Server::start();
    srv.publish(inst.root.path(), "1.2.0");
    *srv.delay.lock().unwrap() = Duration::from_millis(1500);
    let mut ui = inst.ui(&srv.base);
    // Automatyczne sprawdzenie przy starcie trwa – kliknięcie nie startuje drugiego,
    // tylko pokazuje jego postęp i wynik.
    ui.start(None, no_repaint());
    assert!(!ui.check_now());
    let st = ui.check_status().unwrap();
    assert!(st.busy(), "{st:?}");
    assert!(ui.settings().check.unwrap().busy(), "przycisk nieaktywny");
    assert!(!ui.check_now());
    assert_eq!(
        wait(&ui),
        CheckStatus::UpToDate {
            version: "1.2.0".into()
        }
    );
    assert_eq!(srv.requests(), [LATEST], "jedno zapytanie");

    // Sprawdzenie na żądanie trwa – drugie kliknięcie też nic nie startuje.
    assert!(ui.check_now());
    assert!(!ui.check_now());
    wait(&ui);
    assert_eq!(srv.requests(), [LATEST, LATEST]);
}

#[test]
fn bez_launchera_nie_sprawdza() {
    let mut ui = UpdateUi::new(None);
    assert!(!ui.check_now());
    assert_eq!(ui.check_status(), None);
    assert!(!ui.settings().managed);
}
