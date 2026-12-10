//! Co pokazuje baner aktualizacji (PLAN.md §4.2–4.3, §2 p. 15) – czysta logika bez okna.
//!
//! Źródła: stan instalacji odczytany przy starcie (`current.json`), przywrócenie kopii
//! bazy przy starcie, ustawienie „widziany baner po aktualizacji” z bazy, bieżący etap
//! wątku aktualizacji i komunikaty ukryte przez użytkownika („×”, do końca działania
//! programu).

use std::collections::HashSet;

use tp_launcher::{AppVersion, CurrentState};
use tp_update::{BlockReason, ErrorKind, Phase};

/// Stan instalacji z `current.json` w chwili startu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallInfo {
    /// Uruchomiona wersja (`None` – program bez launchera, np. `cargo run`).
    pub running: Option<AppVersion>,
    pub active: Option<AppVersion>,
    pub previous: Option<AppVersion>,
    /// Katalog poprzedniej wersji jest na dysku (powrót jest możliwy).
    pub previous_installed: bool,
    pub pinned: bool,
    /// Niepotwierdzony automatyczny powrót launchera do uruchomionej wersji.
    pub fallback: Option<FallbackInfo>,
}

/// Automatyczny powrót: wersja `from` nie wystartowała, działa `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallbackInfo {
    pub from: AppVersion,
    pub to: AppVersion,
}

impl InstallInfo {
    /// Program bez launchera: brak aktualizacji i powrotu.
    pub fn unmanaged() -> Self {
        Self::default()
    }

    pub fn from_state(
        state: &CurrentState,
        running: &AppVersion,
        previous_installed: bool,
    ) -> Self {
        let fallback = state
            .fallback
            .as_ref()
            .filter(|f| !f.acknowledged && f.to == *running)
            .map(|f| FallbackInfo {
                from: f.from.clone(),
                to: f.to.clone(),
            });
        InstallInfo {
            running: Some(running.clone()),
            active: Some(state.active.clone()),
            previous: state.previous.clone(),
            previous_installed,
            pinned: state.pinned,
            fallback,
        }
    }

    pub fn is_managed(&self) -> bool {
        self.running.is_some()
    }

    /// Działa aktywna wersja (nie np. stara kopia uruchomiona obok).
    fn running_is_active(&self) -> bool {
        self.running.is_some() && self.running == self.active
    }

    /// Wersja, do której można wrócić: poprzednia, starsza od uruchomionej, na dysku.
    pub fn roll_back_target(&self) -> Option<&AppVersion> {
        let running = self.running.as_ref()?;
        let prev = self.previous.as_ref()?;
        (self.running_is_active() && self.previous_installed && prev < running).then_some(prev)
    }

    /// Etykieta kopii bazy przed migracją przy pierwszym starcie po aktualizacji: dane
    /// w bazie należą do poprzedniej (starszej) wersji.
    pub fn pre_migration_label(&self) -> Option<String> {
        let running = self.running.as_ref()?;
        let prev = self.previous.as_ref()?;
        (self.running_is_active() && prev < running).then(|| prev.to_string())
    }

    /// Pierwsze uruchomienia nowej wersji po aktualizacji: `(nowa, poprzednia)`, dopóki
    /// użytkownik nie zamknie banera (`last_seen` = wersja, dla której go zamknięto).
    pub fn just_updated(&self, last_seen: Option<&str>) -> Option<(AppVersion, AppVersion)> {
        let running = self.running.as_ref()?;
        let prev = self.previous.as_ref()?;
        let seen = last_seen.is_some_and(|s| s.trim() == running.to_string());
        (self.running_is_active() && prev < running && !seen && self.fallback.is_none())
            .then(|| (running.clone(), prev.clone()))
    }
}

/// Rodzaj komunikatu (ukrywanie „×”).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BannerId {
    Fallback,
    Restored,
    Updated,
    Available,
    Progress,
    Installed,
    Error,
    Notice,
}

/// Etap pracy w tle pokazywany z paskiem postępu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Downloading,
    Verifying,
    Installing,
}

