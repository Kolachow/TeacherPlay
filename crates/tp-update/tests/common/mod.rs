//! Wspólne narzędzia testów tp-update: instalacja w katalogu tymczasowym, atrapa HTTP,
//! atrapa weryfikatora, budowanie wydań.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use tp_launcher::store::APP_EXE;
use tp_launcher::{AppVersion, CurrentState, StateStore};
use tp_update::http::{HttpClient, Request, Sink};
use tp_update::manifest::to_hex;
use tp_update::{HttpError, Observer, PackageVerifier, Phase, UpdateConfig, UpdateError, Updater};
use zip::write::SimpleFileOptions;

pub const API: &str = "https://api.test";
pub const DL: &str = "https://dl.test";

pub fn v(s: &str) -> AppVersion {
    s.parse().unwrap()
}

/// Odpowiedź atrapy.
#[derive(Clone)]
pub enum Route {
    Body(Vec<u8>),
    Status(u16),
    /// Część treści, potem zerwane połączenie.
    Break(Vec<u8>, usize),
}

#[derive(Clone, Default)]
pub struct FakeHttp {
    routes: Arc<Mutex<HashMap<String, Route>>>,
    log: Arc<Mutex<Vec<String>>>,
}

impl FakeHttp {
    pub fn set(&self, url: &str, r: Route) {
        self.routes.lock().unwrap().insert(url.to_string(), r);
    }
    pub fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    pub fn clear_log(&self) {
        self.log.lock().unwrap().clear();
    }
}

impl HttpClient for FakeHttp {
    fn get(&self, req: &Request<'_>, sink: &mut Sink<'_>) -> Result<(), UpdateError> {
        self.log.lock().unwrap().push(req.url.to_string());
        let route = self.routes.lock().unwrap().get(req.url).cloned();
        match route {
            None => Err(HttpError::Status {
                code: 404,
                rate_limited: false,
            }
            .into()),
            Some(Route::Status(code)) => Err(HttpError::Status {
                code,
                rate_limited: code == 429,
            }
            .into()),
            Some(Route::Body(b)) => {
                for c in b.chunks(4096) {
                    sink(c)?;
                }
                Ok(())
            }
            Some(Route::Break(b, n)) => {
                for c in b[..n].chunks(4096) {
                    sink(c)?;
                }
                Err(HttpError::Network(12030).into())
            }
        }
    }
}

/// Atrapa weryfikatora: zawartość paczki jak w produkcji, podpis „dobry” albo odrzucony.
#[derive(Clone, Default)]
pub struct FakeVerifier {
    pub reject: bool,
    pub calls: Arc<Mutex<Vec<(PathBuf, String)>>>,
}

impl PackageVerifier for FakeVerifier {
    fn verify(&self, dir: &Path, version: &AppVersion) -> Result<(), UpdateError> {
        self.calls
            .lock()
            .unwrap()
            .push((dir.to_path_buf(), version.to_string()));
        tp_launcher::package::check_version_dir(dir)
            .map_err(|e| UpdateError::UnsafeArchive(e.to_string()))?;
        if self.reject {
            return Err(UpdateError::Signature(
                tp_launcher::trust::TrustError::NotSigned,
            ));
        }
        Ok(())
    }
}

/// Zapamiętuje etapy.
#[derive(Default)]
pub struct Recorder {
    pub phases: Mutex<Vec<Phase>>,
    pub cancel: bool,
}

impl Observer for Recorder {
    fn phase(&self, p: Phase) {
        self.phases.lock().unwrap().push(p);
    }
    fn is_cancelled(&self) -> bool {
        self.cancel
    }
}

pub fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (n, d) in entries {
        w.start_file(*n, o).unwrap();
        w.write_all(d).unwrap();
    }
    w.finish().unwrap().into_inner()
}

pub fn sha256_hex(b: &[u8]) -> String {
    to_hex(Sha256::digest(b).as_slice())
}

/// Instalacja w katalogu tymczasowym + „dane użytkownika” i „skrót” obok (nie mogą się
/// zmienić).
pub struct Env {
    pub root: tempfile::TempDir,
    pub state_dir: PathBuf,
    pub http: FakeHttp,
    pub verifier: FakeVerifier,
    pub config: UpdateConfig,
}

