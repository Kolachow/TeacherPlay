//! Strona programu (`teacherplay-app.exe`): skąd go uruchomiono i potwierdzenie startu.
//!
//! Launcher przekazuje programowi zmienne środowiskowe:
//! - `TEACHERPLAY_STATE_DIR` – katalog `current.json` i `versions\`,
//! - `TEACHERPLAY_VERSION` – uruchomiona wersja,
//! - `TEACHERPLAY_LAUNCH_ID` – identyfikator próby (brak w trybie tylko do odczytu),
//! - `TEACHERPLAY_LAUNCHER` – ścieżka `TeacherPlay.exe` (restart „przez launcher”).
//!
//! Program woła najpierw [`StartPlan::detect`], potem [`LaunchContext::detect`] i – gdy
//! okno i dane są gotowe – [`LaunchContext::confirm_started`] (w osobnym wątku; czeka na
//! blokadę najwyżej kilka sekund). Bez launchera (np. `cargo run`) `detect` zwraca `None`.
//!
//! Start z pominięciem launchera (K1, docs/review-faza7.md) – np. przypięcie do paska
//! zadań zrobione przed poprawką wskazuje `versions\<wersja>\teacherplay-app.exe`:
//! [`StartPlan`] każe wtedy uruchomić zaufany launcher i zakończyć się. W instalacji
//! „dla wszystkich” zaufany launcher to wyłącznie ten zapisany przez instalator
//! w `HKLM\Software\TeacherPlay\InstallDir` (Program Files), nigdy plik
//! z `%ProgramData%\TeacherPlay` (katalog zapisywalny dla wszystkich). Nowe przypięcia
//! wskazują launcher od razu ([`crate::shell`]).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::layout::{is_within, KnownDirs, LAUNCHER_EXE};
use crate::state::ConfirmOutcome;
use crate::store::{now_ms, StateStore, StoreError, APP_EXE, VERSIONS_DIR};
use crate::version::AppVersion;

pub const ENV_STATE_DIR: &str = "TEACHERPLAY_STATE_DIR";
pub const ENV_VERSION: &str = "TEACHERPLAY_VERSION";
pub const ENV_LAUNCH_ID: &str = "TEACHERPLAY_LAUNCH_ID";
pub const ENV_LAUNCHER: &str = "TEACHERPLAY_LAUNCHER";
/// Ustawiana przez program, gdy sam uruchamia launcher ([`StartPlan::ViaLauncher`]);
/// launcher ją dziedziczy i przekazuje dalej – ochrona przed pętlą.
pub const ENV_RELAUNCHED: &str = "TEACHERPLAY_RELAUNCHED";
/// Wartość w `HKLM\Software\TeacherPlay` (instalator „dla wszystkich”): katalog launchera.
pub const REG_INSTALL_DIR: &str = "InstallDir";

/// Co zrobić na starcie programu (K1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartPlan {
    /// Zwykły start: przez launcher (`Some`) albo bez instalacji (`None`, np. `cargo run`).
    Run(Option<LaunchContext>),
    /// Start z pominięciem launchera: uruchomić ten launcher z tymi samymi argumentami
    /// i zakończyć się (launcher sprawdzi wersję i podpis, przypięcie dalej działa).
    ViaLauncher(PathBuf),
    /// Instalacja „dla wszystkich” bez znanego zaufanego launchera – nie uruchamiać
    /// programu z katalogu zapisywalnego dla wszystkich bez sprawdzenia.
    Refuse,
}

impl StartPlan {
    /// Dla bieżącego procesu (zmienne środowiskowe, `current_exe`, `%ProgramData%`,
    /// rejestr HKLM – tylko odczyt).
    pub fn detect() -> Self {
        let exe = std::env::current_exe().ok();
        let program_data = KnownDirs::from_env().program_data;
        Self::decide(
            |k| std::env::var_os(k),
            exe.as_deref(),
            program_data.as_deref(),
            registered_launcher,
        )
    }