/// Jeden wiersz banera.
#[derive(Clone, Debug, PartialEq)]
pub enum Banner {
    /// Launcher wrócił do tej wersji, bo nowsza nie wystartowała; `folder` – baza
    /// odłożona przy przywróceniu kopii (gdy trzeba było przywrócić dane).
    Fallback {
        from: AppVersion,
        to: AppVersion,
        folder: Option<String>,
    },
    /// Przy starcie przywrócono kopię bazy (powrót do poprzedniej wersji).
    Restored { folder: String },
    /// „TeacherPlay został zaktualizowany do X. [Wróć do poprzedniej wersji] [×]”.
    Updated {
        version: AppVersion,
        previous: AppVersion,
        can_roll_back: bool,
    },
    /// „Dostępna jest nowa wersja X. [Zainstaluj] [×]” (tryb „pinned”).
    Available {
        version: AppVersion,
        failed_before: bool,
        /// Instalacja „dla wszystkich”: aktualizacje wyłączył administrator, a ten
        /// użytkownik nie może ich włączyć – bez „Zainstaluj”.
        by_admin: bool,
    },
    Progress {
        version: AppVersion,
        stage: Stage,
        /// Część pobrana (0–1), gdy znany rozmiar.
        fraction: Option<f32>,
    },
    /// Nowa wersja zainstalowana, działa od następnego uruchomienia.
    Installed { version: AppVersion },
    /// Błąd aktualizacji – klucz Fluent.
    Error { key: &'static str },
    /// Informacja (klucz Fluent), np. „uruchom program ponownie”.
    Notice { key: &'static str },
}

impl Banner {
    pub fn id(&self) -> BannerId {
        match self {
            Banner::Fallback { .. } => BannerId::Fallback,
            Banner::Restored { .. } => BannerId::Restored,
            Banner::Updated { .. } => BannerId::Updated,
            Banner::Available { .. } => BannerId::Available,
            Banner::Progress { .. } => BannerId::Progress,
            Banner::Installed { .. } => BannerId::Installed,
            Banner::Error { .. } => BannerId::Error,
            Banner::Notice { .. } => BannerId::Notice,
        }
    }

    /// Czy można go zamknąć „×” (postęp – nie, sam znika).
    pub fn dismissible(&self) -> bool {
        !matches!(self, Banner::Progress { .. })
    }

    /// Czy pokazać go w układzie „Lekcja”. Lekcja nie jest przerywana (PLAN.md §4.2 p. 4):
    /// praca w tle i błędy pobierania są tam niewidoczne, zostają tylko informacje
    /// wymagające decyzji, w jednym wierszu nagłówka.
    pub fn shown_in_lesson(&self) -> bool {
        !matches!(self, Banner::Progress { .. } | Banner::Error { .. })
    }
}

/// Wszystko, od czego zależy baner w tej klatce.
#[derive(Clone, Copy, Debug)]
pub struct BannerInput<'a> {
    pub info: &'a InstallInfo,
    /// Katalog `rolled-back-*` z przywrócenia kopii przy tym starcie.
    pub restored_folder: Option<&'a str>,
    /// Wersja, dla której zamknięto baner „Zaktualizowano” (ustawienie w bazie).
    pub last_seen: Option<&'a str>,
    /// Etap wątku aktualizacji (`None` – nie działa).
    pub phase: Option<&'a Phase>,
    /// Bieżący wątek to „Zainstaluj” na prośbę użytkownika (błędy sieci są wtedy ważne).
    pub manual: bool,
    pub dismissed: &'a HashSet<BannerId>,
    /// Dodatkowa informacja (np. brak launchera do ponownego uruchomienia).
    pub notice: Option<&'static str>,
}

/// Wiersze banera od najważniejszego.
pub fn banners(input: &BannerInput<'_>) -> Vec<Banner> {
    let info = input.info;
    let mut out = Vec::new();
    if let Some(f) = &info.fallback {
        out.push(Banner::Fallback {
            from: f.from.clone(),
            to: f.to.clone(),
            folder: input.restored_folder.map(str::to_owned),
        });
    } else if let Some(folder) = input.restored_folder {
        out.push(Banner::Restored {
            folder: folder.to_owned(),
        });
    }
    if let Some(key) = input.notice {
        out.push(Banner::Notice { key });
    }
    let from_phase = input.phase.and_then(|p| phase_banner(p, input.manual));
    let installed = matches!(from_phase, Some(Banner::Installed { .. }));
    if let Some(b) = from_phase {
        out.push(b);
    }
    if !installed {
        if let Some((version, previous)) = info.just_updated(input.last_seen) {
            out.push(Banner::Updated {
                can_roll_back: info.roll_back_target() == Some(&previous),
                version,
                previous,
            });
        }
    }
    out.retain(|b| !input.dismissed.contains(&b.id()));
    out
}

/// Baner z etapu aktualizacji.
pub fn phase_banner(phase: &Phase, manual: bool) -> Option<Banner> {
    match phase {
        Phase::Idle | Phase::Checking | Phase::UpToDate | Phase::Cancelled => None,
        Phase::Available { release, reason } => match reason {
            BlockReason::Pinned | BlockReason::FailedBefore | BlockReason::PinnedByAdmin => {
                Some(Banner::Available {
                    version: release.version.clone(),
                    failed_before: *reason == BlockReason::FailedBefore,
                    by_admin: *reason == BlockReason::PinnedByAdmin,
                })
            }
            BlockReason::StateReadOnly => None,
        },
        Phase::Downloading {
            version,
            received,
            total,
        } => Some(Banner::Progress {
            version: version.clone(),
            stage: Stage::Downloading,
            fraction: (*total > 0)
                .then(|| (*received as f64 / *total as f64).clamp(0.0, 1.0) as f32),
        }),
        Phase::Verifying { version } => Some(Banner::Progress {
            version: version.clone(),
            stage: Stage::Verifying,
            fraction: None,
        }),
        Phase::Installing { version } => Some(Banner::Progress {
            version: version.clone(),
            stage: Stage::Installing,
            fraction: None,
        }),
        Phase::Installed { version, .. } => Some(Banner::Installed {
            version: version.clone(),
        }),
        Phase::Failed(f) => error_key(f.kind, manual).map(|key| Banner::Error { key }),
    }
}

/// Klucz Fluent błędu aktualizacji. Automatyczna aktualizacja bez sieci (sala bez
/// internetu), limit GitHub, wersja nie nowsza, blokada `pinned` – bez komunikatu
/// (ponowienie przy następnym starcie); po „Zainstaluj” błąd sieci jest pokazywany.
pub fn error_key(kind: ErrorKind, manual: bool) -> Option<&'static str> {
    match kind {
        ErrorKind::Integrity => Some("upd-err-integrity"),
        ErrorKind::Signature => Some("upd-err-signature"),
        ErrorKind::Disk => Some("upd-err-disk"),
        ErrorKind::Hook => Some("upd-err-snapshot"),
        ErrorKind::Internal => Some("upd-err-internal"),
        ErrorKind::Network | ErrorKind::Timeout | ErrorKind::RateLimited | ErrorKind::Server
            if manual =>
        {
            Some("upd-err-network")
        }
        ErrorKind::Busy if manual => Some("upd-err-busy"),
        ErrorKind::Network
        | ErrorKind::Timeout
        | ErrorKind::RateLimited
        | ErrorKind::Server
        | ErrorKind::Busy
        | ErrorKind::NotNewer
        | ErrorKind::Blocked
        | ErrorKind::Cancelled
        | ErrorKind::NotManaged => None,
    }
}

