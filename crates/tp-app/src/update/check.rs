//! „Sprawdź aktualizacje teraz” (PLAN.md §13, Ustawienia → Aktualizacje): co pokazać przy
//! przycisku. Sprawdzenie na żądanie to ten sam przebieg co automatyczne
//! ([`tp_update::Updater::run_auto`]): nowsza wersja, którą wolno zainstalować, jest
//! pobierana w tle, a potem baner proponuje „Uruchom ponownie teraz”. Przy `pinned`
//! (także zasadzie administratora) program tylko informuje.

use tp_update::{BlockReason, ErrorKind, Phase};

use super::banner::error_key;

/// Stan sprawdzenia na żądanie (czysta logika – testy bez okna).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Checking,
    /// Pobieranie nowej wersji; `percent` 0–100, gdy znany rozmiar.
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    /// Weryfikacja albo przełączenie wersji.
    Installing {
        version: String,
    },
    /// „Masz najnowszą wersję X”.
    UpToDate {
        version: String,
    },
    /// Nowa wersja zainstalowana – zacznie działać po ponownym uruchomieniu.
    Ready {
        version: String,
    },
    /// Nowsza wersja jest, ale nie zostanie zainstalowana automatycznie.
    Available {
        version: String,
        reason: BlockReason,
    },
    /// „Brak połączenia z GitHub” (sieć, limit czasu, błąd serwera, limit zapytań).
    Offline,
    /// Inny błąd – klucz komunikatu (np. `upd-err-busy`).
    Error {
        key: &'static str,
    },
}

impl CheckStatus {
    /// Etap wątku aktualizacji → stan przy przycisku. `running` – wersja programu.
    /// `None` – nic do pokazania (przerwane albo jeszcze nie rozpoczęte).
    pub fn from_phase(phase: &Phase, running: &str) -> Option<Self> {
        Some(match phase {
            Phase::Idle | Phase::Checking => CheckStatus::Checking,
            Phase::Downloading {
                version,
                received,
                total,
            } => CheckStatus::Downloading {
                version: version.to_string(),
                percent: (*total > 0).then(|| (received.min(total) * 100 / total) as u8),
            },
            Phase::Verifying { version } | Phase::Installing { version } => {
                CheckStatus::Installing {
                    version: version.to_string(),
                }
            }
            Phase::UpToDate => CheckStatus::UpToDate {
                version: running.to_owned(),
            },
            Phase::Installed { version, .. } => CheckStatus::Ready {
                version: version.to_string(),
            },
            Phase::Available { release, reason } => CheckStatus::Available {
                version: release.version.to_string(),
                reason: *reason,
            },
            Phase::Failed(f) => match f.kind {
                ErrorKind::Network
                | ErrorKind::Timeout
                | ErrorKind::Server
                | ErrorKind::RateLimited => CheckStatus::Offline,
                // Wersja na serwerze nie jest nowsza – po prostu aktualna.
                ErrorKind::NotNewer => CheckStatus::UpToDate {
                    version: running.to_owned(),
                },
                kind => CheckStatus::Error {
                    key: error_key(kind, true).unwrap_or("upd-check-error"),
                },
            },
            Phase::Cancelled => return None,
        })
    }

    /// Sprawdzanie albo pobieranie trwa – przycisk nieaktywny.
    pub fn busy(&self) -> bool {
        matches!(
            self,
            CheckStatus::Checking
                | CheckStatus::Downloading { .. }
                | CheckStatus::Installing { .. }
        )
    }