    /// Reguła (testy bez środowiska i rejestru). `registered` – launcher zapisany przez
    /// instalator „dla wszystkich” (czytany tylko w razie potrzeby).
    pub fn decide(
        get: impl Fn(&str) -> Option<OsString>,
        exe: Option<&Path>,
        program_data: Option<&Path>,
        registered: impl FnOnce() -> Option<PathBuf>,
    ) -> Self {
        let set = |k: &str| get(k).is_some_and(|v| !v.is_empty());
        if let Some(ctx) = LaunchContext::from_env_with(&get) {
            return StartPlan::Run(Some(ctx));
        }
        // Launcher już był po drodze (zmienne są, ale nieczytelne) – bez kolejnego skoku.
        let relaunched = set(ENV_STATE_DIR) || set(ENV_RELAUNCHED);
        let Some(ctx) = exe.and_then(|e| LaunchContext::from_app_exe_with(e, program_data)) else {
            return StartPlan::Run(None);
        };
        if is_shared_state_dir(&ctx.state_dir, program_data) {
            if relaunched {
                return StartPlan::Refuse;
            }
            return match registered().filter(|l| l.is_file()) {
                Some(l) => StartPlan::ViaLauncher(l),
                None => StartPlan::Refuse,
            };
        }
        match (&ctx.launcher_exe, relaunched) {
            (Some(l), false) => StartPlan::ViaLauncher(l.clone()),
            _ => StartPlan::Run(Some(ctx)),
        }
    }
}

/// Launcher instalacji „dla wszystkich” z rejestru (`HKLM`, zapis tylko dla
/// administratorów); `None` bez wpisu.
pub fn registered_launcher() -> Option<PathBuf> {
    let dir = crate::language::registry_value(
        crate::language::InstallScope::AllUsers,
        REG_INSTALL_DIR,
        1024,
    )?;
    let dir = PathBuf::from(dir.trim());
    dir.is_absolute().then(|| dir.join(LAUNCHER_EXE))
}

/// Katalog stanu w `%ProgramData%` = instalacja „dla wszystkich” (zapisywalny dla
/// wszystkich użytkowników, więc nie wolno ufać plikom z niego jako launcherowi).
fn is_shared_state_dir(state_dir: &Path, program_data: Option<&Path>) -> bool {
    program_data.is_some_and(|pd| is_within(state_dir, pd))
}

/// Dane uruchomienia programu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchContext {
    pub state_dir: PathBuf,
    pub version: AppVersion,
    pub launch_id: Option<String>,
    /// `TeacherPlay.exe`, jeśli znany.
    pub launcher_exe: Option<PathBuf>,
}

impl LaunchContext {
    /// Ze zmiennych środowiskowych launchera, a gdy ich brak – z położenia programu.
    pub fn detect() -> Option<Self> {
        Self::from_env_with(|k| std::env::var_os(k)).or_else(|| {
            let exe = std::env::current_exe().ok()?;
            Self::from_app_exe(&exe)
        })
    }

    /// Ze zmiennych środowiskowych (funkcja `get` – dla testów bez zmiany środowiska).
    pub fn from_env_with(get: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let nonempty = |k: &str| get(k).filter(|v| !v.is_empty());
        let state_dir = PathBuf::from(nonempty(ENV_STATE_DIR)?);
        let version = nonempty(ENV_VERSION)?.to_str()?.parse().ok()?;
        let launch_id = nonempty(ENV_LAUNCH_ID)
            .and_then(|v| v.into_string().ok())
            .filter(|s| s.len() <= 128);
        let launcher_exe = nonempty(ENV_LAUNCHER).map(PathBuf::from);
        Some(LaunchContext {
            state_dir,
            version,
            launch_id,
            launcher_exe,
        })
    }

    /// Z położenia `…\versions\<wersja>\teacherplay-app.exe`; inne położenie → `None`.
    pub fn from_app_exe(exe: &Path) -> Option<Self> {
        Self::from_app_exe_with(exe, KnownDirs::from_env().program_data.as_deref())
    }

