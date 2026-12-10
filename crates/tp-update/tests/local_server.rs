//! Prawdziwy klient WinHTTP na lokalnym serwerze HTTP (127.0.0.1, bez internetu).
#![cfg(windows)]

mod common;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use tp_update::http::{fetch_bytes, Request};
use tp_update::winhttp::WinHttpClient;
use tp_update::{AutoOutcome, HttpError, NoObserver, UpdateError, Updater};

type Handler = Box<dyn Fn(&mut TcpStream) + Send + Sync>;
/// Zapytania: ścieżka i nagłówki.
type Log = Arc<Mutex<Vec<(String, Vec<String>)>>>;

/// Minimalny serwer: ścieżka → odpowiedź, zapis nagłówków zapytań.
struct Server {
    base: String,
    routes: Arc<Mutex<HashMap<String, Arc<Handler>>>>,
    requests: Log,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let routes: Arc<Mutex<HashMap<String, Arc<Handler>>>> = Arc::default();
        let requests: Log = Arc::default();
        let (r2, q2) = (Arc::clone(&routes), Arc::clone(&requests));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (r3, q3) = (Arc::clone(&r2), Arc::clone(&q2));
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let mut headers = Vec::new();
                    loop {
                        let mut h = String::new();
                        if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                            break;
                        }
                        headers.push(h.trim_end().to_string());
                    }
                    q3.lock().unwrap().push((path.clone(), headers));
                    let handler = r3.lock().unwrap().get(&path).cloned();
                    match handler {
                        Some(h) => h(&mut stream),
                        None => respond(&mut stream, "404 Not Found", &[], b"nie ma"),
                    }
                    let _ = stream.flush();
                });
            }
        });
        Server {
            base,
            routes,
            requests,
        }
    }

    fn route(&self, path: &str, h: impl Fn(&mut TcpStream) + Send + Sync + 'static) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_string(), Arc::new(Box::new(h)));
    }

    fn body(&self, path: &str, body: Vec<u8>) {
        self.route(path, move |s| respond(s, "200 OK", &[], &body));
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn requests(&self) -> Vec<(String, Vec<String>)> {
        self.requests.lock().unwrap().clone()
    }
}

