//! Format pliku `current.json` i czyste (bez plików) reguły przełączania wersji.
//!
//! ```json
//! {
//!   "format": 1,
//!   "active": "1.3.0",
//!   "previous": "1.2.1",
//!   "pinned": false,
//!   "failed_versions": ["1.4.0"],
//!   "boot": {
//!     "version": "1.3.0",
//!     "failures": 0,
//!     "last_good": "1.3.0",
//!     "attempts": [
//!       { "id": "1a2b-3c4d-0", "version": "1.3.0", "started_at_ms": 1765000000000,
//!         "status": "confirmed", "finished_at_ms": 1765000000900 }
//!     ]
//!   },
//!   "fallback": { "from": "1.4.0", "to": "1.3.0", "reason": "crashed",
//!                 "at_ms": 1764000000000, "acknowledged": false },
//!   "updated_at_ms": 1765000000900
//! }
//! ```
//!
//! Zasady zgodności:
//! - Pola `format`, `active`, `previous`, `pinned` mają stałe znaczenie we wszystkich
//!   wersjach formatu. Minimalny plik od instalatora: `{"active": "1.0.0"}` (brakujące
//!   pola = domyślne, brak `format` = 1).
//! - Nieznane pola są zachowywane przy zapisie (`extra`) – starszy program nie kasuje
//!   tego, co dopisał nowszy.
//! - `format` większy niż [`FORMAT_VERSION`] = plik tylko do odczytu: launcher uruchamia
//!   `active`, ale niczego nie zapisuje ([`crate::store::StateStore::write`] odmawia).
//! - Uszkodzone pole pomocnicze (`previous`, `boot`, `fallback`, wpis w
//!   `failed_versions`) jest pomijane z [`StateIssue`]; uszkodzony plik albo `active` =
//!   [`ParseError::Corrupt`] (launcher odbudowuje plik ze skanu `versions\`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::version::AppVersion;

/// Wersja formatu zapisywana w `current.json`.
pub const FORMAT_VERSION: u32 = 1;
/// Ile ostatnich prób startu trzymać w `boot.attempts`.
pub const MAX_ATTEMPTS_KEPT: usize = 16;
/// Ile wersji trzymać na liście `failed_versions`.
pub const MAX_FAILED_KEPT: usize = 8;
/// Po tylu nieudanych startach z rzędu aktywnej wersji launcher wraca do poprzedniej
/// (PLAN.md §4.3).
pub const MAX_FAILURES: u32 = 2;

/// Zawartość `current.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentState {
    /// Wersja formatu odczytana z pliku (przy zapisie zawsze [`FORMAT_VERSION`]).
    pub format: u32,
    /// Wersja uruchamiana przez launcher.
    pub active: AppVersion,
    /// Wersja, do której można wrócić (rollback, crash-fallback). Po crash-fallbacku
    /// `None` – zepsuta wersja nie jest proponowana jako „poprzednia”.
    pub previous: Option<AppVersion>,
    /// Użytkownik wrócił do poprzedniej wersji: tp-update nie instaluje nic samo
    /// (PLAN.md §4.3). Launcher tego pola nie zmienia.
    pub pinned: bool,
    /// Wersje, które nie wystartowały i zostały porzucone przez crash-fallback. tp-update
    /// nie instaluje ich ponownie automatycznie (bez tego: aktualizacja → awaria →
    /// powrót → ta sama aktualizacja → pętla).
    pub failed_versions: Vec<AppVersion>,
    pub boot: BootState,
    /// Ostatni automatyczny powrót (dla banera i przywrócenia snapshotu bazy w programie).
    pub fallback: Option<FallbackRecord>,
    pub updated_at_ms: u64,
    /// Nieznane pola z pliku (zachowywane przy zapisie).
    pub extra: Map<String, Value>,
}

/// Licznik startów aktywnej wersji.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BootState {
    /// Wersja, której dotyczy `failures` (gdy ≠ `active`, licznik się nie liczy).
    pub version: Option<AppVersion>,
    /// Nieudane starty z rzędu (`crashed`/`timed-out`); potwierdzony start zeruje.
    pub failures: u32,
    /// Ostatnia wersja, która potwierdziła start.
    pub last_good: Option<AppVersion>,
    /// Ostatnie próby startu (najwyżej [`MAX_ATTEMPTS_KEPT`]).
    pub attempts: Vec<Attempt>,
}

