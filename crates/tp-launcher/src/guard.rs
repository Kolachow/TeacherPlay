//! Sprawdzenie programu przed uruchomieniem w trybie „dla wszystkich”.
//!
//! W tym trybie `versions\` leży w `%ProgramData%\TeacherPlay` i każdy użytkownik może tam
//! pisać (aktualizacja bez UAC, PLAN.md §4.1). Bez sprawdzenia jeden użytkownik mógłby
//! podmienić program albo podłożyć bibliotekę DLL obok niego, a uruchomiłby ją inny
//! użytkownik (np. administrator). [`VerifyingSpawner`] przed każdym uruchomieniem:
//! 1. odrzuca dowiązania/junction w `versions\` i `versions\<wersja>\`;
//! 2. otwiera `teacherplay-app.exe` z blokadą zapisu, zmiany nazwy i usunięcia
//!    ([`trust::open_locked`]) – do chwili utworzenia procesu nikt nie podmieni pliku ani
//!    nie przemianuje katalogów nad nim;
//! 3. ustala prawdziwą ścieżkę otwartego pliku (bez dowiązań) i uruchamia właśnie ją;
//!    gdy Windows jej nie poda – odmowa (D7: bez powrotu do ścieżki przez katalog,
//!    który ktoś mógłby przepiąć);
//! 4. sprawdza zawartość katalogu wersji ([`package::check_version_dir`]: tylko program
//!    i pliki tekstowe, bez DLL i podkatalogów);
//! 5. sprawdza podpis Authenticode ([`PublisherRequirement`]: ten sam wydawca co launcher;
//!    niepodpisany launcher = build deweloperski, bez wymogu);
//! 6. przy wymogu podpisu: `ProductVersion` podpisanego programu = nazwa katalogu wersji
//!    (W1: stary podpisany program pod `versions\9.9.9\` nie wystartuje i nie zablokuje
//!    aktualizacji).
//!
//! Odmowa = błąd uruchomienia `PermissionDenied` z [`GuardDenied`] w środku
//! ([`is_denial`]). Dla [`crate::launch::run`] to **nie** awaria programu (W1): wersja
//! nie trafia do `failed_versions`, a launcher w tym uruchomieniu traktuje ją jak
//! nieobecną i wybiera inną (poprzednią albo najnowszą dopuszczalną).
//! Pozostałe ryzyko: biblioteka podłożona do katalogu wersji już po sprawdzeniu (wyścig) –
//! dlatego program w tym trybie woła [`crate::client::harden_dll_search`] na starcie.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::launch::Spawner;
use crate::package::{self, is_reparse_point};
use crate::pe_version;
use crate::trust::{self, PublisherRequirement, Revocation};
use crate::version::AppVersion;

/// [`Spawner`], który uruchamia program tylko po pozytywnym sprawdzeniu (opis modułu).
pub struct VerifyingSpawner<S> {
    inner: S,
    requirement: PublisherRequirement,
    /// Krok 6; wyłączany tylko w testach (pliki systemowe mają wersję `a.b.c.d`).
    check_version: bool,
}

impl<S> VerifyingSpawner<S> {
    pub fn new(inner: S, requirement: PublisherRequirement) -> Self {
        VerifyingSpawner {
            inner,
            requirement,
            check_version: true,
        }
    }

    #[cfg(test)]
    fn without_version_check(mut self) -> Self {
        self.check_version = false;
        self
    }

    pub fn requirement(&self) -> &PublisherRequirement {
        &self.requirement
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }
}

impl<S: Spawner> Spawner for VerifyingSpawner<S> {
    type Child = S::Child;

    fn spawn(
        &mut self,
        exe: &Path,
        args: &[OsString],
        env: &[(OsString, OsString)],
    ) -> io::Result<S::Child> {
        if self.requirement == PublisherRequirement::None {
            return self.inner.spawn(exe, args, env);
        }
        let checked = check_inner(exe, &self.requirement, self.check_version)?;
        let child = self.inner.spawn(&checked.path, args, env);
        // Blokada pliku trwa do utworzenia procesu.
        drop(checked);
        child
    }
}

