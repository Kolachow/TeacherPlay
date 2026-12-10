//! Numer wersji programu, który jest jednocześnie nazwą katalogu w `versions\`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Najdłuższy dopuszczalny zapis wersji (ochrona przed śmieciami w `current.json`).
pub const MAX_VERSION_LEN: usize = 64;

/// Wersja w formacie SemVer `X.Y.Z` albo `X.Y.Z-pre` (np. `1.3.0`, `1.4.0-beta.1`).
///
/// Zapis jest jednocześnie nazwą katalogu `versions\<wersja>\`, dlatego parser jest
/// ścisły: bez prefiksu `v`, bez spacji, bez metadanych budowania (`+…`) i bez znaków
/// spoza SemVer – nazwa nie może być ścieżką (`..\`, `C:`), więc wartość z pliku nie
/// wyprowadzi launchera poza katalog `versions\`. Porządek zgodny z SemVer
/// (`1.4.0-beta.1 < 1.4.0`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AppVersion(semver::Version);

/// Nieprawidłowy zapis wersji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidVersion(pub String);

impl fmt::Display for InvalidVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "nieprawidłowa wersja: {:?}", self.0)
    }
}

impl std::error::Error for InvalidVersion {}

impl AppVersion {
    /// Wersja z nazwy znacznika wydania GitHub (`v1.3.0` albo `1.3.0`).
    pub fn parse_tag(tag: &str) -> Result<Self, InvalidVersion> {
        let s = tag
            .strip_prefix('v')
            .or_else(|| tag.strip_prefix('V'))
            .unwrap_or(tag);
        s.parse()
    }

    /// Nazwa katalogu w `versions\` (to samo co `to_string()`).
    pub fn dir_name(&self) -> String {
        self.0.to_string()
    }

    pub fn semver(&self) -> &semver::Version {
        &self.0
    }

    /// Czy to wydanie testowe (`-beta` itd.).
    pub fn is_prerelease(&self) -> bool {
        !self.0.pre.is_empty()
    }
}

impl FromStr for AppVersion {
    type Err = InvalidVersion;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || InvalidVersion(s.chars().take(MAX_VERSION_LEN).collect());
        if s.is_empty() || s.len() > MAX_VERSION_LEN {
            return Err(bad());
        }
        // Tylko znaki SemVer; reszta (ukośniki, dwukropki, spacje) odpada od razu.
        if !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        {
            return Err(bad());
        }
        let v = semver::Version::parse(s).map_err(|_| bad())?;
        if !v.build.is_empty() {
            return Err(bad());
        }
        Ok(AppVersion(v))
    }
}

impl fmt::Display for AppVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Serialize for AppVersion {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for AppVersion {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    #[test]
    fn poprawne_wersje() {
        for s in ["0.1.0", "1.2.3", "10.20.30", "1.4.0-beta.1", "2.0.0-rc-1"] {
            assert_eq!(v(s).to_string(), s);
            assert_eq!(v(s).dir_name(), s);
        }
        assert!(v("1.4.0-beta.1").is_prerelease());
        assert!(!v("1.4.0").is_prerelease());
    }

    #[test]
    fn odrzuca_sciezki_i_smieci() {
        for s in [
            "",
            "1.2",
            "v1.2.3",
            " 1.2.3",
            "1.2.3 ",
            "1.2.3+build",
            "..\\..\\Windows",
            "../1.2.3",
            "1.2.3/..",
            "C:\\x",
            "1.2.3\\..\\..",
            "01.2.3",
            "1.2.3-",
            "1.2.3-é",
        ] {
            assert!(s.parse::<AppVersion>().is_err(), "{s:?}");
        }
        assert!("1.0.0-".repeat(20).parse::<AppVersion>().is_err());
    }

    #[test]
    fn porzadek_semver() {
        assert!(v("1.2.10") > v("1.2.9"));
        assert!(v("1.4.0-beta.1") < v("1.4.0"));
        assert!(v("1.4.0-beta.2") > v("1.4.0-beta.1"));
        assert!(v("2.0.0") > v("1.99.99"));
    }

    #[test]
    fn znacznik_wydania() {
        assert_eq!(AppVersion::parse_tag("v1.3.0").unwrap(), v("1.3.0"));
        assert_eq!(AppVersion::parse_tag("1.3.0").unwrap(), v("1.3.0"));
        assert!(AppVersion::parse_tag("vv1.3.0").is_err());
    }

    #[test]
    fn serde_jako_tekst() {
        let j = serde_json::to_string(&v("1.2.3")).unwrap();
        assert_eq!(j, "\"1.2.3\"");
        assert_eq!(serde_json::from_str::<AppVersion>(&j).unwrap(), v("1.2.3"));
        assert!(serde_json::from_str::<AppVersion>("\"..\\\\x\"").is_err());
    }
}
