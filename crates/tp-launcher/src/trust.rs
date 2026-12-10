//! Podpis Authenticode (`WinVerifyTrust`): wspólna weryfikacja dla launchera (tryb „dla
//! wszystkich”) i tp-update (PLAN.md §3.1, §4.2).
//!
//! [`inspect_handle`] sprawdza osadzony podpis pliku przez otwarty uchwyt. Uchwyt z
//! [`open_locked`] blokuje zapis, zmianę nazwy i usunięcie pliku (a Windows nie pozwala
//! wtedy zmienić nazwy żadnego katalogu nadrzędnego), więc sprawdzony plik jest tym samym
//! plikiem, który zostanie uruchomiony albo zainstalowany, dopóki uchwyt jest otwarty.
//!
//! Wynik ([`SignatureReport`]) to stan podpisu i certyfikat podpisującego (pierwszy
//! w łańcuchu). Porównanie wydawców:
//! - [`PublisherRequirement`] – reguła launchera: program uruchamiany w trybie „dla
//!   wszystkich” musi być podpisany przez tego samego wydawcę co launcher (ten sam
//!   podmiot certyfikatu i ta sama organizacja wystawcy przy zaufanym łańcuchu albo
//!   identyczny certyfikat, gdy łańcucha
//!   nie da się zbudować offline). Niepodpisany launcher (build deweloperski) = bez wymogu.
//! - tp-update stosuje regułę ostrzejszą (zawsze zaufany łańcuch, sprawdzanie odwołań).
//!
//! Katalogowych podpisów Windows (`.cat`) nie uwzględniamy – liczy się tylko podpis
//! osadzony w pliku.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::Path;

/// Kody HRESULT zwracane przez `WinVerifyTrust`, które rozróżniamy.
pub mod codes {
    pub const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B_0001_u32 as i32;
    pub const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B_0003_u32 as i32;
    pub const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32 as i32;
    pub const CERT_E_EXPIRED: i32 = 0x800B_0101_u32 as i32;
    pub const CERT_E_UNTRUSTEDROOT: i32 = 0x800B_0109_u32 as i32;
    pub const CERT_E_CHAINING: i32 = 0x800B_010A_u32 as i32;
    pub const CERT_E_REVOKED: i32 = 0x800B_010C_u32 as i32;
    pub const CERT_E_REVOCATION_FAILURE: i32 = 0x800B_010E_u32 as i32;
    pub const TRUST_E_EXPLICIT_DISTRUST: i32 = 0x800B_0111_u32 as i32;
    pub const TRUST_E_BAD_DIGEST: i32 = 0x8009_6010_u32 as i32;
    pub const CRYPT_E_REVOKED: i32 = 0x8009_2010_u32 as i32;
    pub const CRYPT_E_NO_REVOCATION_CHECK: i32 = 0x8009_2012_u32 as i32;
    pub const CRYPT_E_REVOCATION_OFFLINE: i32 = 0x8009_2013_u32 as i32;
}

/// Certyfikat podpisującego (liść łańcucha).
#[derive(Clone, PartialEq, Eq)]
pub struct Signer {
    /// Podmiot w zapisie X.500, np. `CN=…, O=…, C=PL`.
    pub subject: String,
    /// Wystawca certyfikatu (DN); porównywana jest jego organizacja
    /// ([`Signer::issuer_organization`]).
    pub issuer: String,
    /// Certyfikat w DER (porównanie „ten sam certyfikat”).
    pub certificate: Vec<u8>,
}

impl Signer {
    /// Organizacja wystawcy (atrybut `O=` z DN wystawcy, np. „Asseco Data Systems S.A.”
    /// dla Certum); gdy DN wystawcy nie ma `O=` – cały DN wystawcy.
    pub fn issuer_organization(&self) -> String {
        let orgs = dn_attribute(&self.issuer, "O");
        if orgs.is_empty() {
            self.issuer.clone()
        } else {
            orgs.join(" + ")
        }
    }

