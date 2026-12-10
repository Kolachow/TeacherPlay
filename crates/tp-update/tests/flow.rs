//! Przebieg aktualizacji bez sieci: atrapa HTTP, wydania z katalogów tymczasowych.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::*;
use tp_launcher::store::APP_EXE;
use tp_launcher::trust::{self, Revocation, TrustError, TrustStatus};
use tp_update::{
    AuthenticodeVerifier, AutoOutcome, BlockReason, Decision, ErrorKind, ExpectedPublisher,
    HttpError, InstallMode, NoObserver, Phase, UpdateError, UpdateHandle, VersionBinding,
};

fn installed_exe(env: &Env, ver: &str) -> String {
    String::from_utf8(fs::read(env.state_dir.join("versions").join(ver).join(APP_EXE)).unwrap())
        .unwrap()
}

/// Stan i katalogi bez zmian po nieudanej próbie.
fn assert_untouched(env: &Env, versions: &[&str], active: &str) {
    assert_eq!(env.versions(), versions);
    assert_eq!(env.state().active, v(active));
}

#[test]
fn pelna_aktualizacja() {
    let env = Env::new(&["1.0.0", "1.1.0", "1.2.0"], "1.2.0", Some("1.1.0"));
    let outside = env.outside_snapshot();
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let rec = Recorder::default();
    let out = env.updater().run_auto(&rec).unwrap();
    let AutoOutcome::Installed(i) = out else {
        panic!("{out:?}")
    };
    assert_eq!(
        (i.version, i.previous, i.downloaded),
        (v("1.3.0"), v("1.2.0"), true)
    );
    let st = env.state();
    assert_eq!((st.active, st.previous), (v("1.3.0"), Some(v("1.2.0"))));
    // Zostają aktywna i poprzednia; starsze usunięte, żadnych pozostałości.
    assert_eq!(env.versions(), ["1.2.0", "1.3.0"]);
    assert_eq!(installed_exe(&env, "1.3.0"), "MZ nowa 1.3.0");
    assert_eq!(installed_exe(&env, "1.2.0"), "MZ stara 1.2.0");
    assert!(env.state_dir.join("update.lock").is_file());
    // Weryfikacja przed przeniesieniem do `versions\`.
    let calls = env.verifier.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].0.ends_with(PathBuf::from("1.3.0.tmp").join("app")),
        "{calls:?}"
    );
    let phases = rec.phases.lock().unwrap().clone();
    assert_eq!(phases[0], Phase::Checking);
    assert!(phases.iter().any(|p| matches!(p, Phase::Downloading { received, total, .. } if received == total && *total > 0)));
    let pos = |f: &dyn Fn(&Phase) -> bool| phases.iter().position(f).unwrap();
    assert!(
        pos(&|p| matches!(p, Phase::Downloading { .. }))
            < pos(&|p| matches!(p, Phase::Verifying { .. }))
    );
    assert!(
        pos(&|p| matches!(p, Phase::Verifying { .. }))
            < pos(&|p| matches!(p, Phase::Installing { .. }))
    );
    // Tylko zasoby wydania, adresy budowane przez program.
    assert_eq!(
        env.http.log(),
        [
            env.latest_url(),
            env.asset_url("1.3.0", "SHA256SUMS"),
            env.asset_url("1.3.0", "teacherplay-app-1.3.0.zip")
        ]
    );
    assert_eq!(env.outside_snapshot(), outside);

    // Druga próba: nic do zrobienia.
    env.http.clear_log();
    assert_eq!(
        env.updater().run_auto(&NoObserver).unwrap(),
        AutoOutcome::UpToDate
    );
    assert_eq!(env.http.log(), [env.latest_url()]);
}