/// Sprawdzony program: otwarty z blokadą (`file`) i jego prawdziwa ścieżka (`path`).
pub struct CheckedExe {
    _file: File,
    pub path: PathBuf,
}

/// Kroki 1–5 z opisu modułu. Błąd: `PermissionDenied` z opisem bez słów konkretnego
/// języka (trafia do okna błędu launchera) albo błąd systemu plików.
pub fn check_for_launch(exe: &Path, requirement: &PublisherRequirement) -> io::Result<CheckedExe> {
    check_inner(exe, requirement, true)
}

fn check_inner(
    exe: &Path,
    requirement: &PublisherRequirement,
    check_version: bool,
) -> io::Result<CheckedExe> {
    if let PublisherRequirement::Unverifiable(d) = requirement {
        return Err(denied(format!("Authenticode (launcher): {d}")));
    }
    let version_dir = exe.parent().ok_or_else(|| denied("package: ?".into()))?;
    for dir in [Some(version_dir), version_dir.parent()]
        .into_iter()
        .flatten()
    {
        if is_reparse_point(&fs::symlink_metadata(dir)?) {
            return Err(denied(format!(
                "package: reparse point {:?}",
                dir.file_name()
            )));
        }
    }
    let file = trust::open_locked(exe)?;
    let path = resolved_path(final_path(&file))?;
    let real_dir = path.parent().unwrap_or(version_dir);
    package::check_version_dir(real_dir).map_err(|e| match e {
        package::PackageError::Io(e) => e,
        other => denied(other.to_string()),
    })?;
    let report = trust::inspect_handle(&file, &path, Revocation::Offline)?;
    requirement
        .check(&report)
        .map_err(|e| denied(e.to_string()))?;
    if check_version && requirement != &PublisherRequirement::None {
        check_product_version(&path, real_dir)?;
    }
    Ok(CheckedExe { _file: file, path })
}

/// Krok 3: prawdziwa ścieżka albo odmowa (D7). Uruchomienie ścieżką pierwotną omijałoby
/// blokadę uchwytu: przepięte dowiązanie nad katalogiem wersji wskazałoby inny plik.
fn resolved_path(found: io::Result<PathBuf>) -> io::Result<PathBuf> {
    found.map_err(|e| denied(format!("path: {e}")))
}

/// Krok 6 (W1): wersja w podpisanym zasobie programu = nazwa katalogu wersji.
fn check_product_version(exe: &Path, version_dir: &Path) -> io::Result<()> {
    let expected: AppVersion = version_dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| denied(format!("version dir {:?}", version_dir.file_name())))?;
    match pe_version::product_version(exe)? {
        Some(found) if pe_version::version_matches(&found, &expected) => Ok(()),
        found => Err(denied(format!("ProductVersion {found:?} != {expected}"))),
    }
}

/// Odmowa uruchomienia przez strażnika (nie awaria programu) – patrz opis modułu.
#[derive(Debug)]
pub struct GuardDenied(pub String);

impl std::fmt::Display for GuardDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GuardDenied {}

/// Czy błąd uruchomienia to odmowa strażnika ([`GuardDenied`]).
pub fn is_denial(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<GuardDenied>())
}

fn denied(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, GuardDenied(msg))
}

/// Prawdziwa ścieżka otwartego pliku (dowiązania rozwiązane), w zwykłym zapisie `C:\…`.
#[cfg(windows)]
fn final_path(file: &File) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, VOLUME_NAME_DOS,
    };
    let handle = file.as_raw_handle();
    let mut buf = vec![0u16; 512];
    loop {
        // SAFETY: bufor o podanej długości, uchwyt otwartego pliku.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < buf.len() {
            buf.truncate(n);
            break;
        }
        if n > 32 * 1024 {
            return Err(io::Error::other("path too long"));
        }
        buf.resize(n + 1, 0);
    }
    Ok(strip_verbatim(PathBuf::from(OsString::from_wide(&buf))))
}