    /// Ten sam wydawca (D2, docs/review-faza7.md): identyczny podmiot (Subject DN) **i** ta
    /// sama organizacja wystawcy. Odnowiony certyfikat z tego samego urzędu (także z nowego
    /// certyfikatu pośredniego tej samej organizacji) przechodzi; certyfikat z identycznym
    /// DN wystawiony przez inny zaufany urząd – nie (imię i nazwisko nie są unikalne).
    pub fn same_publisher(&self, other: &Signer) -> bool {
        self.subject == other.subject && self.issuer_organization() == other.issuer_organization()
    }

    /// Opis do komunikatów: podmiot i organizacja wystawcy.
    pub fn publisher_label(&self) -> String {
        format!("{} / {}", self.subject, self.issuer_organization())
    }
}

/// Wartości atrybutu `key` (bez wielkości liter) z DN w zapisie X.500
/// (`CN=…, O="A, B", C=PL`; separatory `,` `;` `+` poza cudzysłowem, `""` = `"`).
pub fn dn_attribute(dn: &str, key: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = dn.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' | ';' | '+' if !quoted => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    parts.push(cur);
    parts
        .iter()
        .filter_map(|p| p.split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().to_string())
        .collect()
}

impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signer")
            .field("subject", &self.subject)
            .field("issuer", &self.issuer)
            .field("certificate_len", &self.certificate.len())
            .finish()
    }
}

/// Stan osadzonego podpisu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustStatus {
    /// Podpis poprawny, łańcuch do zaufanego certyfikatu głównego (polityka Authenticode).
    Trusted,
    /// Plik nienaruszony i poprawnie podpisany, ale łańcucha nie da się uznać za zaufany na
    /// tym komputerze (brak certyfikatu głównego offline, wygasły certyfikat bez znacznika
    /// czasu). Kod HRESULT.
    UntrustedChain(i32),
    /// Podpis jest, ale nieprawidłowy: zmieniona treść, odwołany albo wprost niezaufany
    /// certyfikat itd. Kod HRESULT.
    Invalid(i32),
    /// Brak osadzonego podpisu (albo plik nie jest programem).
    NotSigned,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureReport {
    pub status: TrustStatus,
    pub signer: Option<Signer>,
}

/// Sprawdzanie odwołań certyfikatów.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Revocation {
    /// Bez sieci (tylko pamięć podręczna Windows) – launcher, start bez opóźnień offline.
    Offline,
    /// Odwołanie sprawdzane w sieci; „odwołany” = odrzucenie, „nie da się sprawdzić”
    /// (brak sieci, filtr w szkole) = wynik bez sprawdzania odwołań. Dla tp-update.
    BestEffort,
}

/// Dlaczego podpis nie spełnia wymogu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustError {
    NotSigned,
    /// Nieprawidłowy podpis (HRESULT).
    Invalid(i32),
    /// Łańcuch niezaufany (HRESULT).
    Untrusted(i32),
    /// Brak danych podpisującego mimo podpisu.
    NoSigner,
    PublisherMismatch {
        expected: String,
        found: String,
    },
    /// Launcher ma podpis, którego nie da się sprawdzić – nic nie jest uruchamiane.
    LauncherUnverifiable(String),
}

impl fmt::Display for TrustError {
    // Bez słów w konkretnym języku – tekst trafia też do okna błędu launchera.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrustError::NotSigned => {
                write!(f, "Authenticode: 0x{:08X}", codes::TRUST_E_NOSIGNATURE)
            }
            TrustError::Invalid(hr) | TrustError::Untrusted(hr) => {
                write!(f, "Authenticode: 0x{:08X}", *hr as u32)
            }
            TrustError::NoSigner => write!(f, "Authenticode: signer?"),
            TrustError::PublisherMismatch { expected, found } => {
                write!(f, "Authenticode: publisher {found:?} != {expected:?}")
            }
            TrustError::LauncherUnverifiable(d) => write!(f, "Authenticode (launcher): {d}"),
        }
    }
}

