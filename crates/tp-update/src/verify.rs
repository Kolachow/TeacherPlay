//! Weryfikacja rozpakowanej wersji przed przeniesieniem do `versions\`.

use std::path::Path;

use tp_launcher::package;
use tp_launcher::store::APP_EXE;
use tp_launcher::trust::{self, Revocation, SignatureReport, Signer, TrustError, TrustStatus};
use tp_launcher::AppVersion;

use crate::error::UpdateError;
use crate::pe_version;

/// Sprawdzenie katalogu z rozpakowaną wersją (`teacherplay-app.exe` + pliki tekstowe).
/// Produkcyjnie [`AuthenticodeVerifier`]; w testach atrapa.
pub trait PackageVerifier: Send + Sync {
    fn verify(&self, dir: &Path, version: &AppVersion) -> Result<(), UpdateError>;
}

/// Oczekiwany wydawca aktualizacji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpectedPublisher {
    /// Ten sam wydawca co bieżący launcher/program (PLAN.md §4.2): podmiot certyfikatu
    /// i organizacja wystawcy ([`Signer::same_publisher`]).
    Signer(Signer),
    /// Bieżący program niepodpisany (build deweloperski): wymagany dowolny ważny podpis
    /// z zaufanym łańcuchem.
    AnyTrusted,
}

/// Wiązanie wersji wydania z zasobem wersji podpisanego programu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionBinding {
    /// Program musi mieć `ProductVersion` zgodne z wersją wydania (domyślnie).
    Required,
    /// Sprawdzane tylko, gdy zasób istnieje.
    IfPresent,
}

/// Produkcyjna weryfikacja: zawartość paczki, podpis Authenticode (zaufany łańcuch,
/// sprawdzenie odwołań w miarę możliwości, ten sam wydawca), wersja w podpisanym programie.
#[derive(Clone, Debug)]
pub struct AuthenticodeVerifier {
    publisher: ExpectedPublisher,
    binding: VersionBinding,
}

impl AuthenticodeVerifier {
    pub fn new(publisher: ExpectedPublisher, binding: VersionBinding) -> Self {
        AuthenticodeVerifier { publisher, binding }
    }

    /// Wydawca z podpisu pliku wzorcowego (launcher albo bieżący program). Niepodpisany
    /// wzorzec = build deweloperski ([`ExpectedPublisher::AnyTrusted`]); uszkodzony
    /// podpis wzorca = błąd (nie instalujemy niczego).
    pub fn from_reference(path: &Path) -> Result<Self, UpdateError> {
        let report = trust::inspect_file(path, Revocation::Offline)?;
        let publisher = match (report.status, report.signer) {
            (TrustStatus::NotSigned, _) => ExpectedPublisher::AnyTrusted,
            (TrustStatus::Trusted | TrustStatus::UntrustedChain(_), Some(s)) => {
                ExpectedPublisher::Signer(s)
            }
            (TrustStatus::Trusted | TrustStatus::UntrustedChain(_), None) => {
                return Err(UpdateError::ReferenceUnverifiable("signer?".into()))
            }
            (TrustStatus::Invalid(hr), _) => {
                return Err(UpdateError::ReferenceUnverifiable(format!(
                    "0x{:08X}",
                    hr as u32
                )))
            }
        };
        Ok(Self::new(publisher, VersionBinding::Required))
    }

    pub fn publisher(&self) -> &ExpectedPublisher {
        &self.publisher
    }

    pub fn binding(&self) -> VersionBinding {
        self.binding
    }
}

/// Reguła podpisu aktualizacji: zaufany łańcuch (bez wyjątku „offline”) i – gdy znany –
/// ten sam wydawca co wzorzec (podmiot certyfikatu i organizacja wystawcy).
pub fn check_update_signature(
    expected: &ExpectedPublisher,
    report: &SignatureReport,
) -> Result<(), UpdateError> {
    match report.status {
        TrustStatus::Trusted => {}
        TrustStatus::NotSigned => return Err(TrustError::NotSigned.into()),
        TrustStatus::UntrustedChain(hr) => return Err(TrustError::Untrusted(hr).into()),
        TrustStatus::Invalid(hr) => return Err(TrustError::Invalid(hr).into()),
    }
    let signer = report.signer.as_ref().ok_or(TrustError::NoSigner)?;
    if let ExpectedPublisher::Signer(exp) = expected {
        // Podmiot i organizacja urzędu wystawcy (D2, docs/review-faza7.md).
        if !signer.same_publisher(exp) {
            return Err(TrustError::PublisherMismatch {
                expected: exp.publisher_label(),
                found: signer.publisher_label(),
            }
            .into());
        }
    }
    Ok(())
}