#[cfg(not(windows))]
fn final_path(file: &File) -> io::Result<PathBuf> {
    let _ = file;
    Err(io::Error::other("unsupported"))
}

/// `\\?\C:\a` → `C:\a`, `\\?\UNC\srv\x` → `\\srv\x` (gdy krótsze niż MAX_PATH).
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    let out = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
            rest.to_string()
        } else {
            return p;
        }
    } else {
        return p;
    };
    if out.len() < 260 && !out.contains('\u{FFFD}') {
        PathBuf::from(out)
    } else {
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::APP_EXE;
    use crate::trust::{Signer, TrustStatus};

    #[test]
    fn sciezki_bez_przedrostka() {
        assert_eq!(
            strip_verbatim(r"\\?\C:\a\b.exe".into()),
            PathBuf::from(r"C:\a\b.exe")
        );
        assert_eq!(
            strip_verbatim(r"\\?\UNC\srv\s\b.exe".into()),
            PathBuf::from(r"\\srv\s\b.exe")
        );
        assert_eq!(strip_verbatim(r"D:\x".into()), PathBuf::from(r"D:\x"));
        let long = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(strip_verbatim(long.clone().into()), PathBuf::from(long));
    }

    #[test]
    fn prawdziwa_sciezka_pliku() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x.txt");
        fs::write(&f, b"1").unwrap();
        let p = final_path(&File::open(&f).unwrap()).unwrap();
        assert_eq!(fs::canonicalize(&p).unwrap(), fs::canonicalize(&f).unwrap());
        assert!(!p.to_string_lossy().starts_with(r"\\?\"));
    }

    #[test]
    fn bez_prawdziwej_sciezki_odmowa() {
        // D7: błąd GetFinalPathNameByHandleW = odmowa, nie start ścieżką pierwotną.
        let e = resolved_path(Err(io::Error::from_raw_os_error(1))).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        assert!(is_denial(&e), "{e}");
        assert_eq!(
            resolved_path(Ok(PathBuf::from(r"C:\x\a.exe"))).unwrap(),
            PathBuf::from(r"C:\x\a.exe")
        );
        // Zwykły błąd systemu to nie odmowa strażnika.
        assert!(!is_denial(&io::Error::from(
            io::ErrorKind::PermissionDenied
        )));
    }

    #[test]
    fn wersja_programu_musi_odpowiadac_katalogowi() {
        // W1: podpisany program innej wersji pod `versions\<wersja>\` – odmowa.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let k32 = PathBuf::from(root).join("System32").join("kernel32.dll");
        let pv = pe_version::product_version(&k32).unwrap().unwrap();
        let t = tempfile::tempdir().unwrap();
        let e = check_product_version(&k32, &t.path().join("9.9.9")).unwrap_err();
        assert!(is_denial(&e), "{e}");
        let e = check_product_version(&k32, &t.path().join("nie-wersja")).unwrap_err();
        assert!(is_denial(&e), "{e}");
        // Katalog o nazwie wersji z zasobu (a.b.c z „a.b.c.d”, gdy d = 0) – zgoda.
        let parts: Vec<&str> = pv.split('.').collect();
        if parts.len() == 4 && parts[3] == "0" {
            let dir = t.path().join(parts[..3].join("."));
            check_product_version(&k32, &dir).unwrap();
        }
        // Program bez zasobu wersji (build testowy) – odmowa.
        let me = std::env::current_exe().unwrap();
        let e = check_product_version(&me, &t.path().join("1.0.0")).unwrap_err();
        assert!(is_denial(&e), "{e}");
    }

    #[test]
    fn niepodpisany_program_jest_odrzucany() {
        let root = tempfile::tempdir().unwrap();
        let vdir = root.path().join("versions").join("1.0.0");
        fs::create_dir_all(&vdir).unwrap();
        let exe = vdir.join(APP_EXE);
        fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let req = PublisherRequirement::SameAs(Signer {
            subject: "CN=Autor".into(),
            issuer: "CN=CA".into(),
            certificate: vec![1, 2, 3],
        });
        let e = check_for_launch(&exe, &req).err().unwrap();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        // Bez wymogu (build deweloperski) – przechodzi.
        let mut ok = VerifyingSpawner::new(Recorder::default(), PublisherRequirement::None);
        ok.spawn(&exe, &[], &[]).unwrap();
        assert_eq!(ok.inner().0.borrow().len(), 1);
        // Launcher z nieczytelnym podpisem – nic nie startuje.
        let e = check_for_launch(&exe, &PublisherRequirement::Unverifiable("x".into()))
            .err()
            .unwrap();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn podpisany_program_tego_samego_wydawcy_startuje() {
        let src = crate::trust::tests::signed_system_files()
            .into_iter()
            .next()
            .expect("brak podpisanego pliku systemowego");
        let report = trust::inspect_file(&src, Revocation::Offline).unwrap();
        assert_eq!(report.status, TrustStatus::Trusted);
        let req = PublisherRequirement::from_launcher_report(&report);

        let root = tempfile::tempdir().unwrap();
        let vdir = root.path().join("versions").join("1.0.0");
        fs::create_dir_all(&vdir).unwrap();
        let exe = vdir.join(APP_EXE);
        fs::copy(&src, &exe).unwrap();
        fs::write(vdir.join("LICENSE"), b"GPL").unwrap();

        // W1: podpisany program, ale jego ProductVersion (10.0.x.y) ≠ katalog 1.0.0.
        let mut sp = VerifyingSpawner::new(Recorder::default(), req.clone());
        let e = sp.spawn(&exe, &[], &[]).err().unwrap();
        assert!(is_denial(&e), "{e}");
        assert!(e.to_string().contains("ProductVersion"), "{e}");
        assert!(sp.inner().0.borrow().is_empty());

        // Dalsze kroki bez kroku 6 (plik systemowy nie ma wersji a.b.c.0).
        let mut sp =
            VerifyingSpawner::new(Recorder::default(), req.clone()).without_version_check();
        sp.spawn(&exe, &[], &[]).unwrap();
        let spawned = sp.inner().0.borrow()[0].clone();
        assert_eq!(
            fs::canonicalize(&spawned).unwrap(),
            fs::canonicalize(&exe).unwrap()
        );

        // Podłożona biblioteka obok programu – odmowa, program nie jest uruchamiany.
        fs::write(vdir.join("version.dll"), b"MZ").unwrap();
        let mut sp =
            VerifyingSpawner::new(Recorder::default(), req.clone()).without_version_check();
        let e = sp.spawn(&exe, &[], &[]).err().unwrap();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        assert!(e.to_string().contains("version.dll"), "{e}");
        assert!(sp.inner().0.borrow().is_empty());
        fs::remove_file(vdir.join("version.dll")).unwrap();

        // Junction zamiast katalogu wersji – odmowa.
        let elsewhere = root.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::copy(&src, elsewhere.join(APP_EXE)).unwrap();
        let link = root.path().join("versions").join("2.0.0");
        let st = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&elsewhere)
            .output()
            .unwrap();
        assert!(st.status.success(), "{st:?}");
        let e = check_for_launch(&link.join(APP_EXE), &req).err().unwrap();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied, "{e}");
        fs::remove_dir(&link).unwrap();
        assert!(elsewhere.join(APP_EXE).is_file());
    }

    #[derive(Default)]
    struct Recorder(std::cell::RefCell<Vec<PathBuf>>);

    struct NoChild;
    impl crate::launch::ChildProcess for NoChild {
        fn try_wait(&mut self) -> io::Result<Option<crate::launch::ExitInfo>> {
            Ok(None)
        }
    }

    impl Spawner for Recorder {
        type Child = NoChild;
        fn spawn(
            &mut self,
            exe: &Path,
            _: &[OsString],
            _: &[(OsString, OsString)],
        ) -> io::Result<NoChild> {
            self.0.borrow_mut().push(exe.to_path_buf());
            Ok(NoChild)
        }
    }
}