#[test]
fn zly_skrot_i_manifest() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let outside = env.outside_snapshot();
    let zip = new_package("1.3.0");
    let bad = format!("{}  teacherplay-app-1.3.0.zip\n", sha256_hex(b"inna tresc"));
    env.publish("1.3.0", &zip, Some(bad));
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(matches!(e, UpdateError::HashMismatch { .. }), "{e:?}");
    assert_eq!(e.kind(), ErrorKind::Integrity);
    assert_untouched(&env, &["1.2.0"], "1.2.0");
    assert!(env.verifier.calls.lock().unwrap().is_empty());

    // Stary manifest (z poprzedniego wydania) pod nowym wydaniem.
    let old = format!("{}  teacherplay-app-1.2.0.zip\n", sha256_hex(&zip));
    env.publish("1.3.0", &zip, Some(old));
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(matches!(e, UpdateError::InvalidManifest(_)), "{e:?}");

    // Manifest śmieciowy.
    env.publish("1.3.0", &zip, Some("<html>404</html>\n".into()));
    assert!(matches!(
        env.updater().run_auto(&NoObserver),
        Err(UpdateError::InvalidManifest(_))
    ));
    assert_untouched(&env, &["1.2.0"], "1.2.0");
    assert_eq!(env.outside_snapshot(), outside);
}

#[test]
fn zlosliwe_archiwum() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let outside = env.outside_snapshot();
    for entries in [
        vec![
            (APP_EXE, &b"MZ"[..]),
            ("../../../AppData/TeacherPlay/teacherplay.db", &b"zle"[..]),
        ],
        vec![
            (APP_EXE, &b"MZ"[..]),
            ("..\\..\\..\\Desktop\\TeacherPlay.lnk", b"zle"),
        ],
        vec![(APP_EXE, &b"MZ"[..]), ("version.dll", &b"MZ dll"[..])],
        vec![("LICENSE", &b"brak programu"[..])],
    ] {
        let zip = zip_of(&entries);
        env.publish("1.3.0", &zip, None);
        let e = env.updater().run_auto(&NoObserver).unwrap_err();
        assert!(matches!(e, UpdateError::UnsafeArchive(_)), "{e:?}");
        assert_eq!(e.kind(), ErrorKind::Integrity);
        assert_untouched(&env, &["1.2.0"], "1.2.0");
        assert_eq!(env.outside_snapshot(), outside);
    }
}

#[test]
fn limity_rozmiaru() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let zip = new_package("1.3.0");
    // Serwer wysyła więcej niż zapowiada API.
    let sums = format!("{}  teacherplay-app-1.3.0.zip\n", sha256_hex(&zip));
    env.publish_raw("1.3.0", &zip, zip.len() as u64 - 10, sums.as_bytes());
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(
        matches!(e, UpdateError::Http(HttpError::TooLarge { .. })),
        "{e:?}"
    );
    // … albo mniej (zerwane pobieranie bez błędu transportu).
    env.publish_raw("1.3.0", &zip, zip.len() as u64 + 10, sums.as_bytes());
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(matches!(e, UpdateError::SizeMismatch { .. }), "{e:?}");
    // API zapowiada archiwum ponad limit – bez pobierania.
    env.publish_raw("1.3.0", &zip, 65 * 1024 * 1024, sums.as_bytes());
    env.http.clear_log();
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(matches!(e, UpdateError::TooLarge { .. }), "{e:?}");
    assert_eq!(env.http.log(), [env.latest_url()]);
    // Rozpakowany plik ponad limit.
    let mut env2 = Env::new(&["1.2.0"], "1.2.0", None);
    env2.config.limits.max_file_bytes = 1000;
    let big = zip_of(&[(APP_EXE, &vec![7u8; 5000])]);
    env2.publish("1.3.0", &big, None);
    let e = env2.updater().run_auto(&NoObserver).unwrap_err();
    assert!(matches!(e, UpdateError::TooLarge { .. }), "{e:?}");
    assert_untouched(&env, &["1.2.0"], "1.2.0");
    assert_untouched(&env2, &["1.2.0"], "1.2.0");
}