/// Jedna próba uruchomienia programu przez launcher.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    /// Identyfikator przekazywany programowi w `TEACHERPLAY_LAUNCH_ID`.
    pub id: String,
    pub version: AppVersion,
    pub started_at_ms: u64,
    pub status: AttemptStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AttemptStatus {
    /// Program uruchomiony, czeka na sygnał „started”.
    Pending,
    /// Program potwierdził start ([`crate::client::LaunchContext::confirm_started`]).
    Confirmed,
    /// Proces zakończył się kodem ≠ 0 przed potwierdzeniem albo nie dał się uruchomić.
    Crashed,
    /// Proces zakończył się kodem 0 bez potwierdzenia (np. przekazał plik innej
    /// instancji) – nie jest awarią.
    Exited,
    /// Brak potwierdzenia w czasie [`crate::launch::STARTUP_TIMEOUT`] – awaria
    /// (późne potwierdzenie i tak wyzeruje licznik).
    TimedOut,
    /// Launcher odmówił uruchomienia (tryb „dla wszystkich”: zły podpis, wersja w
    /// zasobie ≠ katalog, podrzucona DLL – [`crate::guard`]). To nie awaria programu:
    /// nie zwiększa licznika i nie dopisuje wersji do `failed_versions` (W1).
    Rejected,
    /// Stan zapisany przez nowszy program.
    #[serde(other)]
    Unknown,
}

/// Automatyczny powrót do innej wersji.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FallbackRecord {
    pub from: AppVersion,
    pub to: AppVersion,
    pub reason: FallbackReason,
    pub at_ms: u64,
    /// Program pokazał komunikat i (jeśli trzeba) przywrócił snapshot bazy.
    #[serde(default)]
    pub acknowledged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FallbackReason {
    /// Aktywna wersja nie wystartowała [`MAX_FAILURES`] razy z rzędu.
    Crashed,
    /// Brak katalogu albo pliku programu aktywnej wersji.
    Missing,
    #[serde(other)]
    Unknown,
}

/// Pominięte (uszkodzone) pole pomocnicze.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateIssue {
    InvalidField(&'static str),
    InvalidFailedVersion(String),
    PreviousEqualsActive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Plik nie nadaje się do użycia (nie JSON, brak/zła `active`, pusty…).
    Corrupt(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Corrupt(m) => write!(f, "uszkodzony current.json: {m}"),
        }
    }
}

/// Decyzja launchera: którą wersję uruchomić.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Uruchom (aktywną) wersję.
    Launch(AppVersion),
    /// Przełącz `active` na `to` ([`CurrentState::apply_fallback`]) i uruchom ją.
    Fallback {
        to: AppVersion,
        reason: FallbackReason,
    },
    /// Nie ma czego uruchomić.
    NothingInstalled,
}

/// Wynik potwierdzenia startu przez program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfirmOutcome {
    /// Znaleziono próbę o tym identyfikatorze.
    pub attempt_found: bool,
    /// Potwierdzona wersja jest aktywna (licznik awarii wyzerowany).
    pub is_active: bool,
}

/// Błąd operacji na stanie (dla tp-update i programu).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateError {
    NoPreviousVersion,
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::NoPreviousVersion => write!(f, "brak poprzedniej wersji"),
        }
    }
}

impl std::error::Error for StateError {}

const KNOWN_KEYS: [&str; 8] = [
    "format",
    "active",
    "previous",
    "pinned",
    "failed_versions",
    "boot",
    "fallback",
    "updated_at_ms",
];

impl CurrentState {
    /// Nowy stan (instalacja albo odbudowa po utracie pliku).
    pub fn new(active: AppVersion, previous: Option<AppVersion>) -> Self {
        let previous = previous.filter(|p| *p != active);
        CurrentState {
            format: FORMAT_VERSION,
            active,
            previous,
            pinned: false,
            failed_versions: Vec::new(),
            boot: BootState::default(),
            fallback: None,
            updated_at_ms: 0,
            extra: Map::new(),
        }
    }

    /// Odbudowa ze skanu `versions\`: najnowsza zainstalowana = aktywna, następna =
    /// poprzednia. `None`, gdy nic nie jest zainstalowane.
    pub fn rebuilt_from(installed: &[AppVersion]) -> Option<Self> {
        let mut sorted = installed.to_vec();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        sorted.dedup();
        let active = sorted.first()?.clone();
        Some(Self::new(active, sorted.get(1).cloned()))
    }

    /// Czy plik był zapisany przez nowszy program (tylko do odczytu).
    pub fn is_newer_format(&self) -> bool {
        self.format > FORMAT_VERSION
    }

