//! Klient HTTP na systemowym WinHTTP (synchronicznie, w wątku aktualizacji).
//!
//! Dlaczego WinHTTP, a nie `ureq` + `rustls` z PLAN.md §3.1: TLS i certyfikaty główne
//! aktualizuje Windows, działa systemowe proxy (WPAD/PAC – częste w szkołach) i inspekcja
//! TLS z certyfikatem firmowym, zero nowych zależności z kryptografią i ok. 1,5 MB mniej
//! w programie. Autentyczność aktualizacji i tak nie zależy od transportu (SHA-256
//! + podpis Authenticode).
//!
//! Zasady: tylko TLS 1.2+, przekierowania automatyczne, ale nigdy z HTTPS na HTTP (i adres
//! końcowy sprawdzany ponownie), najwyżej 5 przekierowań, bez ciasteczek, limity czasu
//! z [`Request`] (całość i przerwa bez danych), `Content-Length` > limit = odmowa przed
//! pobraniem.

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;

use crate::error::{HttpError, UpdateError};
use crate::http::{check_url, HttpClient, Request, Sink};

const MAX_REDIRECTS: u32 = 5;
const BUFFER: usize = 64 * 1024;

struct Handle(*mut c_void);

// SAFETY: uchwyty WinHTTP w trybie synchronicznym można używać z dowolnego wątku; sesja
// jest współdzielona tylko do tworzenia połączeń (WinHTTP jest do tego przystosowany).
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: uchwyt z WinHttpOpen/Connect/OpenRequest, zamykany raz.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// Klient WinHTTP (systemowe proxy, TLS Windows).
pub struct WinHttpClient {
    session: Handle,
    allow_insecure_loopback: bool,
}

impl WinHttpClient {
    /// Klient produkcyjny: tylko HTTPS.
    pub fn new(user_agent: &str) -> io::Result<Self> {
        Self::open(user_agent, false)
    }

    /// Tylko testy: dodatkowo `http://` do 127.0.0.1/localhost (lokalny serwer).
    pub fn with_insecure_loopback(user_agent: &str) -> io::Result<Self> {
        Self::open(user_agent, true)
    }

    fn open(user_agent: &str, allow_insecure_loopback: bool) -> io::Result<Self> {
        let ua = wide(user_agent);
        // SAFETY: zakończony zerem UTF-16, brak jawnego proxy.
        let mut h = unsafe {
            WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        };
        if h.is_null() {
            // SAFETY: jak wyżej; starsze systemy bez trybu automatycznego.
            h = unsafe {
                WinHttpOpen(
                    ua.as_ptr(),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    null(),
                    null(),
                    0,
                )
            };
        }
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let session = Handle(h);
        // TLS 1.3 nie wszędzie jest dostępny – wtedy sam TLS 1.2.
        if !set_u32(
            &session,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
        ) && !set_u32(
            &session,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
        ) {
            return Err(io::Error::last_os_error());
        }
        if !set_u32(
            &session,
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
        ) {
            return Err(io::Error::last_os_error());
        }
        set_u32(
            &session,
            WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS,
            MAX_REDIRECTS,
        );
        Ok(WinHttpClient {
            session,
            allow_insecure_loopback,
        })
    }
}