impl std::error::Error for TrustError {}

/// Otwiera plik do odczytu, zabraniając innym zapisu, zmiany nazwy i usunięcia, dopóki
/// uchwyt jest otwarty (uruchomienie programu i odczyt przez Windows nadal działają).
pub fn open_locked(path: &Path) -> io::Result<File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    opts.open(path)
}

/// Sprawdza osadzony podpis pliku (otwiera go przez [`open_locked`]).
pub fn inspect_file(path: &Path, revocation: Revocation) -> io::Result<SignatureReport> {
    let file = open_locked(path)?;
    inspect_handle(&file, path, revocation)
}

/// Sprawdza osadzony podpis pliku otwartego jako `file` (`path` – ta sama ścieżka, dla
/// Windows tylko pomocniczo). Błąd tylko przy problemie z samym wywołaniem.
pub fn inspect_handle(
    file: &File,
    path: &Path,
    revocation: Revocation,
) -> io::Result<SignatureReport> {
    let first = imp::verify(file, path, revocation)?;
    let outcome = if revocation == Revocation::BestEffort && revocation_unknown(first.hr) {
        imp::verify(file, path, Revocation::Offline)?
    } else {
        first
    };
    Ok(SignatureReport {
        status: classify(outcome.hr, outcome.integrity_ok),
        signer: outcome.signer,
    })
}

fn revocation_unknown(hr: i32) -> bool {
    matches!(
        hr,
        codes::CERT_E_REVOCATION_FAILURE
            | codes::CRYPT_E_NO_REVOCATION_CHECK
            | codes::CRYPT_E_REVOCATION_OFFLINE
    )
}

/// Wynik `WinVerifyTrust` → stan. `integrity_ok`: skrót pliku i podpis sprawdzone bez
/// błędu (kroki dostawcy obiektu i podpisu), więc błąd dotyczy tylko łańcucha.
fn classify(hr: i32, integrity_ok: bool) -> TrustStatus {
    match hr {
        0 => TrustStatus::Trusted,
        codes::TRUST_E_NOSIGNATURE
        | codes::TRUST_E_SUBJECT_FORM_UNKNOWN
        | codes::TRUST_E_PROVIDER_UNKNOWN => TrustStatus::NotSigned,
        codes::CERT_E_UNTRUSTEDROOT | codes::CERT_E_CHAINING | codes::CERT_E_EXPIRED
            if integrity_ok =>
        {
            TrustStatus::UntrustedChain(hr)
        }
        _ => TrustStatus::Invalid(hr),
    }
}

/// Wymóg podpisu programu uruchamianego przez launcher w trybie „dla wszystkich”
/// (`versions\` w `%ProgramData%` jest zapisywalny dla wszystkich użytkowników).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublisherRequirement {
    /// Launcher niepodpisany (build deweloperski) – bez wymogu.
    None,
    /// Program musi być podpisany przez wydawcę launchera.
    SameAs(Signer),
    /// Launcher ma podpis, którego nie da się sprawdzić – żadna wersja nie jest
    /// uruchamiana (bezpieczniej niż uruchomić coś niesprawdzonego).
    Unverifiable(String),
}

impl PublisherRequirement {
    /// Wymóg na podstawie podpisu launchera (`path` – własny plik launchera). Bez sieci.
    pub fn of_launcher(path: &Path) -> Self {
        match inspect_file(path, Revocation::Offline) {
            Ok(report) => Self::from_launcher_report(&report),
            Err(e) => PublisherRequirement::Unverifiable(format!("{:?}", e.kind())),
        }
    }