/// Komunikat w nagłówku „Lekcji”: najważniejszy z tych, które jej nie przerywają.
pub fn lesson_banner(all: &[Banner]) -> Option<&Banner> {
    all.iter().find(|b| b.shown_in_lesson())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_launcher::state::{FallbackReason, FallbackRecord};
    use tp_update::{Asset, Failure, ReleaseInfo};

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    fn state(active: &str, previous: Option<&str>) -> CurrentState {
        CurrentState::new(v(active), previous.map(v))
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

    fn input<'a>(
        info: &'a InstallInfo,
        phase: Option<&'a Phase>,
        dismissed: &'a HashSet<BannerId>,
    ) -> BannerInput<'a> {
        BannerInput {
            info,
            restored_folder: None,
            last_seen: None,
            phase,
            manual: false,
            dismissed,
            notice: None,
        }
    }

    #[test]
    fn po_aktualizacji_baner_z_powrotem_do_zamkniecia() {
        let info = InstallInfo::from_state(&state("1.3.0", Some("1.2.0")), &v("1.3.0"), true);
        let none = HashSet::new();
        let b = banners(&input(&info, None, &none));
        assert_eq!(
            b,
            vec![Banner::Updated {
                version: v("1.3.0"),
                previous: v("1.2.0"),
                can_roll_back: true
            }]
        );
        // Zamknięty „×” – zapamiętane w bazie, przy kolejnym starcie go nie ma.
        let mut i = input(&info, None, &none);
        i.last_seen = Some("1.3.0");
        assert!(banners(&i).is_empty());
        // Ukryty w tej sesji.
        let dismissed = HashSet::from([BannerId::Updated]);
        assert!(banners(&input(&info, None, &dismissed)).is_empty());
        // Poprzedniej wersji nie ma na dysku – baner bez przycisku powrotu.
        let gone = InstallInfo::from_state(&state("1.3.0", Some("1.2.0")), &v("1.3.0"), false);
        assert!(matches!(
            banners(&input(&gone, None, &none))[..],
            [Banner::Updated {
                can_roll_back: false,
                ..
            }]
        ));
    }

    #[test]
    fn bez_aktualizacji_i_bez_launchera_nic() {
        let none = HashSet::new();
        let fresh = InstallInfo::from_state(&state("1.0.0", None), &v("1.0.0"), false);
        assert!(banners(&input(&fresh, None, &none)).is_empty());
        assert!(fresh.roll_back_target().is_none());
        let dev = InstallInfo::unmanaged();
        assert!(!dev.is_managed());
        assert!(banners(&input(&dev, None, &none)).is_empty());
        assert_eq!(dev.pre_migration_label(), None);
    }

    #[test]
    fn po_powrocie_brak_banera_aktualizacji_i_mozliwosci_powrotu() {
        // Wróć do poprzedniej: active = 1.2.0, previous = 1.3.0, pinned.
        let mut s = state("1.3.0", Some("1.2.0"));
        s.roll_back_to_previous().unwrap();
        let info = InstallInfo::from_state(&s, &v("1.2.0"), true);
        assert!(info.pinned);
        assert_eq!(info.roll_back_target(), None, "poprzednia jest nowsza");
        assert_eq!(info.pre_migration_label(), None);
        let none = HashSet::new();
        assert!(banners(&input(&info, None, &none)).is_empty());
        // Wątek aktualizacji: nowsza wersja zablokowana przez `pinned`.
        let phase = Phase::Available {
            release: release("1.3.0"),
            reason: BlockReason::Pinned,
        };
        assert_eq!(
            banners(&input(&info, Some(&phase), &none)),
            vec![Banner::Available {
                version: v("1.3.0"),
                failed_before: false,
                by_admin: false,
            }]
        );
        let dismissed = HashSet::from([BannerId::Available]);
        assert!(banners(&input(&info, Some(&phase), &dismissed)).is_empty());
    }

    #[test]
    fn aktualizacje_wylaczone_przez_administratora() {
        let phase = Phase::Available {
            release: release("1.3.0"),
            reason: BlockReason::PinnedByAdmin,
        };
        assert_eq!(
            phase_banner(&phase, false),
            Some(Banner::Available {
                version: v("1.3.0"),
                failed_before: false,
                by_admin: true,
            })
        );
    }

    #[test]
    fn automatyczny_powrot_launchera() {
        let mut s = state("1.3.0", Some("1.2.0"));
        s.apply_fallback(v("1.2.0"), FallbackReason::Crashed, 5);
        let info = InstallInfo::from_state(&s, &v("1.2.0"), false);
        assert_eq!(
            info.fallback,
            Some(FallbackInfo {
                from: v("1.3.0"),
                to: v("1.2.0")
            })
        );
        let none = HashSet::new();
        let mut i = input(&info, None, &none);
        i.restored_folder = Some("rolled-back-20261210-120000");
        assert_eq!(
            banners(&i),
            vec![Banner::Fallback {
                from: v("1.3.0"),
                to: v("1.2.0"),
                folder: Some("rolled-back-20261210-120000".into())
            }]
        );
        // Potwierdzony – nie wraca; dotyczy innej wersji – też nie.
        s.acknowledge_fallback();
        assert!(InstallInfo::from_state(&s, &v("1.2.0"), false)
            .fallback
            .is_none());
        let mut other = state("1.2.0", None);
        other.fallback = Some(FallbackRecord {
            from: v("1.3.0"),
            to: v("1.1.0"),
            reason: FallbackReason::Missing,
            at_ms: 0,
            acknowledged: false,
        });
        assert!(InstallInfo::from_state(&other, &v("1.2.0"), false)
            .fallback
            .is_none());
        // Wersja porzucona przez launcher jest dostępna tylko na życzenie.
        let phase = Phase::Available {
            release: release("1.3.0"),
            reason: BlockReason::FailedBefore,
        };
        assert!(matches!(
            phase_banner(&phase, false),
            Some(Banner::Available {
                failed_before: true,
                ..
            })
        ));
    }

    #[test]
    fn przywrocona_kopia_po_recznym_powrocie() {
        let info = InstallInfo::from_state(&state("1.2.0", Some("1.3.0")), &v("1.2.0"), true);
        let none = HashSet::new();
        let mut i = input(&info, None, &none);
        i.restored_folder = Some("rolled-back-x");
        assert_eq!(
            banners(&i),
            vec![Banner::Restored {
                folder: "rolled-back-x".into()
            }]
        );
    }

    #[test]
    fn postep_instalacja_i_bledy() {
        let info = InstallInfo::from_state(&state("1.2.0", None), &v("1.2.0"), false);
        let none = HashSet::new();
        let down = Phase::Downloading {
            version: v("1.3.0"),
            received: 50,
            total: 200,
        };
        assert_eq!(
            banners(&input(&info, Some(&down), &none)),
            vec![Banner::Progress {
                version: v("1.3.0"),
                stage: Stage::Downloading,
                fraction: Some(0.25)
            }]
        );
        let unknown = Phase::Downloading {
            version: v("1.3.0"),
            received: 50,
            total: 0,
        };
        assert!(matches!(
            phase_banner(&unknown, false),
            Some(Banner::Progress { fraction: None, .. })
        ));
        assert!(!phase_banner(&down, false).unwrap().dismissible());

        let installed = Phase::Installed {
            version: v("1.3.0"),
            previous: v("1.2.0"),
        };
        assert_eq!(
            banners(&input(&info, Some(&installed), &none)),
            vec![Banner::Installed {
                version: v("1.3.0")
            }]
        );

        let failed = |kind| {
            Phase::Failed(Failure {
                kind,
                message: "x".into(),
            })
        };
        // Brak sieci w automatycznej aktualizacji – cisza; po „Zainstaluj” – komunikat.
        assert_eq!(phase_banner(&failed(ErrorKind::Network), false), None);
        assert_eq!(
            phase_banner(&failed(ErrorKind::Timeout), true),
            Some(Banner::Error {
                key: "upd-err-network"
            })
        );
        assert_eq!(
            phase_banner(&failed(ErrorKind::Signature), false),
            Some(Banner::Error {
                key: "upd-err-signature"
            })
        );
        assert_eq!(
            phase_banner(&failed(ErrorKind::Hook), false),
            Some(Banner::Error {
                key: "upd-err-snapshot"
            })
        );
        assert_eq!(phase_banner(&failed(ErrorKind::Blocked), true), None);
        assert_eq!(phase_banner(&Phase::Checking, false), None);
        assert_eq!(
            phase_banner(
                &Phase::Available {
                    release: release("2.0.0"),
                    reason: BlockReason::StateReadOnly
                },
                false
            ),
            None
        );
    }

    #[test]
    fn zainstalowana_kolejna_wersja_zastepuje_baner_powrotu() {
        // Nowa wersja (1.4.0) zainstalowała się w 1.3.0 tuż po aktualizacji z 1.2.0:
        // powrót do 1.2.0 nie ma już sensu – zostaje „uruchom ponownie”.
        let info = InstallInfo::from_state(&state("1.3.0", Some("1.2.0")), &v("1.3.0"), true);
        let none = HashSet::new();
        let installed = Phase::Installed {
            version: v("1.4.0"),
            previous: v("1.3.0"),
        };
        assert_eq!(
            banners(&input(&info, Some(&installed), &none)),
            vec![Banner::Installed {
                version: v("1.4.0")
            }]
        );
    }

    #[test]
    fn lekcja_bez_postepu_i_bledow() {
        let all = vec![
            Banner::Progress {
                version: v("1.3.0"),
                stage: Stage::Downloading,
                fraction: None,
            },
            Banner::Error {
                key: "upd-err-disk",
            },
            Banner::Installed {
                version: v("1.3.0"),
            },
        ];
        assert_eq!(lesson_banner(&all), Some(&all[2]));
        assert_eq!(lesson_banner(&all[..2]), None);
    }

    #[test]
    fn etykieta_kopii_przed_migracja() {
        let info = InstallInfo::from_state(&state("1.3.0", Some("1.2.0")), &v("1.3.0"), true);
        assert_eq!(info.pre_migration_label().as_deref(), Some("1.2.0"));
        // Uruchomiona inna wersja niż aktywna (np. stara kopia) – etykieta nieznana.
        let other = InstallInfo::from_state(&state("1.3.0", Some("1.2.0")), &v("1.2.0"), true);
        assert_eq!(other.pre_migration_label(), None);
        assert_eq!(other.roll_back_target(), None);
    }
}