#[test]
fn obnizenie_i_powtorzenie() {
    let env = Env::new(&["1.1.0", "1.2.0"], "1.2.0", Some("1.1.0"));
    let up = env.updater();
    for old in ["1.1.0", "1.2.0", "1.0.0"] {
        env.publish(old, &new_package(old), None);
        env.http.clear_log();
        assert_eq!(up.run_auto(&NoObserver).unwrap(), AutoOutcome::UpToDate);
        assert_eq!(env.http.log(), [env.latest_url()], "{old}");
        let release = up.check(&NoObserver).unwrap().release.unwrap();
        for mode in [InstallMode::Auto, InstallMode::Manual] {
            let e = up.install(&release, mode, &NoObserver).unwrap_err();
            assert!(
                matches!(e, UpdateError::NotNewer { .. }),
                "{old} {mode:?}: {e:?}"
            );
        }
    }
    // Działa nowsza wersja niż aktywna w `current.json` – nie cofamy jej.
    let mut cfg_env = Env::new(&["1.2.0"], "1.2.0", None);
    cfg_env.config.current_version = v("1.4.0");
    cfg_env.publish("1.3.0", &new_package("1.3.0"), None);
    assert_eq!(
        cfg_env.updater().run_auto(&NoObserver).unwrap(),
        AutoOutcome::UpToDate
    );
    // Szkic i wersja testowa są pomijane.
    let json = r#"{"tag_name":"v9.0.0","draft":true,"prerelease":false,"assets":[]}"#;
    env.http.set(&env.latest_url(), Route::Body(json.into()));
    assert_eq!(up.run_auto(&NoObserver).unwrap(), AutoOutcome::UpToDate);
    let json = r#"{"tag_name":"v9.0.0-rc.1","draft":false,"prerelease":false,"assets":[]}"#;
    env.http.set(&env.latest_url(), Route::Body(json.into()));
    assert_eq!(up.run_auto(&NoObserver).unwrap(), AutoOutcome::UpToDate);
    assert_untouched(&env, &["1.1.0", "1.2.0"], "1.2.0");
}

#[test]
fn pinned_i_porzucona_wersja() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let outside = env.outside_snapshot();
    env.store().update(|s| s.pinned = true).unwrap();
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let up = env.updater();
    let out = up.run_auto(&NoObserver).unwrap();
    let AutoOutcome::Blocked { release, reason } = out else {
        panic!("{out:?}")
    };
    assert_eq!(reason, BlockReason::Pinned);
    assert_eq!(env.http.log(), [env.latest_url()]);
    assert!(matches!(
        up.install(&release, InstallMode::Auto, &NoObserver),
        Err(UpdateError::Blocked(BlockReason::Pinned))
    ));
    // „Zainstaluj”: świadomie, zdejmuje pinned.
    let i = up
        .install(&release, InstallMode::Manual, &NoObserver)
        .unwrap();
    assert_eq!(i.version, v("1.3.0"));
    let st = env.state();
    assert_eq!((st.active, st.pinned), (v("1.3.0"), false));

    assert_eq!(env.outside_snapshot(), outside);

    // Wersja porzucona przez crash-fallback nie wraca sama.
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let outside = env.outside_snapshot();
    env.store()
        .update(|s| s.failed_versions.push(v("1.3.0")))
        .unwrap();
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let up = env.updater();
    let check = up.check(&NoObserver).unwrap();
    assert_eq!(check.decision, Decision::Blocked(BlockReason::FailedBefore));
    let out = up.run_auto(&NoObserver).unwrap();
    assert!(matches!(
        out,
        AutoOutcome::Blocked {
            reason: BlockReason::FailedBefore,
            ..
        }
    ));
    let i = up
        .install(&check.release.unwrap(), InstallMode::Manual, &NoObserver)
        .unwrap();
    assert_eq!(i.version, v("1.3.0"));
    assert!(env.state().failed_versions.is_empty());
    assert_eq!(env.outside_snapshot(), outside);
}