    pub fn from_launcher_report(report: &SignatureReport) -> Self {
        match (report.status, &report.signer) {
            (TrustStatus::NotSigned, _) => PublisherRequirement::None,
            (TrustStatus::Trusted | TrustStatus::UntrustedChain(_), Some(s)) => {
                PublisherRequirement::SameAs(s.clone())
            }
            (TrustStatus::Trusted | TrustStatus::UntrustedChain(_), None) => {
                PublisherRequirement::Unverifiable("signer?".into())
            }
            (TrustStatus::Invalid(hr), _) => {
                PublisherRequirement::Unverifiable(format!("0x{:08X}", hr as u32))
            }
        }
    }

    /// Czy program o podpisie `report` może zostać uruchomiony.
    ///
    /// Zgodność wydawcy: zaufany łańcuch i ten sam wydawca ([`Signer::same_publisher`]:
    /// podmiot i organizacja urzędu; działa po odnowieniu certyfikatu) albo dokładnie ten sam certyfikat
    /// przy łańcuchu niezaufanym offline (np. brak certyfikatu głównego na komputerze bez
    /// sieci) – takiego podpisu nie da się podrobić bez klucza wydawcy.
    pub fn check(&self, report: &SignatureReport) -> Result<(), TrustError> {
        let expected = match self {
            PublisherRequirement::None => return Ok(()),
            PublisherRequirement::Unverifiable(d) => {
                return Err(TrustError::LauncherUnverifiable(d.clone()))
            }
            PublisherRequirement::SameAs(s) => s,
        };
        let signer = match (report.status, &report.signer) {
            (TrustStatus::NotSigned, _) => return Err(TrustError::NotSigned),
            (TrustStatus::Invalid(hr), _) => return Err(TrustError::Invalid(hr)),
            (_, None) => return Err(TrustError::NoSigner),
            (_, Some(s)) => s,
        };
        let same_cert = signer.certificate == expected.certificate;
        let same_publisher = signer.same_publisher(expected);
        match report.status {
            TrustStatus::Trusted if same_publisher || same_cert => Ok(()),
            TrustStatus::UntrustedChain(_) if same_cert => Ok(()),
            TrustStatus::UntrustedChain(hr) if same_publisher => Err(TrustError::Untrusted(hr)),
            _ => Err(TrustError::PublisherMismatch {
                expected: expected.publisher_label(),
                found: signer.publisher_label(),
            }),
        }
    }
}

struct Outcome {
    hr: i32,
    integrity_ok: bool,
    signer: Option<Signer>,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::Cryptography::{
        CertNameToStrW, CERT_NAME_STR_REVERSE_FLAG, CERT_X500_NAME_STR, CRYPT_INTEGER_BLOB,
        X509_ASN_ENCODING,
    };
    use windows_sys::Win32::Security::WinTrust::{
        WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
        WTHelperProvDataFromStateData, WinVerifyTrust, CRYPT_PROVIDER_DATA,
        TRUSTERROR_STEP_FINAL_OBJPROV, TRUSTERROR_STEP_FINAL_SIGPROV,
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO,
        WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_DISABLE_MD2_MD4,
        WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE,
        WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY,
        WTD_UICONTEXT_EXECUTE, WTD_UI_NONE,
    };