impl HttpClient for WinHttpClient {
    fn get(&self, req: &Request<'_>, sink: &mut Sink<'_>) -> Result<(), UpdateError> {
        check_url(req.url, self.allow_insecure_loopback)?;
        let parts = crack(req.url)?;
        let host = wide(&parts.host);
        // SAFETY: sesja żyje dłużej niż połączenie; nazwa hosta zakończona zerem.
        let connect =
            Handle(unsafe { WinHttpConnect(self.session.0, host.as_ptr(), parts.port, 0) });
        if connect.0.is_null() {
            return Err(last_error().into());
        }
        let verb = wide("GET");
        let object = wide(&parts.path);
        let flags = if parts.secure { WINHTTP_FLAG_SECURE } else { 0 };
        // SAFETY: wszystkie napisy zakończone zerem; `null` = HTTP/1.1, bez referera,
        // domyślne typy treści.
        let request = Handle(unsafe {
            WinHttpOpenRequest(
                connect.0,
                verb.as_ptr(),
                object.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            )
        });
        if request.0.is_null() {
            return Err(last_error().into());
        }
        set_timeouts(&request, req, true)?;
        set_u32(
            &request,
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES,
        );

        let mut header_text = String::new();
        for (k, v) in req.headers {
            if k.contains(['\r', '\n', ':']) || v.contains(['\r', '\n']) {
                return Err(HttpError::InvalidUrl(format!("nagłówek {k}")).into());
            }
            header_text.push_str(&format!("{k}: {v}\r\n"));
        }
        let headers: Vec<u16> = header_text.encode_utf16().collect();
        let (hptr, hlen) = if headers.is_empty() {
            (null(), 0)
        } else {
            (headers.as_ptr(), headers.len() as u32)
        };
        // SAFETY: nagłówki o podanej długości (znaki UTF-16), bez treści zapytania.
        if unsafe { WinHttpSendRequest(request.0, hptr, hlen, null(), 0, 0, 0) } == 0 {
            return Err(last_error().into());
        }
        // SAFETY: zapytanie wysłane powyżej.
        if unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
            return Err(last_error().into());
        }
        // Adres końcowy po przekierowaniach też musi spełniać regułę.
        if let Some(final_url) = query_url(&request) {
            check_url(&final_url, self.allow_insecure_loopback)?;
        }
        let status = query_number(&request, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        if !(200..300).contains(&status) {
            let remaining = query_custom(&request, "X-RateLimit-Remaining");
            let rate_limited =
                status == 429 || (status == 403 && remaining.as_deref() == Some("0"));
            return Err(HttpError::Status {
                code: status.min(u16::MAX as u64) as u16,
                rate_limited,
            }
            .into());
        }
        if let Some(len) = query_number(&request, WINHTTP_QUERY_CONTENT_LENGTH) {
            if len > req.max_bytes {
                return Err(HttpError::TooLarge {
                    limit: req.max_bytes,
                }
                .into());
            }
        }
        let mut buf = vec![0u8; BUFFER];
        let mut total = 0u64;
        loop {
            if (req.cancelled)() {
                return Err(UpdateError::Cancelled);
            }
            set_timeouts(&request, req, false)?;
            let mut read = 0u32;
            // SAFETY: bufor o podanej długości, uchwyt zapytania z odebraną odpowiedzią.
            let ok = unsafe {
                WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut read,
                )
            };
            if ok == 0 {
                return Err(last_error().into());
            }
            if read == 0 {
                return Ok(());
            }
            let chunk = &buf[..(read as usize).min(buf.len())];
            total += chunk.len() as u64;
            if total > req.max_bytes {
                return Err(HttpError::TooLarge {
                    limit: req.max_bytes,
                }
                .into());
            }
            sink(chunk)?;
        }
    }
}

struct Parts {
    host: String,
    port: u16,
    path: String,
    secure: bool,
}

fn crack(url: &str) -> Result<Parts, HttpError> {
    let w: Vec<u16> = url.encode_utf16().collect();
    let mut uc = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwSchemeLength: u32::MAX,
        dwHostNameLength: u32::MAX,
        dwUserNameLength: u32::MAX,
        dwPasswordLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        ..Default::default()
    };
    // SAFETY: bufor o podanej długości; wskaźniki w `uc` wskazują do `w`, który żyje
    // do końca funkcji.
    if unsafe { WinHttpCrackUrl(w.as_ptr(), w.len() as u32, 0, &mut uc) } == 0 {
        return Err(HttpError::InvalidUrl(url.into()));
    }
    // SAFETY: wskaźnik i długość z WinHttpCrackUrl, wewnątrz `w`.
    let part = |p: *mut u16, len: u32| -> String {
        if p.is_null() || len == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len as usize) })
        }
    };
    if uc.dwUserNameLength > 0 || uc.dwPasswordLength > 0 {
        return Err(HttpError::InvalidUrl(url.into()));
    }
    let host = part(uc.lpszHostName, uc.dwHostNameLength);
    if host.is_empty() {
        return Err(HttpError::InvalidUrl(url.into()));
    }
    let mut path = part(uc.lpszUrlPath, uc.dwUrlPathLength);
    path.push_str(&part(uc.lpszExtraInfo, uc.dwExtraInfoLength));
    if path.is_empty() {
        path.push('/');
    }
    Ok(Parts {
        host,
        port: uc.nPort,
        path,
        secure: uc.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS,
    })
}

/// Limity czasu z pozostałego czasu zapytania (`initial` – przed wysłaniem).
fn set_timeouts(request: &Handle, req: &Request<'_>, initial: bool) -> Result<(), UpdateError> {
    let left = req.deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(HttpError::Timeout.into());
    }
    let ms = |d: Duration| d.as_millis().clamp(1, i32::MAX as u128) as i32;
    let total = ms(left);
    let stall = ms(left.min(req.stall_timeout));
    // SAFETY: uchwyt zapytania, same liczby.
    let ok = unsafe {
        if initial {
            WinHttpSetTimeouts(request.0, total, total, total, stall)
        } else {
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_RECEIVE_TIMEOUT,
                (&stall as *const i32).cast(),
                4,
            )
        }
    };
    if ok == 0 {
        return Err(last_error().into());
    }
    Ok(())
}