#[test]
fn powrot_do_zachowanej_wersji_bez_pobierania() {
    // Po „Wróć do poprzedniej wersji”: aktywna 1.2.0, poprzednia 1.3.0, pinned.
    let mut env = Env::new(&["1.2.0", "1.3.0"], "1.3.0", Some("1.2.0"));
    env.config.current_version = v("1.2.0");
    env.store()
        .update(|s| s.roll_back_to_previous().unwrap())
        .unwrap();
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let up = env.updater();
    let release = up.check(&NoObserver).unwrap().release.unwrap();
    env.http.clear_log();
    let i = up
        .install(&release, InstallMode::Manual, &NoObserver)
        .unwrap();
    assert!(!i.downloaded);
    assert!(env.http.log().is_empty());
    assert_eq!(installed_exe(&env, "1.3.0"), "MZ stara 1.3.0");
    let calls = env.verifier.calls.lock().unwrap().clone();
    assert_eq!(calls[0].0, env.state_dir.join("versions").join("1.3.0"));
    let st = env.state();
    assert_eq!(
        (st.active, st.previous, st.pinned),
        (v("1.3.0"), Some(v("1.2.0")), false)
    );
    assert_eq!(env.versions(), ["1.2.0", "1.3.0"]);

    // Zachowana wersja z odrzuconym podpisem nie zostaje aktywowana ani usunięta.
    let env = Env::new(&["1.2.0", "1.3.0"], "1.3.0", Some("1.2.0"));
    env.store()
        .update(|s| s.roll_back_to_previous().unwrap())
        .unwrap();
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let mut bad = env.verifier.clone();
    bad.reject = true;
    let up = tp_update::Updater::new(
        env.config.clone(),
        env.store(),
        Arc::new(env.http.clone()),
        Arc::new(bad),
    );
    let release = up.check(&NoObserver).unwrap().release.unwrap();
    assert!(up
        .install(&release, InstallMode::Manual, &NoObserver)
        .is_err());
    assert_untouched(&env, &["1.2.0", "1.3.0"], "1.2.0");
}

#[test]
fn przerwane_pobieranie_i_pozostalosci() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let outside = env.outside_snapshot();
    let zip = new_package("1.3.0");
    env.publish("1.3.0", &zip, None);
    let url = env.asset_url("1.3.0", "teacherplay-app-1.3.0.zip");
    env.http.set(&url, Route::Break(zip.clone(), zip.len() / 2));
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(
        matches!(e, UpdateError::Http(HttpError::Network(_))),
        "{e:?}"
    );
    assert_eq!(e.kind(), ErrorKind::Network);
    assert_untouched(&env, &["1.2.0"], "1.2.0");

    // Przerwanie przez użytkownika.
    env.http.set(&url, Route::Body(zip.clone()));
    let e = env
        .updater()
        .run_auto(&CancelOnDownload::default())
        .unwrap_err();
    assert!(matches!(e, UpdateError::Cancelled), "{e:?}");
    assert_untouched(&env, &["1.2.0"], "1.2.0");

    // Pozostałości po awarii prądu: niedokończone pobieranie, kosz, katalog wersji
    // niewskazany przez `current.json` (np. bez weryfikacji), junction do danych
    // użytkownika udający pobieranie, nieznany wpis.
    let versions = env.state_dir.join("versions");
    fs::create_dir_all(versions.join("1.3.0.tmp").join("app")).unwrap();
    fs::write(
        versions.join("1.3.0.tmp").join("teacherplay-app-1.3.0.zip"),
        b"PK pol",
    )
    .unwrap();
    fs::create_dir_all(versions.join("1.0.0.trash-1-0")).unwrap();
    fs::create_dir_all(versions.join("1.3.0")).unwrap();
    fs::write(versions.join("1.3.0").join(APP_EXE), b"MZ podrzucony").unwrap();
    fs::write(versions.join("1.3.0").join("version.dll"), b"MZ").unwrap();
    let data = env.root.path().join("AppData").join("TeacherPlay");
    mklink_j(&versions.join("1.4.0.tmp"), &data);
    fs::create_dir_all(versions.join("notatki")).unwrap();
    let out = env.updater().run_auto(&NoObserver).unwrap();
    assert!(matches!(out, AutoOutcome::Installed(_)), "{out:?}");
    assert_eq!(env.versions(), ["1.2.0", "1.3.0", "notatki"]);
    assert_eq!(installed_exe(&env, "1.3.0"), "MZ nowa 1.3.0");
    assert!(!versions.join("1.3.0").join("version.dll").exists());
    assert_eq!(env.outside_snapshot(), outside);
}