    pub(super) fn verify(file: &File, path: &Path, revocation: Revocation) -> io::Result<Outcome> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut file_info = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: wide.as_ptr(),
            hFile: file.as_raw_handle() as HANDLE,
            pgKnownSubject: null_mut(),
        };
        let mut data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwUIContext: WTD_UICONTEXT_EXECUTE,
            ..Default::default()
        };
        data.Anonymous.pFile = &mut file_info;
        match revocation {
            Revocation::Offline => {
                data.fdwRevocationChecks = WTD_REVOKE_NONE;
                data.dwProvFlags =
                    WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_DISABLE_MD2_MD4;
            }
            Revocation::BestEffort => {
                data.fdwRevocationChecks = WTD_REVOKE_WHOLECHAIN;
                data.dwProvFlags = WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT | WTD_DISABLE_MD2_MD4;
            }
        }
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let no_ui = INVALID_HANDLE_VALUE as HWND;
        // SAFETY: `data`, `file_info`, `wide` i uchwyt pliku żyją do końca funkcji (także
        // przy wywołaniu zamykającym); bez okien (WTD_UI_NONE).
        let hr =
            unsafe { WinVerifyTrust(no_ui, &mut action, (&mut data as *mut WINTRUST_DATA).cast()) };
        // SAFETY: stan z udanego albo nieudanego WTD_STATEACTION_VERIFY; dane dostawcy są
        // ważne do WTD_STATEACTION_CLOSE, wszystkie wskaźniki sprawdzane przed użyciem.
        let (integrity_ok, signer) = unsafe { read_provider(data.hWVTStateData) };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        // SAFETY: zwolnienie stanu z wywołania powyżej, te same struktury.
        unsafe {
            WinVerifyTrust(no_ui, &mut action, (&mut data as *mut WINTRUST_DATA).cast());
        }
        Ok(Outcome {
            hr,
            integrity_ok,
            signer,
        })
    }

    unsafe fn read_provider(state: HANDLE) -> (bool, Option<Signer>) {
        if state.is_null() {
            return (false, None);
        }
        let prov = WTHelperProvDataFromStateData(state);
        if prov.is_null() {
            return (false, None);
        }
        let integrity_ok = steps_ok(&*prov);
        let sgnr = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
        if sgnr.is_null() {
            return (integrity_ok, None);
        }
        let cert = WTHelperGetProvCertFromChain(sgnr, 0);
        if cert.is_null() || (*cert).pCert.is_null() {
            return (integrity_ok, None);
        }
        let ctx = &*(*cert).pCert;
        if ctx.pbCertEncoded.is_null() || ctx.pCertInfo.is_null() || ctx.cbCertEncoded == 0 {
            return (integrity_ok, None);
        }
        let certificate =
            std::slice::from_raw_parts(ctx.pbCertEncoded, ctx.cbCertEncoded as usize).to_vec();
        let info = &*ctx.pCertInfo;
        let signer = Signer {
            subject: name_to_string(&info.Subject),
            issuer: name_to_string(&info.Issuer),
            certificate,
        };
        (integrity_ok, Some(signer))
    }

    /// Skrót pliku (dostawca obiektu) i podpis (dostawca podpisu) bez błędu.
    unsafe fn steps_ok(prov: &CRYPT_PROVIDER_DATA) -> bool {
        let needed = TRUSTERROR_STEP_FINAL_SIGPROV.max(TRUSTERROR_STEP_FINAL_OBJPROV) as usize;
        if prov.padwTrustStepErrors.is_null() || (prov.cdwTrustStepErrors as usize) <= needed {
            return false;
        }
        let steps =
            std::slice::from_raw_parts(prov.padwTrustStepErrors, prov.cdwTrustStepErrors as usize);
        steps[TRUSTERROR_STEP_FINAL_OBJPROV as usize] == 0
            && steps[TRUSTERROR_STEP_FINAL_SIGPROV as usize] == 0
    }

    unsafe fn name_to_string(blob: &CRYPT_INTEGER_BLOB) -> String {
        let flags = CERT_X500_NAME_STR | CERT_NAME_STR_REVERSE_FLAG;
        let n = CertNameToStrW(X509_ASN_ENCODING, blob, flags, null_mut(), 0);
        if n <= 1 {
            return String::new();
        }
        let mut buf = vec![0u16; n as usize];
        let written = CertNameToStrW(X509_ASN_ENCODING, blob, flags, buf.as_mut_ptr(), n);
        let len = (written as usize).saturating_sub(1).min(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub(super) fn verify(_: &File, _: &Path, _: Revocation) -> io::Result<Outcome> {
        Ok(Outcome {
            hr: codes::TRUST_E_NOSIGNATURE,
            integrity_ok: false,
            signer: None,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Pliki systemowe z osadzonym podpisem Microsoft (ten sam wydawca).
    pub(crate) fn signed_system_files() -> Vec<PathBuf> {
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
        .filter(|p| {
            inspect_file(p, Revocation::Offline)
                .map(|r| r.status == TrustStatus::Trusted && r.signer.is_some())
                .unwrap_or(false)
        })
        .collect()
    }

    fn signer(subject: &str, cert: &[u8]) -> Signer {
        Signer {
            subject: subject.into(),
            issuer: "CN=CA".into(),
            certificate: cert.to_vec(),
        }
    }

    fn report(status: TrustStatus, s: Option<Signer>) -> SignatureReport {
        SignatureReport { status, signer: s }
    }

    #[test]
    fn dn_wystawcy() {
        let dn = r#"CN=Certum Code Signing 2021 CA, O=Asseco Data Systems S.A., C=PL"#;
        assert_eq!(dn_attribute(dn, "O"), vec!["Asseco Data Systems S.A."]);
        assert_eq!(dn_attribute(dn, "cn"), vec!["Certum Code Signing 2021 CA"]);
        let quoted = r#"CN=X, O="Firma, ""Y"" sp. z o.o.", C=PL"#;
        assert_eq!(dn_attribute(quoted, "O"), vec![r#"Firma, "Y" sp. z o.o."#]);
        assert!(dn_attribute("CN=Only", "O").is_empty());
        let s = |issuer: &str| Signer {
            subject: "CN=Jan Kowalski".into(),
            issuer: issuer.into(),
            certificate: vec![1],
        };
        assert_eq!(s(dn).issuer_organization(), "Asseco Data Systems S.A.");
        assert_eq!(s("CN=Only").issuer_organization(), "CN=Only");
    }

    #[test]
    fn ten_sam_dn_od_innego_urzedu_to_inny_wydawca() {
        // D2: identyczny Subject DN, ale certyfikat z innego zaufanego urzędu.
        let certum = Signer {
            subject: "CN=Open Source Developer, CN=Jan Kowalski, C=PL".into(),
            issuer: "CN=Certum Code Signing 2021 CA, O=Asseco Data Systems S.A., C=PL".into(),
            certificate: b"cert-1".to_vec(),
        };
        let renewed = Signer {
            issuer: "CN=Certum Code Signing 2025 CA, O=Asseco Data Systems S.A., C=PL".into(),
            certificate: b"cert-2".to_vec(),
            ..certum.clone()
        };
        let other_ca = Signer {
            issuer: "CN=Inny Urzad CA, O=Inny Urzad Ltd, C=US".into(),
            certificate: b"cert-3".to_vec(),
            ..certum.clone()
        };
        let req = PublisherRequirement::SameAs(certum.clone());
        assert_eq!(
            req.check(&report(TrustStatus::Trusted, Some(renewed))),
            Ok(())
        );
        assert!(matches!(
            req.check(&report(TrustStatus::Trusted, Some(other_ca.clone()))),
            Err(TrustError::PublisherMismatch { .. })
        ));
        let untrusted = TrustStatus::UntrustedChain(codes::CERT_E_UNTRUSTEDROOT);
        assert!(matches!(
            req.check(&report(untrusted, Some(other_ca))),
            Err(TrustError::PublisherMismatch { .. })
        ));
        assert!(certum.same_publisher(&certum));
    }

    #[test]
    fn klasyfikacja_kodow() {
        assert_eq!(classify(0, false), TrustStatus::Trusted);
        assert_eq!(
            classify(codes::TRUST_E_NOSIGNATURE, false),
            TrustStatus::NotSigned
        );
        assert_eq!(
            classify(codes::TRUST_E_SUBJECT_FORM_UNKNOWN, false),
            TrustStatus::NotSigned
        );
        // Łańcuch niezaufany liczy się jako „tylko łańcuch” wyłącznie przy nienaruszonym pliku.
        assert_eq!(
            classify(codes::CERT_E_UNTRUSTEDROOT, true),
            TrustStatus::UntrustedChain(codes::CERT_E_UNTRUSTEDROOT)
        );
        assert_eq!(
            classify(codes::CERT_E_UNTRUSTEDROOT, false),
            TrustStatus::Invalid(codes::CERT_E_UNTRUSTEDROOT)
        );
        for hr in [
            codes::TRUST_E_BAD_DIGEST,
            codes::TRUST_E_EXPLICIT_DISTRUST,
            codes::CERT_E_REVOKED,
            codes::CRYPT_E_REVOKED,
        ] {
            assert_eq!(classify(hr, true), TrustStatus::Invalid(hr));
        }
        assert!(revocation_unknown(codes::CRYPT_E_REVOCATION_OFFLINE));
        assert!(!revocation_unknown(codes::CRYPT_E_REVOKED));
    }

    #[test]
    fn wymog_wydawcy_launchera() {
        let me = signer("CN=Autor", b"cert-1");
        let renewed = signer("CN=Autor", b"cert-2");
        let other = signer("CN=Ktos", b"cert-3");
        let req = PublisherRequirement::SameAs(me.clone());

        assert_eq!(
            req.check(&report(TrustStatus::Trusted, Some(me.clone()))),
            Ok(())
        );
        // Odnowiony certyfikat tego samego wydawcy przy zaufanym łańcuchu.
        assert_eq!(
            req.check(&report(TrustStatus::Trusted, Some(renewed.clone()))),
            Ok(())
        );
        // Offline bez certyfikatu głównego: tylko identyczny certyfikat.
        let untrusted = TrustStatus::UntrustedChain(codes::CERT_E_UNTRUSTEDROOT);
        assert_eq!(req.check(&report(untrusted, Some(me.clone()))), Ok(()));
        assert_eq!(
            req.check(&report(untrusted, Some(renewed))),
            Err(TrustError::Untrusted(codes::CERT_E_UNTRUSTEDROOT))
        );
        assert!(matches!(
            req.check(&report(untrusted, Some(other.clone()))),
            Err(TrustError::PublisherMismatch { .. })
        ));
        assert!(matches!(
            req.check(&report(TrustStatus::Trusted, Some(other))),
            Err(TrustError::PublisherMismatch { .. })
        ));
        assert_eq!(
            req.check(&report(TrustStatus::NotSigned, None)),
            Err(TrustError::NotSigned)
        );
        assert_eq!(
            req.check(&report(
                TrustStatus::Invalid(codes::TRUST_E_BAD_DIGEST),
                Some(me)
            )),
            Err(TrustError::Invalid(codes::TRUST_E_BAD_DIGEST))
        );
        assert_eq!(
            req.check(&report(TrustStatus::Trusted, None)),
            Err(TrustError::NoSigner)
        );

        // Niepodpisany launcher (build deweloperski) – bez wymogu.
        let dev = PublisherRequirement::from_launcher_report(&report(TrustStatus::NotSigned, None));
        assert_eq!(dev, PublisherRequirement::None);
        assert_eq!(dev.check(&report(TrustStatus::NotSigned, None)), Ok(()));
        // Uszkodzony podpis launchera – nic nie jest uruchamiane.
        let broken = PublisherRequirement::from_launcher_report(&report(
            TrustStatus::Invalid(codes::TRUST_E_BAD_DIGEST),
            None,
        ));
        assert!(matches!(
            broken.check(&report(
                TrustStatus::Trusted,
                Some(signer("CN=Autor", b"x"))
            )),
            Err(TrustError::LauncherUnverifiable(_))
        ));
    }

    #[test]
    fn plik_z_buildu_jest_niepodpisany() {
        let exe = std::env::current_exe().unwrap();
        for rev in [Revocation::Offline, Revocation::BestEffort] {
            let r = inspect_file(&exe, rev).unwrap();
            assert_eq!(r.status, TrustStatus::NotSigned);
            assert_eq!(r.signer, None);
        }
        // Plik tekstowy też nie ma podpisu.
        let dir = tempfile::tempdir().unwrap();
        let txt = dir.path().join("a.txt");
        std::fs::write(&txt, b"hello").unwrap();
        assert_eq!(
            inspect_file(&txt, Revocation::Offline).unwrap().status,
            TrustStatus::NotSigned
        );
        // Brak pliku = błąd wywołania, nie „niepodpisany”.
        assert!(inspect_file(&dir.path().join("brak.exe"), Revocation::Offline).is_err());
    }

    #[test]
    fn podpisany_plik_systemowy() {
        let files = signed_system_files();
        assert!(
            !files.is_empty(),
            "brak pliku systemowego z osadzonym podpisem"
        );
        let a = inspect_file(&files[0], Revocation::BestEffort).unwrap();
        assert_eq!(a.status, TrustStatus::Trusted);
        let s = a.signer.clone().unwrap();
        assert!(s.subject.contains("Microsoft"), "{}", s.subject);
        assert!(!s.certificate.is_empty());
        // Ten sam wydawca co launcher podpisany tym samym certyfikatem.
        let req = PublisherRequirement::from_launcher_report(&a);
        for f in &files {
            let r = inspect_file(f, Revocation::Offline).unwrap();
            assert_eq!(req.check(&r), Ok(()), "{}", f.display());
        }
        // Niepodpisany program nie przejdzie wymogu.
        let unsigned =
            inspect_file(&std::env::current_exe().unwrap(), Revocation::Offline).unwrap();
        assert_eq!(req.check(&unsigned), Err(TrustError::NotSigned));
    }

    #[test]
    fn zmieniony_plik_ma_nieprawidlowy_podpis() {
        let files = signed_system_files();
        let src = files.first().expect("brak podpisanego pliku systemowego");
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("teacherplay-app.exe");
        let mut bytes = std::fs::read(src).unwrap();
        // Kopia bez zmian ma ten sam, poprawny podpis.
        std::fs::write(&copy, &bytes).unwrap();
        assert_eq!(
            inspect_file(&copy, Revocation::Offline).unwrap().status,
            TrustStatus::Trusted
        );
        // Jeden bajt w środku pliku (sekcja kodu, objęta skrótem) – podpis nieważny.
        let mid = bytes.len() / 3;
        bytes[mid] ^= 0x5A;
        std::fs::write(&copy, &bytes).unwrap();
        let r = inspect_file(&copy, Revocation::Offline).unwrap();
        assert!(
            matches!(r.status, TrustStatus::Invalid(_)),
            "{:?}",
            r.status
        );
        let req = PublisherRequirement::from_launcher_report(
            &inspect_file(src, Revocation::Offline).unwrap(),
        );
        assert!(req.check(&r).is_err());
    }

    #[test]
    fn otwarty_plik_jest_zablokowany_dla_zapisu_i_zmiany_nazwy() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("1.0.0");
        std::fs::create_dir(&sub).unwrap();
        let f = sub.join("teacherplay-app.exe");
        std::fs::write(&f, b"MZ").unwrap();
        let held = open_locked(&f).unwrap();
        assert!(std::fs::write(&f, b"x").is_err());
        assert!(std::fs::rename(&f, sub.join("b.exe")).is_err());
        assert!(std::fs::rename(&sub, dir.path().join("2.0.0")).is_err());
        // Odczyt nadal możliwy.
        assert_eq!(std::fs::read(&f).unwrap(), b"MZ");
        drop(held);
        std::fs::rename(&sub, dir.path().join("2.0.0")).unwrap();
    }
}