    /// Odczyt z bajtów pliku (UTF-8, dopuszczalny BOM).
    pub fn from_json(bytes: &[u8]) -> Result<(Self, Vec<StateIssue>), ParseError> {
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let value: Value =
            serde_json::from_slice(bytes).map_err(|e| ParseError::Corrupt(format!("JSON: {e}")))?;
        let Value::Object(mut map) = value else {
            return Err(ParseError::Corrupt("to nie jest obiekt JSON".into()));
        };
        let mut issues = Vec::new();

        let format = match map.get("format") {
            None | Some(Value::Null) => 1,
            Some(v) => v
                .as_u64()
                .filter(|f| *f >= 1)
                .map(|f| u32::try_from(f).unwrap_or(u32::MAX))
                .ok_or_else(|| ParseError::Corrupt("nieprawidłowe pole format".into()))?,
        };
        let active = map
            .get("active")
            .and_then(Value::as_str)
            .ok_or_else(|| ParseError::Corrupt("brak pola active".into()))?
            .parse::<AppVersion>()
            .map_err(|e| ParseError::Corrupt(e.to_string()))?;

        let mut previous = match map.get("previous") {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_str().and_then(|s| s.parse::<AppVersion>().ok()) {
                Some(p) => Some(p),
                None => {
                    issues.push(StateIssue::InvalidField("previous"));
                    None
                }
            },
        };
        if previous.as_ref() == Some(&active) {
            issues.push(StateIssue::PreviousEqualsActive);
            previous = None;
        }
        let pinned = match map.get("pinned") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                issues.push(StateIssue::InvalidField("pinned"));
                false
            }
        };
        let mut failed_versions = Vec::new();
        match map.get("failed_versions") {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) => {
                for item in items {
                    match item.as_str().and_then(|s| s.parse::<AppVersion>().ok()) {
                        Some(v) if !failed_versions.contains(&v) => failed_versions.push(v),
                        Some(_) => {}
                        None => issues.push(StateIssue::InvalidFailedVersion(
                            item.to_string().chars().take(80).collect(),
                        )),
                    }
                }
            }
            Some(_) => issues.push(StateIssue::InvalidField("failed_versions")),
        }
        let boot = lenient::<BootState>(&map, "boot", &mut issues).unwrap_or_default();
        let fallback = lenient::<FallbackRecord>(&map, "fallback", &mut issues);
        let updated_at_ms = map
            .get("updated_at_ms")
            .and_then(Value::as_u64)
            .unwrap_or(0);

        for key in KNOWN_KEYS {
            map.remove(key);
        }
        let mut state = CurrentState {
            format,
            active,
            previous,
            pinned,
            failed_versions,
            boot,
            fallback,
            updated_at_ms,
            extra: map,
        };
        state.prune();
        Ok((state, issues))
    }

    /// Zapis do JSON (zawsze w bieżącym formacie, z zachowaniem nieznanych pól).
    pub fn to_json(&self) -> Vec<u8> {
        #[derive(Serialize)]
        struct Out<'a> {
            format: u32,
            active: &'a AppVersion,
            previous: &'a Option<AppVersion>,
            pinned: bool,
            failed_versions: &'a [AppVersion],
            boot: &'a BootState,
            fallback: &'a Option<FallbackRecord>,
            updated_at_ms: u64,
            #[serde(flatten)]
            extra: &'a Map<String, Value>,
        }
        let out = Out {
            format: FORMAT_VERSION,
            active: &self.active,
            previous: &self.previous,
            pinned: self.pinned,
            failed_versions: &self.failed_versions,
            boot: &self.boot,
            fallback: &self.fallback,
            updated_at_ms: self.updated_at_ms,
            extra: &self.extra,
        };
        let mut bytes = serde_json::to_vec_pretty(&out).expect("serializacja stanu");
        bytes.push(b'\n');
        bytes
    }

    /// Czy wersja została porzucona przez crash-fallback.
    pub fn is_failed(&self, v: &AppVersion) -> bool {
        self.failed_versions.contains(v)
    }

    /// Nieudane starty z rzędu aktywnej wersji.
    pub fn failures_of_active(&self) -> u32 {
        if self.boot.version.as_ref() == Some(&self.active) {
            self.boot.failures
        } else {
            0
        }
    }

    /// Wersje, które muszą zostać na dysku (aktywna i poprzednia, PLAN.md §4.1). Resztę
    /// katalogów `versions\` może usunąć tp-update; launcher niczego nie usuwa.
    pub fn retained_versions(&self) -> Vec<AppVersion> {
        let mut v = vec![self.active.clone()];
        v.extend(self.previous.clone());
        v
    }

    /// Reguła wyboru wersji (PLAN.md §4.3, „Launcher: …”):
    /// 1. aktywna zainstalowana i < `max_failures` awarii z rzędu → uruchom ją;
    /// 2. inaczej `previous` (zainstalowana, ≠ aktywnej, nieporzucona) → powrót;
    /// 3. aktywna zainstalowana, ale nie ma dokąd wrócić → nadal uruchamiaj aktywną
    ///    (brak pętli: po powrocie `previous = None`, więc nie ma odbicia z powrotem);
    /// 4. aktywnej brak → najnowsza zainstalowana nieporzucona, w ostateczności
    ///    najnowsza zainstalowana;
    /// 5. nic nie ma → [`Decision::NothingInstalled`].
    pub fn decide(&self, installed: &[AppVersion], max_failures: u32) -> Decision {
        let active_ok = installed.contains(&self.active);
        if active_ok && self.failures_of_active() < max_failures {
            return Decision::Launch(self.active.clone());
        }
        let reason = if active_ok {
            FallbackReason::Crashed
        } else {
            FallbackReason::Missing
        };
        if let Some(p) = &self.previous {
            if *p != self.active && installed.contains(p) && !self.is_failed(p) {
                return Decision::Fallback {
                    to: p.clone(),
                    reason,
                };
            }
        }
        if active_ok {
            return Decision::Launch(self.active.clone());
        }
        let others = || installed.iter().filter(|v| **v != self.active);
        let best = others()
            .filter(|v| !self.is_failed(v))
            .max()
            .or_else(|| others().max());
        match best {
            Some(v) => Decision::Fallback {
                to: v.clone(),
                reason: FallbackReason::Missing,
            },
            None => Decision::NothingInstalled,
        }
    }

    /// Wykonuje powrót: `active = to`, `previous = None`; przy awarii stara wersja trafia
    /// do `failed_versions`. `pinned` bez zmian.
    pub fn apply_fallback(&mut self, to: AppVersion, reason: FallbackReason, now_ms: u64) {
        let from = std::mem::replace(&mut self.active, to.clone());
        if reason == FallbackReason::Crashed && !self.is_failed(&from) {
            self.failed_versions.push(from.clone());
        }
        self.previous = None;
        self.boot.version = Some(to.clone());
        self.boot.failures = 0;
        self.fallback = Some(FallbackRecord {
            from,
            to,
            reason,
            at_ms: now_ms,
            acknowledged: false,
        });
        self.prune();
    }

    /// Zapisuje rozpoczętą próbę startu.
    pub fn begin_attempt(&mut self, id: String, version: AppVersion, now_ms: u64) {
        self.boot.attempts.push(Attempt {
            id,
            version,
            started_at_ms: now_ms,
            status: AttemptStatus::Pending,
            finished_at_ms: None,
        });
        self.prune();
    }

    /// Próby `pending` starsze niż `timeout_ms` (launcher został przerwany albo program
    /// wisi) → `timed-out` i awaria. Czas „z przyszłości” (cofnięty zegar) też.
    pub fn expire_stale(&mut self, now_ms: u64, timeout_ms: u64) {
        let mut failed = Vec::new();
        for a in &mut self.boot.attempts {
            let age = now_ms.saturating_sub(a.started_at_ms);
            let future = a.started_at_ms > now_ms.saturating_add(timeout_ms);
            if a.status == AttemptStatus::Pending && (age >= timeout_ms || future) {
                a.status = AttemptStatus::TimedOut;
                a.finished_at_ms = Some(now_ms);
                failed.push(a.version.clone());
            }
        }
        for v in failed {
            self.record_failure(&v);
        }
    }

    /// Kończy próbę (tylko gdy wciąż `pending` – program mógł ją w międzyczasie
    /// potwierdzić). `crashed`/`timed-out` liczą się jako awaria. Zwraca, czy zmieniono.
    pub fn finish_attempt(&mut self, id: &str, status: AttemptStatus, now_ms: u64) -> bool {
        let Some(a) = self
            .boot
            .attempts
            .iter_mut()
            .find(|a| a.id == id && a.status == AttemptStatus::Pending)
        else {
            return false;
        };
        a.status = status;
        a.finished_at_ms = Some(now_ms);
        let version = a.version.clone();
        if matches!(status, AttemptStatus::Crashed | AttemptStatus::TimedOut) {
            self.record_failure(&version);
        }
        true
    }

    /// Status próby o danym identyfikatorze.
    pub fn attempt_status(&self, id: &str) -> Option<AttemptStatus> {
        self.boot
            .attempts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.status)
    }

    /// Program potwierdza start. Potwierdzenie aktywnej wersji zeruje licznik awarii
    /// – także spóźnione (po `timed-out`) i bez identyfikatora (program uruchomiony
    /// z pominięciem launchera).
    pub fn confirm(
        &mut self,
        id: Option<&str>,
        version: &AppVersion,
        now_ms: u64,
    ) -> ConfirmOutcome {
        let mut attempt_found = false;
        if let Some(id) = id {
            if let Some(a) = self.boot.attempts.iter_mut().find(|a| a.id == id) {
                attempt_found = true;
                a.status = AttemptStatus::Confirmed;
                a.finished_at_ms = Some(now_ms);
            }
        }
        let is_active = *version == self.active;
        if is_active {
            self.boot.version = Some(version.clone());
            self.boot.failures = 0;
            self.boot.last_good = Some(version.clone());
        }
        ConfirmOutcome {
            attempt_found,
            is_active,
        }
    }

    /// Awaria startu wersji (liczy się tylko dla aktywnej).
    pub fn record_failure(&mut self, version: &AppVersion) {
        if *version != self.active {
            return;
        }
        if self.boot.version.as_ref() != Some(&self.active) {
            self.boot.version = Some(self.active.clone());
            self.boot.failures = 0;
        }
        self.boot.failures = self.boot.failures.saturating_add(1);
    }

    /// Dla tp-update: nowa wersja staje się aktywną, dotychczasowa poprzednią. Usuwa
    /// `new` z `failed_versions` (świadoma instalacja). `pinned` ustawia wywołujący.
    pub fn activate(&mut self, new: AppVersion) {
        if new == self.active {
            return;
        }
        let old = std::mem::replace(&mut self.active, new.clone());
        self.previous = Some(old);
        self.failed_versions.retain(|v| *v != new);
        self.boot.version = Some(new);
        self.boot.failures = 0;
    }

    /// Dla „Wróć do poprzedniej wersji” (PLAN.md §4.3): `active` ↔ `previous`,
    /// `pinned = true`. Snapshot bazy przywraca program.
    pub fn roll_back_to_previous(&mut self) -> Result<(), StateError> {
        let prev = self.previous.take().ok_or(StateError::NoPreviousVersion)?;
        let old = std::mem::replace(&mut self.active, prev.clone());
        self.previous = Some(old);
        self.pinned = true;
        self.boot.version = Some(prev);
        self.boot.failures = 0;
        Ok(())
    }

    /// Program pokazał komunikat o powrocie.
    pub fn acknowledge_fallback(&mut self) {
        if let Some(f) = &mut self.fallback {
            f.acknowledged = true;
        }
    }

    /// Ogranicza listy do stałych rozmiarów (plik nie rośnie bez końca).
    fn prune(&mut self) {
        let attempts = &mut self.boot.attempts;
        while attempts.len() > MAX_ATTEMPTS_KEPT {
            // Najpierw najstarsza zakończona; gdy same `pending` – najstarsza.
            let idx = attempts
                .iter()
                .position(|a| a.status != AttemptStatus::Pending)
                .unwrap_or(0);
            attempts.remove(idx);
        }
        let excess = self.failed_versions.len().saturating_sub(MAX_FAILED_KEPT);
        self.failed_versions.drain(..excess);
    }
}

