//! Rozmiar, położenie i maksymalizacja okna w sesji (PLAN.md §3.3, §12; przegląd 3, P3-W5).
//!
//! Zapis: `GetWindowRect` okna w zwykłym stanie (piksele ekranu; `GetWindowPlacement`
//! zwraca na drugim monitorze o innym skalowaniu przeliczone wartości). Okno
//! zmaksymalizowane zostawia zapamiętany prostokąt i ustawia flagę, zminimalizowane
//! nie zmienia niczego. Odczyt: przy pierwszej klatce, zanim eframe pokaże okno,
//! `SetWindowPos`, potem ewentualnie maksymalizacja przez eframe. Okno, które po
//! zmianie monitorów nie byłoby widoczne, jest przenoszone na najbliższy monitor
//! ([`fit_rect`]).

use tp_store::WindowGeometry;

/// Prostokąt w pikselach ekranu (lewy, górny, prawy, dolny – prawy i dolny poza).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Ile okna musi być na monitorze, żeby dało się je złapać i przesunąć.
pub const MIN_VISIBLE_WIDTH: i32 = 120;
pub const MIN_VISIBLE_HEIGHT: i32 = 40;

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    fn intersection(&self, o: &Rect) -> (i32, i32) {
        let w = self.right.min(o.right) - self.left.max(o.left);
        let h = self.bottom.min(o.bottom) - self.top.max(o.top);
        (w.max(0), h.max(0))
    }

    fn center(&self) -> (i64, i64) {
        (
            (i64::from(self.left) + i64::from(self.right)) / 2,
            (i64::from(self.top) + i64::from(self.bottom)) / 2,
        )
    }
}

impl From<&WindowGeometry> for Rect {
    fn from(g: &WindowGeometry) -> Self {
        let w = i32::try_from(g.width).unwrap_or(i32::MAX);
        let h = i32::try_from(g.height).unwrap_or(i32::MAX);
        Rect {
            left: g.x,
            top: g.y,
            right: g.x.saturating_add(w),
            bottom: g.y.saturating_add(h),
        }
    }
}

/// Geometria do zapisu w sesji.
pub fn geometry(rect: Rect, maximized: bool) -> WindowGeometry {
    WindowGeometry {
        x: rect.left,
        y: rect.top,
        width: rect.width().max(0) as u32,
        height: rect.height().max(0) as u32,
        maximized,
    }
}

/// Prostokąt okna widoczny na którymś z monitorów (`work` = obszary robocze). Okno,
/// które wystaje tylko trochę, zostaje; okno poza wszystkimi monitorami (np. po
/// odłączeniu projektora) trafia na środek najbliższego monitora, w razie potrzeby
/// pomniejszone do jego rozmiaru. Bez listy monitorów – bez zmian.
pub fn fit_rect(rect: Rect, work: &[Rect]) -> Rect {
    let visible = work.iter().any(|m| {
        let (w, h) = rect.intersection(m);
        w >= MIN_VISIBLE_WIDTH.min(rect.width()) && h >= MIN_VISIBLE_HEIGHT.min(rect.height())
    });
    if visible || work.is_empty() {
        return rect;
    }
    let (cx, cy) = rect.center();
    let target = work
        .iter()
        .min_by_key(|m| {
            let (mx, my) = m.center();
            (mx - cx).pow(2) + (my - cy).pow(2)
        })
        .expect("niepusta lista");
    let w = rect.width().min(target.width());
    let h = rect.height().min(target.height());
    let left = target.left + (target.width() - w) / 2;
    let top = target.top + (target.height() - h) / 2;
    Rect {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos, SWP_NOACTIVATE,
        SWP_NOZORDER,
    };

    use super::{fit_rect, geometry, Rect};
    use tp_store::WindowGeometry;

    fn to_rect(r: &RECT) -> Rect {
        Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }

    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> windows_sys::core::BOOL {
        // SAFETY: `data` to wskaźnik na Vec z `monitors()`, ważny na czas wyliczania.
        let out = unsafe { &mut *(data as *mut Vec<Rect>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: uchwyt monitora z wyliczania, struktura z poprawnym `cbSize`.
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            out.push(to_rect(&info.rcWork));
        }
        1
    }

    /// Obszary robocze wszystkich monitorów.
    pub fn monitors() -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        // SAFETY: wywołanie zwrotne dostaje wskaźnik na `out`, które żyje dłużej niż wywołanie.
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(collect),
                &mut out as *mut Vec<Rect> as LPARAM,
            );
        }
        out
    }

    /// Bieżąca geometria okna; `previous` = ostatni zapis (prostokąt okna
    /// zmaksymalizowanego). `None`, gdy okno jest ukryte, zminimalizowane albo
    /// zmaksymalizowane bez wcześniejszego zapisu, albo API zawiedzie.
    pub fn read(hwnd: isize, previous: Option<WindowGeometry>) -> Option<WindowGeometry> {
        let hwnd = hwnd as HWND;
        // SAFETY: uchwyt okna tego procesu (albo nieważny – wtedy FALSE).
        unsafe {
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return None;
            }
            if IsZoomed(hwnd) != 0 {
                return previous.map(|g| WindowGeometry {
                    maximized: true,
                    ..g
                });
            }
            let mut r = RECT::default();
            (GetWindowRect(hwnd, &mut r) != 0).then(|| geometry(to_rect(&r), false))
        }
    }

    /// Ustawia zapamiętany rozmiar i położenie (dopasowane do monitorów). Zwraca, czy
    /// okno trzeba jeszcze zmaksymalizować (robi to eframe, `ViewportCommand::Maximized`,
    /// żeby po przywróceniu wróciło do zapamiętanego rozmiaru).
    pub fn apply(hwnd: isize, g: &WindowGeometry) -> bool {
        let hwnd = hwnd as HWND;
        let rect = fit_rect(Rect::from(g), &monitors());
        let set = || {
            // SAFETY: uchwyt okna tego procesu.
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    rect.left,
                    rect.top,
                    rect.width(),
                    rect.height(),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                ) != 0
            }
        };
        // Dwa razy: przeniesienie na monitor o innym skalowaniu zmienia rozmiar okna
        // (WM_DPICHANGED, obsłużone od razu); drugie wywołanie – już bez zmiany skalowania –
        // ustawia dokładnie zapamiętany rozmiar.
        let ok = set() && set();
        ok && g.maximized
    }
}