#[test]
fn odmowa_przed_przelaczeniem() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let seen = Arc::new(Mutex::new(None));
    let s2 = Arc::clone(&seen);
    let up = env.updater().with_before_activate(move |a| {
        *s2.lock().unwrap() = Some(a.clone());
        Err("snapshot: brak miejsca".into())
    });
    let e = up.run_auto(&NoObserver).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Hook);
    let a = seen.lock().unwrap().clone().unwrap();
    assert_eq!((a.from, a.to), (v("1.2.0"), v("1.3.0")));
    // Stan bez zmian, pobrana wersja nie zostaje.
    assert_untouched(&env, &["1.2.0"], "1.2.0");

    let up = env.updater().with_before_activate(|_| Ok(()));
    assert!(matches!(
        up.run_auto(&NoObserver).unwrap(),
        AutoOutcome::Installed(_)
    ));
}

#[test]
fn jedna_aktualizacja_naraz() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(env.state_dir.join("update.lock"))
        .unwrap();
    lock.lock().unwrap();
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(matches!(e, UpdateError::Busy), "{e:?}");
    assert!(matches!(env.updater().cleanup(), Err(UpdateError::Busy)));
    drop(lock);
    assert!(matches!(
        env.updater().run_auto(&NoObserver).unwrap(),
        AutoOutcome::Installed(_)
    ));
}

#[test]
fn odrzucony_podpis() {
    let mut env = Env::new(&["1.2.0"], "1.2.0", None);
    env.verifier.reject = true;
    env.publish("1.3.0", &new_package("1.3.0"), None);
    let e = env.updater().run_auto(&NoObserver).unwrap_err();
    assert!(
        matches!(e, UpdateError::Signature(TrustError::NotSigned)),
        "{e:?}"
    );
    assert_eq!(e.kind(), ErrorKind::Signature);
    assert_untouched(&env, &["1.2.0"], "1.2.0");
}

/// Pliki systemowe z podpisem osadzonym (zaufanym) – jak w testach tp-launcher.
fn signed_system_file() -> Option<PathBuf> {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let sys = PathBuf::from(root).join("System32");
    [
        "kernel32.dll",
        "ntdll.dll",
        "user32.dll",
        "wintrust.dll",
        "winhttp.dll",
    ]
    .iter()
    .map(|n| sys.join(n))
    .find(|p| {
        trust::inspect_file(p, Revocation::Offline).is_ok_and(|r| r.status == TrustStatus::Trusted)
    })
}

