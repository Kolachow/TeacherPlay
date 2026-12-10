//! Warstwa HTTP: interfejs klienta (prawdziwy – [`crate::winhttp`], w testach atrapa),
//! reguła „tylko HTTPS” i pobieranie z limitem rozmiaru, czasu i przerwaniem.

use std::time::{Duration, Instant};

use crate::error::{HttpError, UpdateError};

/// Jedno zapytanie GET.
pub struct Request<'a> {
    pub url: &'a str,
    /// Dodatkowe nagłówki (np. `Accept`).
    pub headers: &'a [(&'a str, &'a str)],
    /// Najwięcej bajtów treści (więcej = [`HttpError::TooLarge`]).
    pub max_bytes: u64,
    /// Koniec czasu na całe zapytanie.
    pub deadline: Instant,
    /// Najdłuższa przerwa bez danych.
    pub stall_timeout: Duration,
    /// Przerwanie (sprawdzane między porcjami danych).
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
}

/// Odbiorca kolejnych porcji treści (błąd przerywa pobieranie).
pub type Sink<'a> = dyn FnMut(&[u8]) -> Result<(), UpdateError> + 'a;

/// Klient HTTP. Dla odpowiedzi 2xx przekazuje treść do `sink`; inny status =
/// [`HttpError::Status`]. Przekierowania wykonuje sam, ale tylko na `https://`.
pub trait HttpClient: Send + Sync {
    fn get(&self, req: &Request<'_>, sink: &mut Sink<'_>) -> Result<(), UpdateError>;
}

/// Reguła adresów: tylko `https://`; `http://` wyłącznie do 127.0.0.1/localhost/[::1]
/// i tylko gdy `allow_insecure_loopback` (testy). Bez danych logowania w adresie.
pub fn check_url(url: &str, allow_insecure_loopback: bool) -> Result<(), HttpError> {
    if url.is_empty()
        || url.len() > 2048
        || url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(HttpError::InvalidUrl(url.into()));
    }
    let lower = url.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("https://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("http://") {
        let host_port = rest.split('/').next().unwrap_or("");
        let host = match host_port.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or(""),
            None => host_port.split(':').next().unwrap_or(""),
        };
        let loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
        if !(allow_insecure_loopback && loopback) {
            return Err(HttpError::InsecureUrl(url.into()));
        }
        rest
    } else {
        return Err(HttpError::InsecureUrl(url.into()));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(HttpError::InvalidUrl(url.into()));
    }
    Ok(())
}

/// GET z pilnowaniem reguły adresu, limitu bajtów, czasu i przerwania – niezależnie od
/// tego, czy klient sam je sprawdza (atrapy w testach nie muszą).
pub fn fetch(
    client: &dyn HttpClient,
    req: &Request<'_>,
    allow_insecure_loopback: bool,
    sink: &mut Sink<'_>,
) -> Result<u64, UpdateError> {
    check_url(req.url, allow_insecure_loopback)?;
    if (req.cancelled)() {
        return Err(UpdateError::Cancelled);
    }
    if Instant::now() >= req.deadline {
        return Err(HttpError::Timeout.into());
    }
    let mut total = 0u64;
    let mut guarded = |chunk: &[u8]| -> Result<(), UpdateError> {
        if (req.cancelled)() {
            return Err(UpdateError::Cancelled);
        }
        if Instant::now() >= req.deadline {
            return Err(HttpError::Timeout.into());
        }
        total = total.saturating_add(chunk.len() as u64);
        if total > req.max_bytes {
            return Err(HttpError::TooLarge {
                limit: req.max_bytes,
            }
            .into());
        }
        sink(chunk)
    };
    client.get(req, &mut guarded)?;
    Ok(total)
}

/// Pobranie całej (małej) odpowiedzi do pamięci.
pub fn fetch_bytes(
    client: &dyn HttpClient,
    req: &Request<'_>,
    allow_insecure_loopback: bool,
) -> Result<Vec<u8>, UpdateError> {
    let mut out = Vec::new();
    fetch(client, req, allow_insecure_loopback, &mut |c| {
        out.extend_from_slice(c);
        Ok(())
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tylko_https() {
        for ok in [
            "https://api.github.com/repos/Kolachow/TeacherPlay/releases/latest",
            "HTTPS://github.com/x",
            "https://release-assets.githubusercontent.com/a?b=c",
        ] {
            assert_eq!(check_url(ok, false), Ok(()), "{ok}");
        }
        for bad in [
            "http://api.github.com/x",
            "ftp://github.com/x",
            "file:///C:/x",
            "github.com/x",
            "http://127.0.0.1:8080/x",
            "//github.com/x",
        ] {
            assert!(
                matches!(check_url(bad, false), Err(HttpError::InsecureUrl(_))),
                "{bad}"
            );
        }
        for bad in [
            "https://user:pass@github.com/x",
            "https:///x",
            "https://github.com/a b",
            "https://github.com/\r\nX: y",
            "https://github.com\\x",
            "",
        ] {
            assert!(
                matches!(check_url(bad, false), Err(HttpError::InvalidUrl(_))),
                "{bad:?}"
            );
        }
        // Testy: lokalny serwer bez TLS, ale tylko pętla zwrotna.
        assert_eq!(check_url("http://127.0.0.1:8080/x", true), Ok(()));
        assert_eq!(check_url("http://localhost:1/x", true), Ok(()));
        assert_eq!(check_url("http://[::1]:1/x", true), Ok(()));
        assert!(check_url("http://127.0.0.2/x", true).is_err());
        assert!(check_url("http://example.com/x", true).is_err());
        assert!(check_url("http://127.0.0.1.evil.com/x", true).is_err());
    }

    struct Chunks(Vec<Vec<u8>>);
    impl HttpClient for Chunks {
        fn get(&self, _: &Request<'_>, sink: &mut Sink<'_>) -> Result<(), UpdateError> {
            for c in &self.0 {
                sink(c)?;
            }
            Ok(())
        }
    }

    fn req<'a>(max: u64, cancelled: &'a (dyn Fn() -> bool + Sync)) -> Request<'a> {
        Request {
            url: "https://example.org/x",
            headers: &[],
            max_bytes: max,
            deadline: Instant::now() + Duration::from_secs(10),
            stall_timeout: Duration::from_secs(1),
            cancelled,
        }
    }

    #[test]
    fn limit_bajtow_i_przerwanie() {
        let c = Chunks(vec![vec![1; 10], vec![2; 10]]);
        let never = || false;
        assert_eq!(fetch_bytes(&c, &req(20, &never), false).unwrap().len(), 20);
        assert!(matches!(
            fetch_bytes(&c, &req(19, &never), false),
            Err(UpdateError::Http(HttpError::TooLarge { limit: 19 }))
        ));
        let always = || true;
        assert!(matches!(
            fetch_bytes(&c, &req(100, &always), false),
            Err(UpdateError::Cancelled)
        ));
        let mut r = req(100, &never);
        r.deadline = Instant::now();
        assert!(matches!(
            fetch_bytes(&c, &r, false),
            Err(UpdateError::Http(HttpError::Timeout))
        ));
    }
}