fn respond(s: &mut TcpStream, status: &str, extra: &[&str], body: &[u8]) {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for h in extra {
        head.push_str(h);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn client() -> WinHttpClient {
    WinHttpClient::with_insecure_loopback("TeacherPlay-Updater/test").unwrap()
}

fn get(c: &WinHttpClient, url: &str, max: u64, stall: Duration) -> Result<Vec<u8>, UpdateError> {
    let never = || false;
    fetch_bytes(
        c,
        &Request {
            url,
            headers: &[("Accept", "application/octet-stream"), ("X-Test", "1")],
            max_bytes: max,
            deadline: Instant::now() + Duration::from_secs(20),
            stall_timeout: stall,
            cancelled: &never,
        },
        true,
    )
}

#[test]
fn odpowiedzi_zwykle_i_chunked() {
    let srv = Server::start();
    let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    srv.body("/ok", data.clone());
    let d2 = data.clone();
    srv.route("/chunked", move |s| {
        let _ = s.write_all(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        );
        for c in d2.chunks(7000) {
            let _ = write!(s, "{:x}\r\n", c.len());
            let _ = s.write_all(c);
            let _ = s.write_all(b"\r\n");
        }
        let _ = s.write_all(b"0\r\n\r\n");
    });
    let c = client();
    let s = Duration::from_secs(5);
    assert_eq!(get(&c, &srv.url("/ok"), 1 << 20, s).unwrap(), data);
    assert_eq!(get(&c, &srv.url("/chunked"), 1 << 20, s).unwrap(), data);
    let (_, headers) = &srv.requests()[0];
    let has = |p: &str| {
        headers
            .iter()
            .any(|h| h.to_ascii_lowercase().starts_with(p))
    };
    assert!(has("user-agent: teacherplay-updater/test"), "{headers:?}");
    assert!(has("x-test: 1"));
    assert!(!has("cookie"));
}

#[test]
fn limity_rozmiaru_i_czasu() {
    let srv = Server::start();
    srv.body("/big", vec![1u8; 10_000]);
    srv.route("/big-chunked", |s| {
        let _ = s.write_all(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        );
        for _ in 0..10 {
            let _ = s.write_all(b"3e8\r\n");
            let _ = s.write_all(&[2u8; 1000]);
            let _ = s.write_all(b"\r\n");
        }
        let _ = s.write_all(b"0\r\n\r\n");
    });
    srv.route("/stall", |s| {
        let _ = s.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n0123456789",
        );
        let _ = s.flush();
        std::thread::sleep(Duration::from_secs(15));
    });
    let c = client();
    let s = Duration::from_secs(5);
    for path in ["/big", "/big-chunked"] {
        let e = get(&c, &srv.url(path), 1000, s).unwrap_err();
        assert!(
            matches!(e, UpdateError::Http(HttpError::TooLarge { limit: 1000 })),
            "{path}: {e:?}"
        );
    }
    let t = Instant::now();
    // WinHTTP liczy limit odbioru z dokładnością ok. 4 s (zmierzone: 0,5–2,5 s → 4 s,
    // 6 s → 8 s); serwer milczy 15 s, więc przerwanie przed końcem = działa limit.
    let e = get(&c, &srv.url("/stall"), 1000, Duration::from_millis(500)).unwrap_err();
    assert!(matches!(e, UpdateError::Http(HttpError::Timeout)), "{e:?}");
    assert!(t.elapsed() < Duration::from_secs(9), "{:?}", t.elapsed());
}

#[test]
fn statusy_przekierowania_zerwanie() {
    let srv = Server::start();
    srv.route("/403", |s| {
        respond(s, "403 Forbidden", &["X-RateLimit-Remaining: 0"], b"{}")
    });
    srv.route("/429", |s| respond(s, "429 Too Many Requests", &[], b""));
    srv.route("/500", |s| {
        respond(s, "500 Internal Server Error", &[], b"")
    });
    srv.body("/ok", b"cel".to_vec());
    let target = srv.url("/ok");
    srv.route("/redirect", move |s| {
        respond(s, "302 Found", &[&format!("Location: {target}")], b"")
    });
    srv.route("/drop", |s| {
        let _ =
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n");
        let _ = s.write_all(&[3u8; 100]);
        let _ = s.shutdown(std::net::Shutdown::Both);
    });
    let c = client();
    let s = Duration::from_secs(5);
    let status = |p: &str| match get(&c, &srv.url(p), 1000, s) {
        Err(UpdateError::Http(HttpError::Status { code, rate_limited })) => (code, rate_limited),
        other => panic!("{p}: {other:?}"),
    };
    assert_eq!(status("/nie-ma"), (404, false));
    assert_eq!(status("/403"), (403, true));
    assert_eq!(status("/429"), (429, true));
    assert_eq!(status("/500"), (500, false));
    assert_eq!(get(&c, &srv.url("/redirect"), 1000, s).unwrap(), b"cel");
    // Zerwane połączenie: błąd albo mniej danych (wtedy odrzuca porównanie rozmiaru).
    match get(&c, &srv.url("/drop"), 1000, s) {
        Err(UpdateError::Http(HttpError::Network(_))) => {}
        Ok(b) => assert!(b.len() < 1000),
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn bez_https_nie_ma_polaczenia() {
    let srv = Server::start();
    srv.body("/ok", b"x".to_vec());
    let strict = WinHttpClient::new("TeacherPlay-Updater/test").unwrap();
    let never = || false;
    let req = Request {
        url: &srv.url("/ok"),
        headers: &[],
        max_bytes: 10,
        deadline: Instant::now() + Duration::from_secs(5),
        stall_timeout: Duration::from_secs(5),
        cancelled: &never,
    };
    let e = fetch_bytes(&strict, &req, true).unwrap_err();
    assert!(
        matches!(e, UpdateError::Http(HttpError::InsecureUrl(_))),
        "{e:?}"
    );
    let e = fetch_bytes(&client(), &req, false).unwrap_err();
    assert!(
        matches!(e, UpdateError::Http(HttpError::InsecureUrl(_))),
        "{e:?}"
    );
    assert!(srv.requests().is_empty());
}

#[test]
fn pelny_przebieg_przez_winhttp() {
    let srv = Server::start();
    let mut env = Env::new(&["1.1.0", "1.2.0"], "1.2.0", Some("1.1.0"));
    let outside = env.outside_snapshot();
    env.config.api_base = srv.base.clone();
    env.config.download_base = srv.base.clone();
    env.config.allow_insecure_loopback = true;
    let zip = new_package("1.3.0");
    let name = "teacherplay-app-1.3.0.zip";
    let sums = format!("{}  {name}\n", sha256_hex(&zip));
    let json = format!(
        r#"{{"tag_name":"v1.3.0","draft":false,"prerelease":false,"assets":[
            {{"name":"{name}","size":{},"state":"uploaded","browser_download_url":"https://evil.example/x.zip"}},
            {{"name":"SHA256SUMS","size":{},"state":"uploaded"}}]}}"#,
        zip.len(),
        sums.len()
    );
    srv.body(
        "/repos/Kolachow/TeacherPlay/releases/latest",
        json.into_bytes(),
    );
    let dl = "/Kolachow/TeacherPlay/releases/download/v1.3.0";
    srv.body(&format!("{dl}/SHA256SUMS"), sums.into_bytes());
    srv.body(&format!("{dl}/{name}"), zip);
    let up = Updater::new(
        env.config.clone(),
        env.store(),
        Arc::new(WinHttpClient::with_insecure_loopback(&env.config.user_agent).unwrap()),
        Arc::new(env.verifier.clone()),
    );
    let out = up.run_auto(&NoObserver).unwrap();
    assert!(matches!(out, AutoOutcome::Installed(_)), "{out:?}");
    assert_eq!(env.state().active, v("1.3.0"));
    assert_eq!(env.versions(), ["1.2.0", "1.3.0"]);
    let reqs = srv.requests();
    let api = &reqs[0].1;
    assert!(api
        .iter()
        .any(|h| h.eq_ignore_ascii_case("accept: application/vnd.github+json")));
    assert!(api
        .iter()
        .any(|h| h.eq_ignore_ascii_case("x-github-api-version: 2022-11-28")));
    assert_eq!(reqs.len(), 3);
    assert_eq!(env.outside_snapshot(), outside);
}

/// Prawdziwe zapytanie do GitHuba (sieć) – tylko na żądanie:
/// `cargo test -p tp-update --test local_server -- --ignored`.
#[test]
#[ignore = "wymaga internetu"]
fn prawdziwy_github() {
    let cfg = tp_update::UpdateConfig::github(v("0.0.1"));
    let c = WinHttpClient::new(&cfg.user_agent).unwrap();
    let url = tp_update::github::latest_url(&cfg).unwrap();
    let never = || false;
    let req = Request {
        url: &url,
        headers: &[
            ("Accept", tp_update::github::API_ACCEPT),
            ("X-GitHub-Api-Version", tp_update::github::API_VERSION),
        ],
        max_bytes: cfg.limits.max_api_bytes,
        deadline: Instant::now() + Duration::from_secs(15),
        stall_timeout: Duration::from_secs(15),
        cancelled: &never,
    };
    match fetch_bytes(&c, &req, false) {
        Ok(body) => println!("{:?}", tp_update::github::parse_latest(&body, &cfg)),
        Err(UpdateError::Http(HttpError::Status { code: 404, .. })) => println!("brak wydań"),
        Err(e) => panic!("{e:?}"),
    }
}