fn lenient<T: serde::de::DeserializeOwned>(
    map: &Map<String, Value>,
    key: &'static str,
    issues: &mut Vec<StateIssue>,
) -> Option<T> {
    match map.get(key) {
        None | Some(Value::Null) => None,
        Some(v) => match serde_json::from_value(v.clone()) {
            Ok(t) => Some(t),
            Err(_) => {
                issues.push(StateIssue::InvalidField(key));
                None
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    fn parse(s: &str) -> (CurrentState, Vec<StateIssue>) {
        CurrentState::from_json(s.as_bytes()).unwrap()
    }

    #[test]
    fn minimalny_plik_instalatora() {
        let (s, issues) = parse(r#"{"active":"1.0.0"}"#);
        assert!(issues.is_empty());
        assert_eq!(s.format, 1);
        assert_eq!(s.active, v("1.0.0"));
        assert_eq!(s.previous, None);
        assert!(!s.pinned);
        // Z BOM i jawnymi null-ami (Inno Setup).
        let (s, _) = CurrentState::from_json(
            b"\xEF\xBB\xBF{\"format\":1,\"active\":\"1.0.0\",\"previous\":null,\"pinned\":false}",
        )
        .unwrap();
        assert_eq!(s.active, v("1.0.0"));
    }

    #[test]
    fn zapis_i_odczyt_z_nieznanymi_polami() {
        let (mut s, _) = parse(
            r#"{"format":1,"active":"1.3.0","previous":"1.2.1","pinned":true,
                "future_field":{"x":[1,2]},"other":"y"}"#,
        );
        s.begin_attempt("a".into(), v("1.3.0"), 10);
        s.apply_fallback(v("1.2.1"), FallbackReason::Crashed, 20);
        let bytes = s.to_json();
        let (back, issues) = CurrentState::from_json(&bytes).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(back, s);
        assert_eq!(back.extra["future_field"]["x"][1], 2);
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("{\n  \"format\": 1,\n  \"active\": \"1.2.1\""));
    }

    #[test]
    fn uszkodzone_pola_pomocnicze_sa_pomijane() {
        let (s, issues) = parse(
            r#"{"active":"1.3.0","previous":"..\\x","pinned":"tak",
                "failed_versions":["1.4.0", 5, "1.4.0"],"boot":{"failures":"dwa"},
                "fallback":{"from":"1"}}"#,
        );
        assert_eq!(s.active, v("1.3.0"));
        assert_eq!(s.previous, None);
        assert!(!s.pinned);
        assert_eq!(s.failed_versions, vec![v("1.4.0")]);
        assert_eq!(s.boot, BootState::default());
        assert_eq!(s.fallback, None);
        assert_eq!(issues.len(), 5, "{issues:?}");

        let (s, issues) = parse(r#"{"active":"1.3.0","previous":"1.3.0"}"#);
        assert_eq!(s.previous, None);
        assert_eq!(issues, vec![StateIssue::PreviousEqualsActive]);
    }

    #[test]
    fn uszkodzony_plik() {
        for bad in [
            "",
            "   ",
            "{",
            "[]",
            "\"1.0.0\"",
            "{}",
            r#"{"active":null}"#,
            r#"{"active":"..\\..\\Windows\\System32"}"#,
            r#"{"active":"1.0"}"#,
            r#"{"active":"1.0.0","format":"1"}"#,
            r#"{"active":"1.0.0","format":0}"#,
        ] {
            assert!(
                matches!(
                    CurrentState::from_json(bad.as_bytes()),
                    Err(ParseError::Corrupt(_))
                ),
                "{bad:?}"
            );
        }
        assert!(CurrentState::from_json(&[0xFF, 0xFE, 0x00]).is_err());
    }

    #[test]
    fn nowszy_format_jest_czytany() {
        let (s, _) = parse(r#"{"format":7,"active":"3.0.0","previous":"2.0.0","new":1}"#);
        assert!(s.is_newer_format());
        assert_eq!(s.active, v("3.0.0"));
        assert_eq!(s.previous, Some(v("2.0.0")));
    }

    #[test]
    fn nieznany_status_proby_z_nowszej_wersji() {
        let (s, issues) = parse(
            r#"{"active":"1.0.0","boot":{"attempts":[{"id":"x","version":"1.0.0",
                "started_at_ms":1,"status":"warming-up"}]}}"#,
        );
        assert!(issues.is_empty());
        assert_eq!(s.boot.attempts[0].status, AttemptStatus::Unknown);
    }

    fn installed(list: &[&str]) -> Vec<AppVersion> {
        list.iter().map(|s| v(s)).collect()
    }

    #[test]
    fn decyzja_normalny_start() {
        let s = CurrentState::new(v("1.3.0"), Some(v("1.2.1")));
        let inst = installed(&["1.2.1", "1.3.0"]);
        assert_eq!(s.decide(&inst, 2), Decision::Launch(v("1.3.0")));
    }

    #[test]
    fn decyzja_po_dwoch_awariach_powrot() {
        let mut s = CurrentState::new(v("1.3.0"), Some(v("1.2.1")));
        let inst = installed(&["1.2.1", "1.3.0"]);
        s.record_failure(&v("1.3.0"));
        assert_eq!(s.decide(&inst, 2), Decision::Launch(v("1.3.0")));
        s.record_failure(&v("1.3.0"));
        assert_eq!(
            s.decide(&inst, 2),
            Decision::Fallback {
                to: v("1.2.1"),
                reason: FallbackReason::Crashed
            }
        );
        s.apply_fallback(v("1.2.1"), FallbackReason::Crashed, 5);
        assert_eq!(s.active, v("1.2.1"));
        assert_eq!(s.previous, None);
        assert_eq!(s.failed_versions, vec![v("1.3.0")]);
        assert_eq!(s.failures_of_active(), 0);
        let fb = s.fallback.clone().unwrap();
        assert_eq!(
            (fb.from, fb.to, fb.reason),
            (v("1.3.0"), v("1.2.1"), FallbackReason::Crashed)
        );

        // Bez pętli: awarie poprzedniej nie wracają do zepsutej.
        s.record_failure(&v("1.2.1"));
        s.record_failure(&v("1.2.1"));
        s.record_failure(&v("1.2.1"));
        assert_eq!(s.decide(&inst, 2), Decision::Launch(v("1.2.1")));
        // Nawet gdyby ktoś wpisał zepsutą jako previous.
        s.previous = Some(v("1.3.0"));
        assert_eq!(s.decide(&inst, 2), Decision::Launch(v("1.2.1")));
    }

    #[test]
    fn decyzja_brak_aktywnej() {
        let s = CurrentState::new(v("1.3.0"), Some(v("1.2.1")));
        assert_eq!(
            s.decide(&installed(&["1.2.1"]), 2),
            Decision::Fallback {
                to: v("1.2.1"),
                reason: FallbackReason::Missing
            }
        );
        // Bez previous – najnowsza zainstalowana nieporzucona.
        let mut s = CurrentState::new(v("1.3.0"), None);
        s.failed_versions.push(v("1.2.5"));
        assert_eq!(
            s.decide(&installed(&["1.1.0", "1.2.5"]), 2),
            Decision::Fallback {
                to: v("1.1.0"),
                reason: FallbackReason::Missing
            }
        );
        // Same porzucone – w ostateczności najnowsza.
        assert_eq!(
            s.decide(&installed(&["1.2.5"]), 2),
            Decision::Fallback {
                to: v("1.2.5"),
                reason: FallbackReason::Missing
            }
        );
        assert_eq!(s.decide(&[], 2), Decision::NothingInstalled);
        // Powrót z powodu braku nie oznacza wersji jako zepsutej.
        let mut s = CurrentState::new(v("1.3.0"), Some(v("1.2.1")));
        s.apply_fallback(v("1.2.1"), FallbackReason::Missing, 1);
        assert!(s.failed_versions.is_empty());
    }

    #[test]
    fn decyzja_previous_porzucona_albo_brak() {
        let mut s = CurrentState::new(v("1.3.0"), Some(v("1.2.1")));
        s.boot.version = Some(v("1.3.0"));
        s.boot.failures = 5;
        s.failed_versions.push(v("1.2.1"));
        let inst = installed(&["1.2.1", "1.3.0"]);
        assert_eq!(s.decide(&inst, 2), Decision::Launch(v("1.3.0")));
        s.failed_versions.clear();
        assert_eq!(
            s.decide(&installed(&["1.3.0"]), 2),
            Decision::Launch(v("1.3.0"))
        );
    }

    #[test]
    fn licznik_dotyczy_tylko_aktywnej() {
        let mut s = CurrentState::new(v("1.3.0"), Some(v("1.2.1")));
        s.record_failure(&v("1.2.1"));
        assert_eq!(s.failures_of_active(), 0);
        s.record_failure(&v("1.3.0"));
        assert_eq!(s.failures_of_active(), 1);
        // tp-update zmienia active – licznik starej wersji nie przechodzi.
        s.activate(v("1.4.0"));
        assert_eq!(s.failures_of_active(), 0);
        assert_eq!(s.previous, Some(v("1.3.0")));
    }

    #[test]
    fn potwierdzenie_zeruje_takze_spoznione() {
        let mut s = CurrentState::new(v("1.3.0"), None);
        s.begin_attempt("a".into(), v("1.3.0"), 1_000);
        s.expire_stale(20_000, 15_000);
        assert_eq!(s.attempt_status("a"), Some(AttemptStatus::TimedOut));
        assert_eq!(s.failures_of_active(), 1);
        let out = s.confirm(Some("a"), &v("1.3.0"), 21_000);
        assert!(out.attempt_found && out.is_active);
        assert_eq!(s.attempt_status("a"), Some(AttemptStatus::Confirmed));
        assert_eq!(s.failures_of_active(), 0);
        assert_eq!(s.boot.last_good, Some(v("1.3.0")));
        // Bez identyfikatora (start z pominięciem launchera).
        s.record_failure(&v("1.3.0"));
        let out = s.confirm(None, &v("1.3.0"), 22_000);
        assert!(!out.attempt_found && out.is_active);
        assert_eq!(s.failures_of_active(), 0);
        // Wersja nieaktywna nie zeruje licznika aktywnej.
        s.record_failure(&v("1.3.0"));
        assert!(!s.confirm(None, &v("1.2.0"), 1).is_active);
        assert_eq!(s.failures_of_active(), 1);
    }

    #[test]
    fn zakonczenie_proby_po_potwierdzeniu_nie_liczy_awarii() {
        let mut s = CurrentState::new(v("1.3.0"), None);
        s.begin_attempt("a".into(), v("1.3.0"), 1);
        s.confirm(Some("a"), &v("1.3.0"), 2);
        assert!(!s.finish_attempt("a", AttemptStatus::Crashed, 3));
        assert_eq!(s.failures_of_active(), 0);
        s.begin_attempt("b".into(), v("1.3.0"), 4);
        assert!(s.finish_attempt("b", AttemptStatus::Exited, 5));
        assert_eq!(s.failures_of_active(), 0);
        s.begin_attempt("c".into(), v("1.3.0"), 6);
        assert!(s.finish_attempt("c", AttemptStatus::Crashed, 7));
        assert_eq!(s.failures_of_active(), 1);
    }

    #[test]
    fn swieze_proby_rownolegle_nie_sa_awaria() {
        let mut s = CurrentState::new(v("1.3.0"), None);
        s.begin_attempt("a".into(), v("1.3.0"), 1_000);
        s.begin_attempt("b".into(), v("1.3.0"), 3_000);
        s.expire_stale(5_000, 15_000);
        assert_eq!(s.failures_of_active(), 0);
        // Zegar cofnięty – próby „z przyszłości” (dalej niż limit) są przeterminowane.
        s.expire_stale(0, 500);
        assert_eq!(s.failures_of_active(), 2);
    }

    #[test]
    fn listy_sa_przycinane() {
        let mut s = CurrentState::new(v("1.0.0"), None);
        for i in 0..40 {
            s.begin_attempt(format!("p{i}"), v("1.0.0"), i);
            if i % 2 == 0 {
                s.finish_attempt(&format!("p{i}"), AttemptStatus::Exited, i);
            }
        }
        assert_eq!(s.boot.attempts.len(), MAX_ATTEMPTS_KEPT);
        assert_eq!(s.boot.attempts.last().unwrap().id, "p39");
        for i in 0..20 {
            s.active = v(&format!("1.{i}.0"));
            s.apply_fallback(v("0.1.0"), FallbackReason::Crashed, 0);
        }
        assert_eq!(s.failed_versions.len(), MAX_FAILED_KEPT);
        assert_eq!(s.failed_versions.last(), Some(&v("1.19.0")));
    }

    #[test]
    fn rollback_i_aktywacja() {
        let mut s = CurrentState::new(v("1.3.0"), Some(v("1.2.1")));
        s.roll_back_to_previous().unwrap();
        assert_eq!(
            (s.active.clone(), s.previous.clone(), s.pinned),
            (v("1.2.1"), Some(v("1.3.0")), true)
        );
        let mut n = CurrentState::new(v("1.0.0"), None);
        assert_eq!(
            n.roll_back_to_previous(),
            Err(StateError::NoPreviousVersion)
        );
        n.failed_versions.push(v("1.1.0"));
        n.activate(v("1.1.0"));
        assert!(n.failed_versions.is_empty());
        assert_eq!(n.retained_versions(), vec![v("1.1.0"), v("1.0.0")]);
        n.activate(v("1.1.0"));
        assert_eq!(n.previous, Some(v("1.0.0")));
    }

    #[test]
    fn odbudowa_ze_skanu() {
        let s =
            CurrentState::rebuilt_from(&installed(&["1.0.0", "1.2.0", "1.1.0", "1.2.0"])).unwrap();
        assert_eq!((s.active, s.previous), (v("1.2.0"), Some(v("1.1.0"))));
        let s = CurrentState::rebuilt_from(&installed(&["1.0.0"])).unwrap();
        assert_eq!(s.previous, None);
        assert!(CurrentState::rebuilt_from(&[]).is_none());
    }
}