impl Env {
    /// `installed` – wersje w `versions\`, `active`/`previous` – `current.json`.
    pub fn new(installed: &[&str], active: &str, previous: Option<&str>) -> Env {
        let root = tempfile::tempdir().unwrap();
        let state_dir = root.path().join("TeacherPlay");
        for ver in installed {
            let d = state_dir.join("versions").join(ver);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join(APP_EXE), format!("MZ stara {ver}")).unwrap();
        }
        let state = CurrentState::new(v(active), previous.map(v));
        tp_launcher::fsutil::atomic_write(&state_dir.join("current.json"), &state.to_json())
            .unwrap();
        // Dane użytkownika i skrót – poza zasięgiem aktualizacji.
        let data = root.path().join("AppData").join("TeacherPlay");
        fs::create_dir_all(data.join("library")).unwrap();
        fs::write(data.join("teacherplay.db"), b"SQLite format 3\0 dane").unwrap();
        fs::write(data.join("library").join("abc.mp3"), b"ID3 audio").unwrap();
        let desktop = root.path().join("Desktop");
        fs::create_dir_all(&desktop).unwrap();
        fs::write(desktop.join("TeacherPlay.lnk"), b"L\0\0\0 skrot").unwrap();
        let mut config = UpdateConfig::github(v(active));
        config.api_base = API.into();
        config.download_base = DL.into();
        Env {
            root,
            state_dir,
            http: FakeHttp::default(),
            verifier: FakeVerifier::default(),
            config,
        }
    }

    pub fn store(&self) -> StateStore {
        StateStore::new(&self.state_dir)
    }

    pub fn updater(&self) -> Updater {
        Updater::new(
            self.config.clone(),
            self.store(),
            Arc::new(self.http.clone()),
            Arc::new(self.verifier.clone()),
        )
    }

    pub fn latest_url(&self) -> String {
        format!("{API}/repos/Kolachow/TeacherPlay/releases/latest")
    }

    pub fn asset_url(&self, ver: &str, name: &str) -> String {
        format!("{DL}/Kolachow/TeacherPlay/releases/download/v{ver}/{name}")
    }

    /// Publikuje wydanie: API, `SHA256SUMS` (domyślnie poprawny) i archiwum.
    pub fn publish(&self, ver: &str, zip: &[u8], sums: Option<String>) {
        let name = format!("teacherplay-app-{ver}.zip");
        let sums = sums.unwrap_or_else(|| {
            format!(
                "{}  {name}\n{}  TeacherPlay-setup-{ver}.exe\n",
                sha256_hex(zip),
                sha256_hex(b"setup")
            )
        });
        self.publish_raw(ver, zip, zip.len() as u64, sums.as_bytes());
    }

    pub fn publish_raw(&self, ver: &str, zip: &[u8], api_size: u64, sums: &[u8]) {
        let name = format!("teacherplay-app-{ver}.zip");
        let json = format!(
            r#"{{"tag_name":"v{ver}","draft":false,"prerelease":false,"assets":[
                {{"name":"{name}","size":{api_size},"state":"uploaded"}},
                {{"name":"SHA256SUMS","size":{},"state":"uploaded"}},
                {{"name":"TeacherPlay-setup-{ver}.exe","size":5,"state":"uploaded"}}]}}"#,
            sums.len()
        );
        self.http
            .set(&self.latest_url(), Route::Body(json.into_bytes()));
        self.http.set(
            &self.asset_url(ver, "SHA256SUMS"),
            Route::Body(sums.to_vec()),
        );
        self.http
            .set(&self.asset_url(ver, &name), Route::Body(zip.to_vec()));
    }

    pub fn state(&self) -> CurrentState {
        self.store().read().unwrap().state
    }

    /// Nazwy w `versions\` (posortowane).
    pub fn versions(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.state_dir.join("versions"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    /// Skróty wszystkich plików poza katalogiem stanu (dane użytkownika, skrót).
    pub fn outside_snapshot(&self) -> BTreeMap<PathBuf, String> {
        let mut out = BTreeMap::new();
        snapshot(self.root.path(), &self.state_dir, &mut out);
        out
    }
}

fn snapshot(dir: &Path, skip: &Path, out: &mut BTreeMap<PathBuf, String>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p == skip {
            continue;
        }
        if p.is_dir() {
            snapshot(&p, skip, out);
        } else {
            out.insert(p.clone(), sha256_hex(&fs::read(&p).unwrap()));
        }
    }
}

pub fn new_package(ver: &str) -> Vec<u8> {
    zip_of(&[
        (APP_EXE, format!("MZ nowa {ver}").as_bytes()),
        ("LICENSE", b"GPL-3.0-or-later"),
    ])
}