#[test]
fn prawdziwy_authenticode() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let real = |publisher: ExpectedPublisher| {
        tp_update::Updater::new(
            env.config.clone(),
            env.store(),
            Arc::new(env.http.clone()),
            Arc::new(AuthenticodeVerifier::new(
                publisher,
                VersionBinding::Required,
            )),
        )
    };
    // Niepodpisany program z buildu.
    let unsigned = fs::read(std::env::current_exe().unwrap()).unwrap();
    env.publish("1.3.0", &zip_of(&[(APP_EXE, &unsigned)]), None);
    let e = real(ExpectedPublisher::AnyTrusted)
        .run_auto(&NoObserver)
        .unwrap_err();
    assert!(
        matches!(e, UpdateError::Signature(TrustError::NotSigned)),
        "{e:?}"
    );

    let Some(sys) = signed_system_file() else {
        eprintln!("brak podpisanego pliku systemowego – pomijam");
        return;
    };
    let signed = fs::read(&sys).unwrap();
    env.publish("1.3.0", &zip_of(&[(APP_EXE, &signed)]), None);
    // Podpis ważny, ale wersja w zasobie ≠ wersja wydania (powtórzenie starego programu).
    let e = real(ExpectedPublisher::AnyTrusted)
        .run_auto(&NoObserver)
        .unwrap_err();
    assert!(
        matches!(&e, UpdateError::VersionMismatch { found: Some(_), .. }),
        "{e:?}"
    );
    // Inny wydawca niż launcher.
    let other = tp_launcher::trust::Signer {
        subject: "CN=Autor TeacherPlay".into(),
        issuer: "CN=CA".into(),
        certificate: vec![1],
    };
    let e = real(ExpectedPublisher::Signer(other))
        .run_auto(&NoObserver)
        .unwrap_err();
    assert!(
        matches!(
            e,
            UpdateError::Signature(TrustError::PublisherMismatch { .. })
        ),
        "{e:?}"
    );
    // Zmieniony bajt w podpisanym programie.
    let mut tampered = signed.clone();
    let at = tampered.len() / 3;
    tampered[at] ^= 0x55;
    env.publish("1.3.0", &zip_of(&[(APP_EXE, &tampered)]), None);
    let e = real(ExpectedPublisher::AnyTrusted)
        .run_auto(&NoObserver)
        .unwrap_err();
    assert!(
        matches!(e, UpdateError::Signature(TrustError::Invalid(_))),
        "{e:?}"
    );
    assert_untouched(&env, &["1.2.0"], "1.2.0");
}

#[test]
fn sprawdzenie_bledy_api() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let up = env.updater();
    // Brak wydań (404).
    let c = up.check(&NoObserver).unwrap();
    assert_eq!((c.release, c.decision), (None, Decision::UpToDate));
    env.http.set(&env.latest_url(), Route::Status(429));
    let e = up.check(&NoObserver).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::RateLimited);
    env.http.set(&env.latest_url(), Route::Status(502));
    assert_eq!(up.check(&NoObserver).unwrap_err().kind(), ErrorKind::Server);
    env.http
        .set(&env.latest_url(), Route::Body(b"{\"message\":".to_vec()));
    assert!(matches!(
        up.check(&NoObserver),
        Err(UpdateError::InvalidRelease(_))
    ));
    // Katalog stanu nie istnieje (program uruchomiony bez launchera).
    let mut cfg = env.config.clone();
    cfg.current_version = v("1.2.0");
    let none = tp_update::Updater::new(
        cfg,
        tp_launcher::StateStore::new(env.root.path().join("brak")),
        Arc::new(env.http.clone()),
        Arc::new(env.verifier.clone()),
    );
    env.publish("1.3.0", &new_package("1.3.0"), None);
    assert_eq!(
        none.run_auto(&NoObserver).unwrap_err().kind(),
        ErrorKind::NotManaged
    );
    assert!(!env.root.path().join("brak").exists());
}