    /// Jak [`Self::from_app_exe`], z jawnym `%ProgramData%`. Launcher z katalogu stanu
    /// jest przyjmowany tylko poza `%ProgramData%` (per-user: katalog należy do
    /// użytkownika); w `%ProgramData%\TeacherPlay` każdy może położyć `TeacherPlay.exe`
    /// (K1), więc wtedy `launcher_exe = None`.
    pub fn from_app_exe_with(exe: &Path, program_data: Option<&Path>) -> Option<Self> {
        let name = exe.file_name()?.to_str()?;
        if !name.eq_ignore_ascii_case(APP_EXE) {
            return None;
        }
        let version_dir = exe.parent()?;
        let version: AppVersion = version_dir.file_name()?.to_str()?.parse().ok()?;
        let versions = version_dir.parent()?;
        if !versions
            .file_name()?
            .to_str()?
            .eq_ignore_ascii_case(VERSIONS_DIR)
        {
            return None;
        }
        let state_dir = versions.parent()?.to_path_buf();
        // Per-user: launcher leży w katalogu stanu; dla wszystkich – nieznany bez zmiennej
        // (plik w katalogu stanu mógł podłożyć dowolny użytkownik).
        let launcher = state_dir.join(LAUNCHER_EXE);
        let launcher_exe = (!is_shared_state_dir(&state_dir, program_data) && launcher.is_file())
            .then_some(launcher);
        Some(LaunchContext {
            state_dir,
            version,
            launch_id: None,
            launcher_exe,
        })
    }

    pub fn store(&self) -> StateStore {
        StateStore::new(&self.state_dir)
    }

    /// Sygnał „started”: oznacza próbę jako `confirmed` i zeruje licznik awarii
    /// aktywnej wersji. Woływać raz, gdy okno i dane programu są gotowe.
    pub fn confirm_started(&self) -> Result<ConfirmOutcome, StoreError> {
        let now = now_ms();
        self.store()
            .with_lock_timeout(Duration::from_secs(10))
            .update(|s| s.confirm(self.launch_id.as_deref(), &self.version, now))
    }

    /// Polecenie ponownego uruchomienia przez launcher (np. po powrocie do poprzedniej
    /// wersji); `None`, gdy launcher nie jest znany.
    pub fn restart_command(&self, args: &[OsString]) -> Option<Command> {
        let exe = self.launcher_exe.as_ref()?;
        let mut cmd = Command::new(exe);
        crate::shell::without_console(&mut cmd).args(args);
        Some(cmd)
    }