#[cfg(windows)]
pub use win::{apply, monitors, read};

#[cfg(not(windows))]
pub fn monitors() -> Vec<Rect> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn read(_: isize, _: Option<WindowGeometry>) -> Option<WindowGeometry> {
    None
}

#[cfg(not(windows))]
pub fn apply(_: isize, _: &WindowGeometry) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, w: i32, h: i32) -> Rect {
        Rect {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }

    const MAIN: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    const PROJECTOR: Rect = Rect {
        left: 1920,
        top: 0,
        right: 3200,
        bottom: 760,
    };

    #[test]
    fn okno_na_monitorze_bez_zmian() {
        let w = r(100, 100, 1100, 700);
        assert_eq!(fit_rect(w, &[MAIN]), w);
        // Wystaje za lewą krawędź, ale tytuł widać.
        let w = r(-500, 50, 1100, 700);
        assert_eq!(fit_rect(w, &[MAIN]), w);
        // Na drugim monitorze.
        let w = r(2000, 10, 1000, 600);
        assert_eq!(fit_rect(w, &[MAIN, PROJECTOR]), w);
    }

    #[test]
    fn okno_po_odlaczeniu_projektora_wraca_na_ekran() {
        // Okno na projektorze, projektor odłączony.
        let w = r(2000, 10, 1000, 600);
        let fitted = fit_rect(w, &[MAIN]);
        assert_eq!((fitted.width(), fitted.height()), (1000, 600));
        assert!(fitted.left >= 0 && fitted.right <= MAIN.right);
        assert!(fitted.top >= 0 && fitted.bottom <= MAIN.bottom);
        // Za duże okno – pomniejszone do monitora.
        let big = fit_rect(r(5000, 5000, 4000, 3000), &[MAIN]);
        assert_eq!(big, MAIN);
        // Tylko 10 px na ekranie – za mało, żeby je złapać.
        let edge = fit_rect(r(1910, 100, 800, 600), &[MAIN]);
        assert!(edge.right <= MAIN.right);
        // Bez monitorów (API zawiodło) – bez zmian.
        assert_eq!(fit_rect(w, &[]), w);
    }

    #[test]
    fn geometria_w_obie_strony() {
        let g = geometry(r(-8, 40, 1280, 800), true);
        assert_eq!(
            (g.x, g.y, g.width, g.height, g.maximized),
            (-8, 40, 1280, 800, true)
        );
        assert_eq!(Rect::from(&g), r(-8, 40, 1280, 800));
    }

    /// Prawdziwe okno (ukryte): zapis poza ekranem → po zastosowaniu okno jest na monitorze.
    #[cfg(windows)]
    #[test]
    fn okno_poza_ekranem_przeniesione_na_monitor() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, ShowWindow, SW_SHOWNOACTIVATE, WS_OVERLAPPEDWINDOW,
        };
        let monitors = monitors();
        assert!(!monitors.is_empty());
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: klasa systemowa, bez rodzica; okno niszczone na końcu testu.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let far = WindowGeometry {
            x: 100_000,
            y: 100_000,
            width: 640,
            height: 480,
            maximized: false,
        };
        assert!(!apply(hwnd as isize, &far), "bez maksymalizacji");
        assert_eq!(
            read(hwnd as isize, None),
            None,
            "ukryte okno nie jest zapisywane"
        );
        // SAFETY: okno utworzone wyżej.
        unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        let g = read(hwnd as isize, None).expect("geometria");
        assert_eq!((g.width, g.height), (640, 480));
        let rect = Rect::from(&g);
        assert!(
            monitors.iter().any(|m| fit_rect(rect, &[*m]) == rect),
            "{g:?} poza monitorami {monitors:?}"
        );
        // SAFETY: okno utworzone wyżej.
        unsafe { DestroyWindow(hwnd) };
    }
}