#[test]
fn sprzatanie_pomija_wersje_w_uzyciu() {
    let env = Env::new(&["1.0.0", "1.1.0", "1.2.0"], "1.2.0", Some("1.1.0"));
    let versions = env.state_dir.join("versions");
    // 1.0.0 „działa” (plik otwarty bez współdzielenia usuwania).
    let busy = trust::open_locked(&versions.join("1.0.0").join(APP_EXE)).unwrap();
    let r = env.updater().cleanup().unwrap();
    assert_eq!(r.kept, ["1.0.0"]);
    assert_eq!(installed_exe(&env, "1.0.0"), "MZ stara 1.0.0");
    drop(busy);
    let r = env.updater().cleanup().unwrap();
    assert_eq!(r.removed, ["1.0.0"]);
    assert_eq!(env.versions(), ["1.1.0", "1.2.0"]);
    // Stan nieczytelny (nowszy format) – wersji się nie usuwa.
    let env = Env::new(&["1.0.0", "1.2.0"], "1.2.0", None);
    let path = env.state_dir.join("current.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    json["format"] = 99.into();
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert!(env.state().is_newer_format());
    let _ = env.updater().cleanup().unwrap();
    assert_eq!(env.versions(), ["1.0.0", "1.2.0"]);
}

#[test]
fn watek_tla_i_postep() {
    let env = Env::new(&["1.2.0"], "1.2.0", None);
    let outside = env.outside_snapshot();
    // Duże archiwum (kilka porcji), żeby był postęp.
    let noise: Vec<u8> = (0..300_000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect();
    env.publish("1.3.0", &zip_of(&[(APP_EXE, &noise)]), None);
    let calls = Arc::new(AtomicUsize::new(0));
    let c2 = Arc::clone(&calls);
    let h = UpdateHandle::spawn_auto(
        env.updater(),
        Some(Box::new(move || {
            c2.fetch_add(1, Ordering::Relaxed);
        })),
    )
    .unwrap();
    let last = h.wait();
    assert_eq!(
        last,
        Phase::Installed {
            version: v("1.3.0"),
            previous: v("1.2.0")
        }
    );
    assert!(last.is_final());
    // Postęp dławiony (≈100 ms), więc dużo mniej powiadomień niż porcji.
    let n = calls.load(Ordering::Relaxed);
    assert!((2..40).contains(&n), "{n}");

    assert_eq!(env.outside_snapshot(), outside);

    // „Zainstaluj” przy pinned w tle.
    let env2 = Env::new(&["1.2.0"], "1.2.0", None);
    env2.store().update(|s| s.pinned = true).unwrap();
    env2.publish("1.3.0", &new_package("1.3.0"), None);
    let h = UpdateHandle::spawn_auto(env2.updater(), None).unwrap();
    let Phase::Available { release, reason } = h.wait() else {
        panic!()
    };
    assert_eq!(reason, BlockReason::Pinned);
    let h = UpdateHandle::spawn_install(env2.updater(), release, None).unwrap();
    assert!(matches!(h.wait(), Phase::Installed { .. }));

    // Błąd jako etap dla UI.
    let env3 = Env::new(&["1.2.0"], "1.2.0", None);
    env3.http.set(&env3.latest_url(), Route::Status(503));
    let h = UpdateHandle::spawn_auto(env3.updater(), None).unwrap();
    let Phase::Failed(f) = h.wait() else { panic!() };
    assert_eq!(f.kind, ErrorKind::Server);
    assert!(!f.message.is_empty());

    // Przerwanie przed startem pobierania.
    let env4 = Env::new(&["1.2.0"], "1.2.0", None);
    env4.publish("1.3.0", &new_package("1.3.0"), None);
    let gate = Arc::new(Mutex::new(()));
    let g = gate.lock().unwrap();
    let gate2 = Arc::clone(&gate);
    let up = env4.updater().with_before_activate(move |_| {
        drop(gate2.lock().unwrap());
        Ok(())
    });
    let h = UpdateHandle::spawn_auto(up, None).unwrap();
    h.cancel();
    drop(g);
    let last = h.wait();
    assert!(
        matches!(last, Phase::Cancelled | Phase::Installed { .. }),
        "{last:?}"
    );
    if last == Phase::Cancelled {
        assert_untouched(&env4, &["1.2.0"], "1.2.0");
    }
}

/// Przerywa po pierwszej porcji pobierania.
#[derive(Default)]
struct CancelOnDownload {
    seen: std::sync::atomic::AtomicBool,
}

impl tp_update::Observer for CancelOnDownload {
    fn phase(&self, p: Phase) {
        if matches!(p, Phase::Downloading { received, .. } if received > 0) {
            self.seen.store(true, Ordering::Relaxed);
        }
    }
    fn is_cancelled(&self) -> bool {
        self.seen.load(Ordering::Relaxed)
    }
}

fn mklink_j(link: &std::path::Path, target: &std::path::Path) {
    let st = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(st.status.success(), "{st:?}");
}
