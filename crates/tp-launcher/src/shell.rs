//! Pasek zadań i okna systemowe (K1, docs/review-faza7.md).
//!
//! Bez tych ustawień Windows przypina do paska zadań (i zapisuje na liście skoków)
//! ścieżkę działającego procesu, czyli `versions\<wersja>\teacherplay-app.exe`:
//! - start z takiego przypięcia omija launcher (w trybie „dla wszystkich” bez
//!   sprawdzenia podpisu programu z katalogu zapisywalnego dla wszystkich),
//! - przypięcie przestaje działać, gdy tp-update usunie stary katalog wersji.
//!
//! Dlatego program:
//! 1. przed utworzeniem okna ustawia AppUserModelID procesu ([`set_process_app_id`]) –
//!    ten sam, co w skrótach instalatora (`[Icons] AppUserModelID`), więc okno i skrót
//!    to dla paska jedna aplikacja;
//! 2. na oknie ustawia `System.AppUserModel.ID`, `RelaunchCommand` = launcher,
//!    `RelaunchDisplayNameResource` i `RelaunchIconResource`
//!    ([`set_window_relaunch`]) – przypięcie działającego okna wskazuje launcher, także
//!    w instalacjach zaktualizowanych przez tp-update (skróty sprzed poprawki nie mają
//!    AppUserModelID).

use std::io;
use std::path::Path;

/// AppUserModelID programu (taki sam w `installer\TeacherPlay.iss`, test
/// `aumid_zgodny_z_instalatorem`). Nie zmieniać – po nim Windows łączy okno ze skrótem.
pub const APP_USER_MODEL_ID: &str = "TeacherPlay.TeacherPlay";
/// Nazwa przypiętej pozycji (bez tłumaczeń – nazwa własna).
pub const RELAUNCH_DISPLAY_NAME: &str = "TeacherPlay";

/// Polecenie ponownego uruchomienia: launcher w cudzysłowie, bez parametrów (jak skrót).
pub fn relaunch_command(launcher: &Path) -> String {
    format!("\"{}\"", launcher.display())
}

/// AppUserModelID całego procesu; woływać przed utworzeniem okna. `false` – odmowa
/// Windows (bez skutków dla działania programu).
pub fn set_process_app_id() -> bool {
    imp::set_process_app_id()
}

/// Właściwości okna `hwnd` (patrz opis modułu).
///
/// # Safety
/// `hwnd` musi być uchwytem istniejącego okna należącego do tego procesu.
pub unsafe fn set_window_relaunch(hwnd: *mut std::ffi::c_void, launcher: &Path) -> io::Result<()> {
    imp::set_window_relaunch(hwnd, launcher)
}

/// Okno błędu (ikona błędu, OK) bez okna-rodzica.
pub fn message_box(title: &str, text: &str) {
    imp::message_box(title, text)
}

