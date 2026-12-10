//! Systemowe okna „Otwórz” i „Zapisz jako” bez śladu w „Ostatnich” Windows (P2-D1).
//!
//! Własna obsługa `IFileOpenDialog`/`IFileSaveDialog` (COM, crate `windows`) zamiast rfd:
//! rfd nie pozwala ustawić `FOS_DONTADDTORECENT`, a bez tej flagi okno systemowe woła
//! `SHAddToRecentDocs` – wybrany plik trafia do `%APPDATA%\Microsoft\Windows\Recent`
//! i do listy skoków TeacherPlay (PLAN.md §4.5: „bez śladu”).
//!
//! Okno jest modalne względem okna programu (uchwyt z [`Owner`]). Każdy błąd COM wraca
//! jako [`DialogError`] – wywołujący zapisuje go w logu, program nie panikuje.
//! Anulowanie okna to nie błąd: pusta lista albo `None`.

use std::path::PathBuf;

/// Uchwyt okna właściciela (HWND jako liczba); `None` – okno bez właściciela.
pub type Owner = Option<isize>;

/// Filtr plików: nazwa widoczna w oknie (z Fluent) i rozszerzenia bez kropki.
pub struct Filter<'a> {
    pub name: &'a str,
    pub extensions: &'a [&'a str],
}

impl Filter<'_> {
    /// Wzorzec dla okna systemowego, np. `*.mp3;*.wav`.
    pub fn pattern(&self) -> String {
        self.extensions
            .iter()
            .map(|e| format!("*.{}", e.trim_start_matches('.')))
            .collect::<Vec<_>>()
            .join(";")
    }
}

/// Błąd okna plików (COM) – tylko do logu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogError(pub String);

impl std::fmt::Display for DialogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DialogError {}

/// Okno „Otwórz”: jeden plik albo (`multiple`) wiele. Pusta lista = anulowano.
pub fn open_files(
    owner: Owner,
    title: &str,
    filter: &Filter<'_>,
    multiple: bool,
) -> Result<Vec<PathBuf>, DialogError> {
    imp::open_files(owner, title, filter, multiple)
}