    /// Klucz Fluent komunikatu.
    pub fn key(&self) -> &'static str {
        match self {
            CheckStatus::Checking => "upd-check-checking",
            CheckStatus::Downloading { .. } => "upd-downloading",
            CheckStatus::Installing { .. } => "upd-installing",
            CheckStatus::UpToDate { .. } => "upd-check-up-to-date",
            CheckStatus::Ready { .. } => "upd-check-ready",
            CheckStatus::Available { reason, .. } => match reason {
                BlockReason::Pinned => "upd-check-paused",
                BlockReason::PinnedByAdmin => "upd-available-admin",
                BlockReason::FailedBefore => "upd-available-failed",
                BlockReason::StateReadOnly => "upd-available",
            },
            CheckStatus::Offline => "upd-check-offline",
            CheckStatus::Error { key } => key,
        }
    }

    /// Wersja w komunikacie (`$version`).
    pub fn version(&self) -> Option<&str> {
        match self {
            CheckStatus::Downloading { version, .. }
            | CheckStatus::Installing { version }
            | CheckStatus::UpToDate { version }
            | CheckStatus::Ready { version }
            | CheckStatus::Available { version, .. } => Some(version),
            _ => None,
        }
    }

    /// Wynik błędu (kolor ostrzeżenia).
    pub fn is_problem(&self) -> bool {
        matches!(self, CheckStatus::Offline | CheckStatus::Error { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_update::{Asset, Failure, ReleaseInfo};

    fn v(s: &str) -> tp_launcher::AppVersion {
        s.parse().unwrap()
    }

    fn release(ver: &str) -> ReleaseInfo {
        let asset = |name: String| Asset {
            name,
            size: 1,
            url: String::new(),
        };
        ReleaseInfo {
            version: v(ver),
            tag: format!("v{ver}"),
            archive: asset(format!("teacherplay-app-{ver}.zip")),
            manifest: asset("SHA256SUMS".into()),
        }
    }

    fn failed(kind: ErrorKind) -> Phase {
        Phase::Failed(Failure {
            kind,
            message: String::new(),
        })
    }

    #[test]
    fn etapy_na_komunikaty() {
        let s = |p: &Phase| CheckStatus::from_phase(p, "1.2.0");
        assert_eq!(s(&Phase::Checking), Some(CheckStatus::Checking));
        assert!(s(&Phase::Checking).unwrap().busy());
        let up = s(&Phase::UpToDate).unwrap();
        assert_eq!(
            (up.key(), up.version()),
            ("upd-check-up-to-date", Some("1.2.0"))
        );
        assert!(!up.busy());
        let dl = s(&Phase::Downloading {
            version: v("1.3.0"),
            received: 50,
            total: 200,
        })
        .unwrap();
        assert_eq!(
            dl,
            CheckStatus::Downloading {
                version: "1.3.0".into(),
                percent: Some(25)
            }
        );
        assert!(dl.busy());
        let ready = s(&Phase::Installed {
            version: v("1.3.0"),
            previous: v("1.2.0"),
        })
        .unwrap();
        assert_eq!(
            (ready.key(), ready.version()),
            ("upd-check-ready", Some("1.3.0"))
        );
        assert_eq!(s(&Phase::Cancelled), None);
    }

    #[test]
    fn wstrzymane_tylko_informuja() {
        for (reason, key) in [
            (BlockReason::Pinned, "upd-check-paused"),
            (BlockReason::PinnedByAdmin, "upd-available-admin"),
            (BlockReason::FailedBefore, "upd-available-failed"),
        ] {
            let st = CheckStatus::from_phase(
                &Phase::Available {
                    release: release("1.3.0"),
                    reason,
                },
                "1.2.0",
            )
            .unwrap();
            assert_eq!((st.key(), st.version()), (key, Some("1.3.0")));
            assert!(!st.busy() && !st.is_problem());
        }
    }

    #[test]
    fn bledy_sieci_to_brak_polaczenia() {
        for kind in [
            ErrorKind::Network,
            ErrorKind::Timeout,
            ErrorKind::Server,
            ErrorKind::RateLimited,
        ] {
            let st = CheckStatus::from_phase(&failed(kind), "1.2.0").unwrap();
            assert_eq!(st, CheckStatus::Offline);
            assert!(st.is_problem());
        }
        let busy = CheckStatus::from_phase(&failed(ErrorKind::Busy), "1.2.0").unwrap();
        assert_eq!(busy.key(), "upd-err-busy");
        let other = CheckStatus::from_phase(&failed(ErrorKind::NotManaged), "1.2.0").unwrap();
        assert_eq!(other.key(), "upd-check-error");
    }
}