/// `CREATE_NO_WINDOW` dla procesu potomnego (obrona w głębi, Faza 9): oba exe są
/// aplikacjami okienkowymi (podsystem PE 2), ale gdyby potomny był konsolowy, Windows
/// nie otworzy dla niego okna konsoli (ani Windows Terminal). Dla procesów okienkowych
/// flaga nic nie zmienia.
pub fn without_console(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use windows_sys::core::GUID;

    /// `PKEY_AppUserModel_*` (propkey.h): wspólny FMTID, różne PID.
    const FMTID_APP_USER_MODEL: GUID = GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3);
    pub(super) const PID_RELAUNCH_COMMAND: u32 = 2;
    pub(super) const PID_RELAUNCH_ICON: u32 = 3;
    pub(super) const PID_RELAUNCH_DISPLAY_NAME: u32 = 4;
    pub(super) const PID_ID: u32 = 5;
    const IID_IPROPERTYSTORE: GUID = GUID::from_u128(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);
    const VT_LPWSTR: u16 = 31;

    #[repr(C)]
    pub(super) struct PropertyKey {
        fmtid: GUID,
        pid: u32,
    }

    pub(super) fn key(pid: u32) -> PropertyKey {
        PropertyKey {
            fmtid: FMTID_APP_USER_MODEL,
            pid,
        }
    }

    /// Układ `PROPVARIANT` (24 B na x64, 16 B na x86): typ, 3 pola zarezerwowane, unia.
    #[repr(C)]
    pub(super) struct PropVariant {
        pub(super) vt: u16,
        reserved: [u16; 3],
        pub(super) data: [usize; 2],
    }

    impl PropVariant {
        pub(super) fn empty() -> Self {
            PropVariant {
                vt: 0,
                reserved: [0; 3],
                data: [0; 2],
            }
        }
    }

    /// Tablica metod `IPropertyStore` (IUnknown + 5 metod, kolejność z propsys.h).
    #[repr(C)]
    pub(super) struct PropertyStoreVtbl {
        _query_interface: usize,
        _add_ref: usize,
        pub(super) release: unsafe extern "system" fn(*mut c_void) -> u32,
        _get_count: usize,
        _get_at: usize,
        #[cfg_attr(not(test), allow(dead_code))]
        pub(super) get_value:
            unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut PropVariant) -> i32,
        set_value:
            unsafe extern "system" fn(*mut c_void, *const PropertyKey, *const PropVariant) -> i32,
        commit: unsafe extern "system" fn(*mut c_void) -> i32,
    }

    pub(super) struct Store(pub(super) *mut c_void);

    impl Store {
        pub(super) unsafe fn for_window(hwnd: *mut c_void) -> io::Result<Store> {
            use windows_sys::Win32::UI::Shell::PropertiesSystem::SHGetPropertyStoreForWindow;
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let hr = SHGetPropertyStoreForWindow(hwnd, &IID_IPROPERTYSTORE, &mut ptr);
            if hr < 0 || ptr.is_null() {
                return Err(io::Error::from_raw_os_error(hr));
            }
            Ok(Store(ptr))
        }

        pub(super) unsafe fn vtbl(&self) -> &PropertyStoreVtbl {
            &**(self.0 as *const *const PropertyStoreVtbl)
        }

        unsafe fn set_string(&self, pid: u32, value: &str) -> io::Result<()> {
            let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
            let mut pv = PropVariant::empty();
            pv.vt = VT_LPWSTR;
            pv.data[0] = wide.as_ptr() as usize;
            // SetValue kopiuje wartość; `wide` żyje do końca wywołania.
            let hr = (self.vtbl().set_value)(self.0, &key(pid), &pv);
            if hr < 0 {
                return Err(io::Error::from_raw_os_error(hr));
            }
            Ok(())
        }
    }

    impl Drop for Store {
        fn drop(&mut self) {
            // SAFETY: wskaźnik z udanego SHGetPropertyStoreForWindow, zwalniany raz.
            unsafe {
                (self.vtbl().release)(self.0);
            }
        }
    }

    pub(super) fn set_process_app_id() -> bool {
        use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
        let id: Vec<u16> = APP_USER_MODEL_ID.encode_utf16().chain([0]).collect();
        // SAFETY: tekst zakończony zerem żyje do końca wywołania.
        unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) >= 0 }
    }

    pub(super) unsafe fn set_window_relaunch(hwnd: *mut c_void, launcher: &Path) -> io::Result<()> {
        let store = Store::for_window(hwnd)?;
        // Polecenie i nazwa muszą być ustawione razem; Windows bierze je pod uwagę tylko
        // przy ustawionym ID okna.
        store.set_string(PID_RELAUNCH_COMMAND, &relaunch_command(launcher))?;
        store.set_string(PID_RELAUNCH_DISPLAY_NAME, RELAUNCH_DISPLAY_NAME)?;
        store.set_string(PID_RELAUNCH_ICON, &format!("{},0", launcher.display()))?;
        store.set_string(PID_ID, APP_USER_MODEL_ID)?;
        let _ = (store.vtbl().commit)(store.0);
        Ok(())
    }

    pub(super) fn message_box(title: &str, text: &str) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
        let (t, m) = (wide(title), wide(text));
        // SAFETY: bufory UTF-16 zakończone zerem żyją do końca wywołania; brak okna-rodzica.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                m.as_ptr(),
                t.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub(super) fn set_process_app_id() -> bool {
        false
    }
    pub(super) unsafe fn set_window_relaunch(
        _hwnd: *mut std::ffi::c_void,
        _launcher: &Path,
    ) -> io::Result<()> {
        Ok(())
    }
    pub(super) fn message_box(title: &str, text: &str) {
        eprintln!("{title}: {text}");
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::imp::*;
    use super::*;
    use std::ffi::c_void;

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    /// Odczyt tekstu z magazynu właściwości okna (`None` – brak wartości).
    unsafe fn read(store: &Store, pid: u32) -> Option<String> {
        let mut pv = PropVariant::empty();
        let hr = (store.vtbl().get_value)(store.0, &key(pid), &mut pv);
        assert!(hr >= 0, "GetValue 0x{hr:08X}");
        if pv.vt != 31 || pv.data[0] == 0 {
            return None;
        }
        let p = pv.data[0] as *mut u16;
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p.cast());
        Some(s)
    }

    #[test]
    fn okno_przypina_launcher() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};
        let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
        // SAFETY: niewidoczne okno klasy systemowej, niszczone na końcu testu.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let launcher = Path::new(r"C:\Program Files\TeacherPlay\TeacherPlay.exe");
        // SAFETY: okno tego procesu, istnieje do DestroyWindow.
        unsafe {
            let store = Store::for_window(hwnd).unwrap();
            assert_eq!(read(&store, PID_RELAUNCH_COMMAND), None);
            drop(store);
            super::set_window_relaunch(hwnd, launcher).unwrap();
            let store = Store::for_window(hwnd).unwrap();
            assert_eq!(
                read(&store, PID_RELAUNCH_COMMAND).as_deref(),
                Some(r#""C:\Program Files\TeacherPlay\TeacherPlay.exe""#)
            );
            assert_eq!(read(&store, PID_ID).as_deref(), Some(APP_USER_MODEL_ID));
            assert_eq!(
                read(&store, PID_RELAUNCH_DISPLAY_NAME).as_deref(),
                Some(RELAUNCH_DISPLAY_NAME)
            );
            assert_eq!(
                read(&store, PID_RELAUNCH_ICON).as_deref(),
                Some(r"C:\Program Files\TeacherPlay\TeacherPlay.exe,0")
            );
            drop(store);
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn aumid_zgodny_z_instalatorem() {
        // Skróty instalatora muszą mieć ten sam AppUserModelID co okno programu.
        let iss = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../installer/TeacherPlay.iss"
        ))
        .unwrap();
        let define = format!("#define AppUserModelID \"{APP_USER_MODEL_ID}\"");
        assert!(iss.lines().any(|l| l.trim() == define), "brak {define}");
        let needle = "AppUserModelID: \"{#AppUserModelID}\"";
        let icons: Vec<&str> = iss
            .lines()
            .skip_while(|l| l.trim() != "[Icons]")
            .skip(1)
            .take_while(|l| !l.trim_start().starts_with('['))
            .filter(|l| l.starts_with("Name:"))
            .collect();
        assert_eq!(icons.len(), 2, "{icons:?}");
        for l in icons {
            assert!(l.contains(needle), "skrót bez {needle}: {l}");
        }
    }
}
