//! Atomowy zapis i podmiana plików (PLAN.md §4.2 p. 3: plik tymczasowy w tym samym
//! katalogu + `MoveFileEx` z `REPLACE_EXISTING`). Używane przez launcher i tp-update.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Przyrostek plików tymczasowych: `<nazwa>.tmp-<pid>-<n>`.
pub const TMP_MARKER: &str = ".tmp-";

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Unikalna ścieżka pliku tymczasowego obok `path` (ten sam katalog = ten sam wolumin,
/// więc podmiana jest atomowa).
pub fn temp_path_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("{name}{TMP_MARKER}{}-{n}", std::process::id()))
}

/// Zapisuje `bytes` do `path` atomowo: czytelnik widzi starą albo nową treść, nigdy
/// połowę. Treść jest utrwalana na dysku (`FlushFileBuffers`) przed podmianą, a podmiana
/// z `MOVEFILE_WRITE_THROUGH`. Przy błędzie plik tymczasowy jest usuwany, a `path`
/// zostaje bez zmian.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = temp_path_for(path);
    let result = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        replace_file(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Przenosi `src` na miejsce `dst`, zastępując istniejący plik (jedna operacja systemu
/// plików). Krótkie ponowienia, gdy plik chwilowo trzyma np. antywirus.
pub fn replace_file(src: &Path, dst: &Path) -> io::Result<()> {
    let mut last = None;
    for attempt in 0..10u64 {
        match sys_replace(src, dst) {
            Ok(()) => return Ok(()),
            Err(e) if is_transient(&e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(10 + attempt * 10));
            }
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("replace_file")))
}

fn is_transient(e: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED (5), ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33).
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

#[cfg(windows)]
fn sys_replace(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (s, d) = (wide(src), wide(dst));
    // SAFETY: obie ścieżki są zakończonymi zerem buforami UTF-16, żyjącymi do końca wywołania.
    let ok = unsafe {
        MoveFileExW(
            s.as_ptr(),
            d.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn sys_replace(src: &Path, dst: &Path) -> io::Result<()> {
    fs::rename(src, dst)
}

/// Usuwa pozostałe po przerwanym zapisie pliki `<nazwa>.tmp-*` obok `path`. Wołać tylko
/// pod blokadą, która chroni zapisy tego pliku (wtedy żaden zapis nie trwa).
pub fn remove_stale_temps(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let prefix = format!("{}{TMP_MARKER}", name.to_string_lossy());
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let is_ours = e.file_name().to_string_lossy().starts_with(&prefix);
        if is_ours && e.file_type().map(|t| t.is_file()).unwrap_or(false) {
            let _ = fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zapis_atomowy_zastepuje_i_nie_zostawia_smieci() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("current.json");
        atomic_write(&p, b"one").unwrap();
        atomic_write(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn blad_zapisu_nie_zmienia_pliku() {
        let dir = tempfile::tempdir().unwrap();
        // Cel jest katalogiem – podmiana musi się nie udać.
        let p = dir.path().join("current.json");
        fs::create_dir(&p).unwrap();
        fs::write(p.join("x"), b"keep").unwrap();
        assert!(atomic_write(&p, b"new").is_err());
        assert_eq!(fs::read(p.join("x")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn sprzatanie_tylko_wlasnych_tymczasowych() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("current.json");
        fs::write(dir.path().join("current.json.tmp-1-2"), b"x").unwrap();
        fs::write(dir.path().join("other.tmp-1-2"), b"x").unwrap();
        fs::write(&p, b"keep").unwrap();
        remove_stale_temps(&p);
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["current.json", "other.tmp-1-2"]);
    }
}