impl PackageVerifier for AuthenticodeVerifier {
    fn verify(&self, dir: &Path, version: &AppVersion) -> Result<(), UpdateError> {
        package::check_version_dir(dir).map_err(|e| match e {
            package::PackageError::Io(e) => UpdateError::Io(e),
            other => UpdateError::UnsafeArchive(other.to_string()),
        })?;
        let exe = dir.join(APP_EXE);
        // Uchwyt z blokadą zapisu na czas obu sprawdzeń – ta sama treść.
        let file = trust::open_locked(&exe)?;
        let report = trust::inspect_handle(&file, &exe, Revocation::BestEffort)?;
        check_update_signature(&self.publisher, &report)?;
        match (pe_version::product_version(&exe)?, self.binding) {
            (Some(found), _) if pe_version::version_matches(&found, version) => Ok(()),
            (None, VersionBinding::IfPresent) => Ok(()),
            (found, _) => Err(UpdateError::VersionMismatch {
                expected: version.clone(),
                found,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signer(subject: &str) -> Signer {
        Signer {
            subject: subject.into(),
            issuer: "CN=CA".into(),
            certificate: vec![1],
        }
    }

    #[test]
    fn regula_podpisu_aktualizacji() {
        let me = ExpectedPublisher::Signer(signer("CN=Autor"));
        let ok = SignatureReport {
            status: TrustStatus::Trusted,
            signer: Some(signer("CN=Autor")),
        };
        assert!(check_update_signature(&me, &ok).is_ok());
        assert!(check_update_signature(&ExpectedPublisher::AnyTrusted, &ok).is_ok());
        let other = SignatureReport {
            status: TrustStatus::Trusted,
            signer: Some(signer("CN=Inny")),
        };
        assert!(matches!(
            check_update_signature(&me, &other),
            Err(UpdateError::Signature(TrustError::PublisherMismatch { .. }))
        ));
        assert!(check_update_signature(&ExpectedPublisher::AnyTrusted, &other).is_ok());
        // D2: ten sam Subject DN, inny urząd wystawcy – odrzucenie.
        let other_ca = SignatureReport {
            status: TrustStatus::Trusted,
            signer: Some(Signer {
                issuer: "CN=Inny CA, O=Inny Urzad, C=US".into(),
                ..signer("CN=Autor")
            }),
        };
        assert!(matches!(
            check_update_signature(&me, &other_ca),
            Err(UpdateError::Signature(TrustError::PublisherMismatch { .. }))
        ));
        // Aktualizacja wymaga zaufanego łańcucha – także dla identycznego certyfikatu.
        let offline = SignatureReport {
            status: TrustStatus::UntrustedChain(trust::codes::CERT_E_UNTRUSTEDROOT),
            signer: Some(signer("CN=Autor")),
        };
        assert!(matches!(
            check_update_signature(&me, &offline),
            Err(UpdateError::Signature(TrustError::Untrusted(_)))
        ));
        let unsigned = SignatureReport {
            status: TrustStatus::NotSigned,
            signer: None,
        };
        assert!(matches!(
            check_update_signature(&ExpectedPublisher::AnyTrusted, &unsigned),
            Err(UpdateError::Signature(TrustError::NotSigned))
        ));
    }

    #[test]
    fn wzorzec_z_pliku() {
        let dev = AuthenticodeVerifier::from_reference(&std::env::current_exe().unwrap()).unwrap();
        assert_eq!(dev.publisher(), &ExpectedPublisher::AnyTrusted);
        assert_eq!(dev.binding(), VersionBinding::Required);
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let k32 = std::path::PathBuf::from(root)
            .join("System32")
            .join("kernel32.dll");
        let ms = AuthenticodeVerifier::from_reference(&k32).unwrap();
        assert!(
            matches!(ms.publisher(), ExpectedPublisher::Signer(s) if s.subject.contains("Microsoft"))
        );
    }
}