    /// Instalacja „dla wszystkich” (albo nieznana): katalog stanu nie jest katalogiem
    /// launchera, więc `versions\` może być zapisywalny dla innych użytkowników.
    pub fn is_shared_install(&self) -> bool {
        match self.launcher_exe.as_ref().and_then(|l| l.parent()) {
            Some(dir) => !same_dir(dir, &self.state_dir),
            None => true,
        }
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// Biblioteki DLL ładowane w trakcie działania programu tylko z `System32` (bez katalogu
/// programu i katalogu bieżącego). `teacherplay-app` woła to na samym początku `main`
/// zawsze (Faza 6); ważne zwłaszcza w instalacji „dla wszystkich”
/// ([`LaunchContext::is_shared_install`]): katalog wersji jest tam zapisywalny dla innych
/// użytkowników, a launcher sprawdza go tylko przed startem. Biblioteki importowane
/// statycznie ogranicza opcja linkera `/DEPENDENTLOADFLAG:0x800` (build.rs). Zwraca
/// `false`, gdy Windows odmówił.
pub fn harden_dll_search() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::LibraryLoader::{
            SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        // SAFETY: zmiana ustawienia procesu, bez wskaźników.
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn ze_zmiennych() {
        let env: HashMap<&str, &str> = [
            (ENV_STATE_DIR, r"D:\x\TeacherPlay"),
            (ENV_VERSION, "1.3.0"),
            (ENV_LAUNCH_ID, "abc"),
            (ENV_LAUNCHER, r"D:\x\TeacherPlay\TeacherPlay.exe"),
        ]
        .into();
        let get = |k: &str| env.get(k).map(OsString::from);
        let c = LaunchContext::from_env_with(get).unwrap();
        assert_eq!(c.state_dir, PathBuf::from(r"D:\x\TeacherPlay"));
        assert_eq!(c.version.to_string(), "1.3.0");
        assert_eq!(c.launch_id.as_deref(), Some("abc"));
        assert!(c.launcher_exe.is_some());
        assert!(!c.is_shared_install());
        let shared = LaunchContext {
            state_dir: PathBuf::from(r"C:\ProgramData\TeacherPlay"),
            launcher_exe: Some(PathBuf::from(
                r"C:\Program Files\TeacherPlay\TeacherPlay.exe",
            )),
            ..c.clone()
        };
        assert!(shared.is_shared_install());
        assert!(LaunchContext {
            launcher_exe: None,
            ..c
        }
        .is_shared_install());
        assert!(LaunchContext::from_env_with(|_| None).is_none());
        let bad = |k: &str| match k {
            ENV_STATE_DIR => Some(OsString::from("x")),
            ENV_VERSION => Some(OsString::from("..\\..")),
            _ => None,
        };
        assert!(LaunchContext::from_env_with(bad).is_none());
    }

    #[test]
    fn ograniczenie_wyszukiwania_dll() {
        // Tylko System32 – biblioteki systemowe nadal się ładują (np. przy WinVerifyTrust).
        assert!(harden_dll_search());
        let exe = std::env::current_exe().unwrap();
        let r = crate::trust::inspect_file(&exe, crate::trust::Revocation::Offline).unwrap();
        assert_eq!(r.status, crate::trust::TrustStatus::NotSigned);
    }

    #[test]
    fn z_polozenia_programu() {
        let t = tempfile::tempdir().unwrap();
        let exe = t
            .path()
            .join("versions")
            .join("1.2.0")
            .join("TeacherPlay-App.EXE");
        let c = LaunchContext::from_app_exe_with(&exe, None).unwrap();
        assert_eq!(c.state_dir, t.path());
        assert_eq!(c.version.to_string(), "1.2.0");
        assert_eq!(c.launcher_exe, None);
        std::fs::write(t.path().join(LAUNCHER_EXE), b"MZ").unwrap();
        assert!(LaunchContext::from_app_exe_with(&exe, None)
            .unwrap()
            .launcher_exe
            .is_some());
        assert!(!LaunchContext::from_app_exe_with(&exe, None)
            .unwrap()
            .is_shared_install());
        for bad in [
            t.path().join("debug").join("teacherplay-app.exe"),
            t.path()
                .join("versions")
                .join("x")
                .join("teacherplay-app.exe"),
            t.path()
                .join("other")
                .join("1.2.0")
                .join("teacherplay-app.exe"),
            t.path().join("versions").join("1.2.0").join("tp-app.exe"),
        ] {
            assert!(
                LaunchContext::from_app_exe_with(&bad, None).is_none(),
                "{bad:?}"
            );
        }
    }
}

#[cfg(test)]
mod k1_tests {
    //! K1 (docs/review-faza7.md): start z pominięciem launchera.
    use super::*;
    use std::collections::HashMap;
    use std::fs;

    struct Layout {
        _t: tempfile::TempDir,
        program_data: PathBuf,
        program_files: PathBuf,
        shared_app: PathBuf,
        per_user_dir: PathBuf,
        per_user_app: PathBuf,
    }

    fn layout() -> Layout {
        let t = tempfile::tempdir().unwrap();
        let program_data = t.path().join("ProgramData");
        let program_files = t.path().join("Program Files").join("TeacherPlay");
        let shared_app = program_data
            .join("TeacherPlay")
            .join("versions")
            .join("1.3.0")
            .join(APP_EXE);
        let per_user_dir = t.path().join("Local").join("Programs").join("TeacherPlay");
        let per_user_app = per_user_dir.join("versions").join("1.3.0").join(APP_EXE);
        for f in [&shared_app, &per_user_app] {
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, b"MZ").unwrap();
        }
        fs::create_dir_all(&program_files).unwrap();
        fs::write(program_files.join(LAUNCHER_EXE), b"MZ").unwrap();
        fs::write(per_user_dir.join(LAUNCHER_EXE), b"MZ").unwrap();
        Layout {
            _t: t,
            program_data,
            program_files,
            shared_app,
            per_user_dir,
            per_user_app,
        }
    }

    fn no_env(_: &str) -> Option<OsString> {
        None
    }

    #[test]
    fn launcher_podlozony_w_programdata_jest_ignorowany() {
        let l = layout();
        // Ktoś położył TeacherPlay.exe w %ProgramData%\TeacherPlay.
        let fake = l.program_data.join("TeacherPlay").join(LAUNCHER_EXE);
        fs::write(&fake, b"MZ evil").unwrap();
        let c = LaunchContext::from_app_exe_with(&l.shared_app, Some(&l.program_data)).unwrap();
        assert_eq!(c.launcher_exe, None);
        assert!(c.is_shared_install());
        assert_eq!(c.restart_command(&[]).map(|_| ()), None);
        // Start z przypięcia: zaufany launcher z rejestru (Program Files), nie z ProgramData.
        let plan = StartPlan::decide(no_env, Some(&l.shared_app), Some(&l.program_data), || {
            Some(l.program_files.join(LAUNCHER_EXE))
        });
        assert_eq!(
            plan,
            StartPlan::ViaLauncher(l.program_files.join(LAUNCHER_EXE))
        );
    }

    #[test]
    fn dla_wszystkich_bez_wpisu_w_rejestrze_odmowa() {
        let l = layout();
        let plan = StartPlan::decide(no_env, Some(&l.shared_app), Some(&l.program_data), || None);
        assert_eq!(plan, StartPlan::Refuse);
        // Wpis wskazuje nieistniejący plik – też odmowa.
        let plan = StartPlan::decide(no_env, Some(&l.shared_app), Some(&l.program_data), || {
            Some(l.program_files.join("brak.exe"))
        });
        assert_eq!(plan, StartPlan::Refuse);
        // Ponowny start po skoku przez launcher bez czytelnych zmiennych – bez pętli.
        let relaunched = |k: &str| (k == ENV_RELAUNCHED).then(|| OsString::from("1"));
        let plan = StartPlan::decide(
            relaunched,
            Some(&l.shared_app),
            Some(&l.program_data),
            || Some(l.program_files.join(LAUNCHER_EXE)),
        );
        assert_eq!(plan, StartPlan::Refuse);
    }

    #[test]
    fn per_user_przez_launcher_z_katalogu_stanu() {
        let l = layout();
        let plan = StartPlan::decide(no_env, Some(&l.per_user_app), Some(&l.program_data), || {
            panic!("per-user nie czyta HKLM")
        });
        assert_eq!(
            plan,
            StartPlan::ViaLauncher(l.per_user_dir.join(LAUNCHER_EXE))
        );
        // Bez launchera obok (np. ręczna kopia) – zwykły start bez launchera.
        fs::remove_file(l.per_user_dir.join(LAUNCHER_EXE)).unwrap();
        match StartPlan::decide(no_env, Some(&l.per_user_app), Some(&l.program_data), || {
            None
        }) {
            StartPlan::Run(Some(c)) => assert_eq!(c.launcher_exe, None),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn start_przez_launcher_i_bez_instalacji() {
        let l = layout();
        let env: HashMap<&str, OsString> = [
            (
                ENV_STATE_DIR,
                l.program_data.join("TeacherPlay").into_os_string(),
            ),
            (ENV_VERSION, "1.3.0".into()),
            (
                ENV_LAUNCHER,
                l.program_files.join(LAUNCHER_EXE).into_os_string(),
            ),
        ]
        .into();
        let get = |k: &str| env.get(k).cloned();
        match StartPlan::decide(get, Some(&l.shared_app), Some(&l.program_data), || {
            panic!("bez rejestru")
        }) {
            StartPlan::Run(Some(c)) => {
                assert_eq!(c.launcher_exe, Some(l.program_files.join(LAUNCHER_EXE)))
            }
            other => panic!("{other:?}"),
        }
        // `cargo run` (exe poza versions\) – zwykły start bez launchera.
        let dev = l.program_files.join("teacherplay-app.exe");
        assert_eq!(
            StartPlan::decide(no_env, Some(&dev), Some(&l.program_data), || None),
            StartPlan::Run(None)
        );
    }
}