/// Okno „Zapisz jako” z proponowaną nazwą; rozszerzenie z filtra dopisywane, gdy go brak.
/// `None` = anulowano.
pub fn save_file(
    owner: Owner,
    title: &str,
    filter: &Filter<'_>,
    file_name: &str,
) -> Result<Option<PathBuf>, DialogError> {
    imp::save_file(owner, title, filter, file_name)
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    use windows::core::{Interface, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
        FILEOPENDIALOGOPTIONS, FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST,
        FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
        SIGDN_FILESYSPATH,
    };

    use super::{DialogError, Filter, Owner};

    /// Flagi wspólne: bez wpisu w „Ostatnich”, tylko pliki z dysku, bez zmiany katalogu
    /// bieżącego procesu.
    pub(crate) const COMMON: FILEOPENDIALOGOPTIONS =
        FILEOPENDIALOGOPTIONS(FOS_DONTADDTORECENT.0 | FOS_FORCEFILESYSTEM.0 | FOS_NOCHANGEDIR.0);

    fn err(what: &str, e: windows::core::Error) -> DialogError {
        DialogError(format!("{what}: {e} (0x{:08X})", e.code().0 as u32))
    }

    /// COM w trybie STA na czas okna. Wątek okna winit ma już COM (OleInitialize) – wtedy
    /// `S_FALSE` i tak trzeba zrównoważyć `CoUninitialize`. Inny tryb wątku
    /// (`RPC_E_CHANGED_MODE`) – próbujemy bez własnej inicjalizacji.
    pub(crate) struct ComGuard(bool);

    impl ComGuard {
        pub(crate) fn new() -> Self {
            // SAFETY: bez wskaźników; zrównoważone w Drop tylko przy powodzeniu.
            let hr =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            Self(hr.is_ok())
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: para do udanego CoInitializeEx w tym samym wątku.
                unsafe { CoUninitialize() };
            }
        }
    }

    /// Ustawia wspólne elementy okna: flagi, tytuł, filtr.
    fn configure(
        dialog: &IFileDialog,
        title: &str,
        filter: &Filter<'_>,
        extra: FILEOPENDIALOGOPTIONS,
    ) -> Result<(), DialogError> {
        let name = HSTRING::from(filter.name);
        let pattern = HSTRING::from(filter.pattern());
        let spec = [COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        }];
        // SAFETY: obiekt COM z tego wątku; łańcuchy żyją do końca funkcji (okno je kopiuje).
        unsafe {
            let options = dialog.GetOptions().map_err(|e| err("GetOptions", e))?;
            dialog
                .SetOptions(options | COMMON | extra)
                .map_err(|e| err("SetOptions", e))?;
            dialog
                .SetTitle(&HSTRING::from(title))
                .map_err(|e| err("SetTitle", e))?;
            dialog
                .SetFileTypes(&spec)
                .map_err(|e| err("SetFileTypes", e))?;
            dialog
                .SetFileTypeIndex(1)
                .map_err(|e| err("SetFileTypeIndex", e))?;
        }
        Ok(())
    }

    /// Okno „Otwórz” gotowe do pokazania (bez `Show`; używane też w testach).
    pub(crate) fn prepare_open(
        title: &str,
        filter: &Filter<'_>,
        multiple: bool,
    ) -> Result<IFileOpenDialog, DialogError> {
        // SAFETY: zwykłe utworzenie obiektu COM w procesie.
        let dialog: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| err("CoCreateInstance(FileOpenDialog)", e))?;
        let mut extra = FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST;
        if multiple {
            extra |= FOS_ALLOWMULTISELECT;
        }
        configure(
            &dialog.cast().map_err(|e| err("cast", e))?,
            title,
            filter,
            extra,
        )?;
        Ok(dialog)
    }

    /// Okno „Zapisz jako” gotowe do pokazania (bez `Show`; używane też w testach).
    pub(crate) fn prepare_save(
        title: &str,
        filter: &Filter<'_>,
        file_name: &str,
    ) -> Result<IFileSaveDialog, DialogError> {
        // SAFETY: zwykłe utworzenie obiektu COM w procesie.
        let dialog: IFileSaveDialog =
            unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| err("CoCreateInstance(FileSaveDialog)", e))?;
        configure(
            &dialog.cast().map_err(|e| err("cast", e))?,
            title,
            filter,
            FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST,
        )?;
        // SAFETY: obiekt COM z tego wątku, łańcuchy żyją na czas wywołań.
        unsafe {
            dialog
                .SetFileName(&HSTRING::from(file_name))
                .map_err(|e| err("SetFileName", e))?;
            if let Some(ext) = filter.extensions.first() {
                dialog
                    .SetDefaultExtension(&HSTRING::from(ext.trim_start_matches('.')))
                    .map_err(|e| err("SetDefaultExtension", e))?;
            }
        }
        Ok(dialog)
    }

    /// `Show` modalnie względem właściciela. `Ok(false)` = anulowano.
    fn show(dialog: &IFileDialog, owner: Owner) -> Result<bool, DialogError> {
        let hwnd = owner.map(|h| HWND(h as *mut _));
        // SAFETY: uchwyt okna programu (albo brak); pętla komunikatów okna w tym wątku.
        match unsafe { dialog.Show(hwnd) } {
            Ok(()) => Ok(true),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(false),
            Err(e) => Err(err("Show", e)),
        }
    }

    fn path_of(item: &IShellItem) -> Result<PathBuf, DialogError> {
        // SAFETY: bufor od GetDisplayName zwalniany przez CoTaskMemFree po skopiowaniu.
        unsafe {
            let raw = item
                .GetDisplayName(SIGDN_FILESYSPATH)
                .map_err(|e| err("GetDisplayName", e))?;
            let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
            CoTaskMemFree(Some(raw.0 as *const _));
            Ok(path)
        }
    }

    pub(super) fn open_files(
        owner: Owner,
        title: &str,
        filter: &Filter<'_>,
        multiple: bool,
    ) -> Result<Vec<PathBuf>, DialogError> {
        let _com = ComGuard::new();
        let dialog = prepare_open(title, filter, multiple)?;
        if !show(&dialog.cast().map_err(|e| err("cast", e))?, owner)? {
            return Ok(Vec::new());
        }
        // SAFETY: obiekt COM z tego wątku, po udanym Show.
        unsafe {
            let items = dialog.GetResults().map_err(|e| err("GetResults", e))?;
            let count = items.GetCount().map_err(|e| err("GetCount", e))?;
            (0..count)
                .map(|i| path_of(&items.GetItemAt(i).map_err(|e| err("GetItemAt", e))?))
                .collect()
        }
    }

    pub(super) fn save_file(
        owner: Owner,
        title: &str,
        filter: &Filter<'_>,
        file_name: &str,
    ) -> Result<Option<PathBuf>, DialogError> {
        let _com = ComGuard::new();
        let dialog = prepare_save(title, filter, file_name)?;
        if !show(&dialog.cast().map_err(|e| err("cast", e))?, owner)? {
            return Ok(None);
        }
        // SAFETY: obiekt COM z tego wątku, po udanym Show.
        let item = unsafe { dialog.GetResult() }.map_err(|e| err("GetResult", e))?;
        path_of(&item).map(Some)
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;

    use super::{DialogError, Filter, Owner};

    pub(super) fn open_files(
        _: Owner,
        _: &str,
        _: &Filter<'_>,
        _: bool,
    ) -> Result<Vec<PathBuf>, DialogError> {
        Err(DialogError("okno plików: tylko Windows".into()))
    }

    pub(super) fn save_file(
        _: Owner,
        _: &str,
        _: &Filter<'_>,
        _: &str,
    ) -> Result<Option<PathBuf>, DialogError> {
        Err(DialogError("okno plików: tylko Windows".into()))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::imp::{prepare_open, prepare_save, ComGuard, COMMON};
    use super::*;
    use windows::Win32::UI::Shell::{
        FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
    };

    const AUDIO: Filter<'static> = Filter {
        name: "Pliki dźwiękowe",
        extensions: &["mp3", "wav", "flac"],
    };

    #[test]
    fn wzorzec_filtra() {
        assert_eq!(AUDIO.pattern(), "*.mp3;*.wav;*.flac");
        let f = Filter {
            name: "x",
            extensions: &[".tpplaylist"],
        };
        assert_eq!(f.pattern(), "*.tpplaylist");
    }

    /// Okno nie jest pokazywane – sprawdzane są tylko ustawione flagi i tytuł/filtr
    /// przyjęte przez obiekt COM.
    #[test]
    fn okno_otworz_bez_sladu_w_ostatnich() {
        let _com = ComGuard::new();
        for multiple in [false, true] {
            let dialog = prepare_open("Dodaj pliki – ąę", &AUDIO, multiple).expect("okno");
            // SAFETY: obiekt COM z tego wątku.
            let options = unsafe { dialog.GetOptions() }.unwrap();
            assert_eq!(options & COMMON, COMMON);
            assert_eq!(options & FOS_DONTADDTORECENT, FOS_DONTADDTORECENT);
            assert_eq!(options & FOS_FORCEFILESYSTEM, FOS_FORCEFILESYSTEM);
            assert_eq!(
                options & FOS_ALLOWMULTISELECT == FOS_ALLOWMULTISELECT,
                multiple
            );
        }
    }

    #[test]
    fn okno_zapisz_bez_sladu_w_ostatnich() {
        let _com = ComGuard::new();
        let filter = Filter {
            name: "Playlisty TeacherPlay",
            extensions: &["tpplaylist"],
        };
        let dialog = prepare_save("Eksportuj", &filter, "Lekcja 1.tpplaylist").expect("okno");
        // SAFETY: obiekt COM z tego wątku.
        let options = unsafe { dialog.GetOptions() }.unwrap();
        assert_eq!(options & FOS_DONTADDTORECENT, FOS_DONTADDTORECENT);
        assert_eq!(options & FOS_OVERWRITEPROMPT, FOS_OVERWRITEPROMPT);
        // SAFETY: jw.; bufor zwolniony po porównaniu.
        unsafe {
            let name = dialog.GetFileName().unwrap();
            assert_eq!(name.to_string().unwrap(), "Lekcja 1.tpplaylist");
            windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
        }
    }
}