fn set_u32(h: &Handle, option: u32, value: u32) -> bool {
    // SAFETY: opcja liczbowa, bufor 4 bajty.
    unsafe { WinHttpSetOption(h.0, option, (&value as *const u32).cast(), 4) != 0 }
}

/// Nagłówek liczbowy (kod statusu, `Content-Length`) – odczytany jako tekst, bo
/// `WINHTTP_QUERY_FLAG_NUMBER64` nie działa dla wszystkich nagłówków.
fn query_number(request: &Handle, info: u32) -> Option<u64> {
    let text = query_header(request, info, None)?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn query_custom(request: &Handle, name: &str) -> Option<String> {
    query_header(request, WINHTTP_QUERY_CUSTOM, Some(name))
}

fn query_header(request: &Handle, info: u32, name: Option<&str>) -> Option<String> {
    let name = name.map(wide);
    let name_ptr = name.as_ref().map_or(null(), |n| n.as_ptr());
    let mut buf = vec![0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: bufor o długości `len` bajtów; nazwa (gdy jest) zakończona zerem.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            info,
            name_ptr,
            buf.as_mut_ptr().cast(),
            &mut len,
            null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    let n = (len as usize / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]).trim().to_string())
}

fn query_url(request: &Handle) -> Option<String> {
    let mut len = 0u32;
    // SAFETY: pierwsze wywołanie tylko podaje potrzebny rozmiar (w bajtach).
    unsafe {
        WinHttpQueryOption(request.0, WINHTTP_OPTION_URL, null_mut(), &mut len);
    }
    if len == 0 || len > 64 * 1024 {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2) + 1];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: bufor o długości `size` bajtów.
    let ok = unsafe {
        WinHttpQueryOption(
            request.0,
            WINHTTP_OPTION_URL,
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if ok == 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..(size as usize / 2).min(buf.len())]);
    Some(s.trim_end_matches('\0').to_string())
}

fn last_error() -> HttpError {
    // SAFETY: odczyt kodu błędu bieżącego wątku.
    map_error(unsafe { GetLastError() })
}

fn map_error(code: u32) -> HttpError {
    match code {
        ERROR_WINHTTP_TIMEOUT => HttpError::Timeout,
        ERROR_WINHTTP_OPERATION_CANCELLED => HttpError::Cancelled,
        ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_FAILURE_PROXY
        | ERROR_WINHTTP_SECURE_CHANNEL_ERROR
        | ERROR_WINHTTP_SECURE_INVALID_CA
        | ERROR_WINHTTP_SECURE_INVALID_CERT
        | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_SECURE_CERT_REVOKED
        | ERROR_WINHTTP_SECURE_CERT_REV_FAILED
        | ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE => HttpError::Tls(code),
        ERROR_WINHTTP_REDIRECT_FAILED => HttpError::InsecureUrl("redirect".into()),
        other => HttpError::Network(other),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rozbior_adresu() {
        let p = crack("https://api.github.com/repos/a/b/releases/latest?x=1").unwrap();
        assert_eq!(p.host, "api.github.com");
        assert_eq!(p.port, 443);
        assert_eq!(p.path, "/repos/a/b/releases/latest?x=1");
        assert!(p.secure);
        let p = crack("http://127.0.0.1:8080").unwrap();
        assert_eq!(
            (p.host.as_str(), p.port, p.path.as_str(), p.secure),
            ("127.0.0.1", 8080, "/", false)
        );
        assert!(crack("https://u:p@github.com/").is_err());
        assert!(crack("nie adres").is_err());
    }

    #[test]
    fn mapowanie_bledow() {
        assert_eq!(map_error(ERROR_WINHTTP_TIMEOUT), HttpError::Timeout);
        assert_eq!(
            map_error(ERROR_WINHTTP_SECURE_INVALID_CA),
            HttpError::Tls(ERROR_WINHTTP_SECURE_INVALID_CA)
        );
        assert_eq!(map_error(12007), HttpError::Network(12007));
    }

    #[test]
    fn http_poza_petla_zwrotna_odrzucone_bez_polaczenia() {
        let c = WinHttpClient::with_insecure_loopback("TeacherPlay-Test").unwrap();
        let never = || false;
        let req = Request {
            url: "http://example.com/x",
            headers: &[],
            max_bytes: 10,
            deadline: Instant::now() + Duration::from_secs(5),
            stall_timeout: Duration::from_secs(1),
            cancelled: &never,
        };
        let r = c.get(&req, &mut |_| Ok(()));
        assert!(matches!(
            r,
            Err(UpdateError::Http(HttpError::InsecureUrl(_)))
        ));
    }
}
