//! Wydania na GitHubie: `GET /repos/<owner>/<repo>/releases/latest` i pliki wydania.
//!
//! Z odpowiedzi API brane są tylko: znacznik (`tag_name` = `vX.Y.Z`), flagi
//! `draft`/`prerelease` i rozmiary dwóch plików. Adresy pobierania program buduje sam
//! (`<download_base>/<owner>/<repo>/releases/download/<tag>/<nazwa>`), nie z odpowiedzi.

use serde::Deserialize;
use tp_launcher::AppVersion;

use crate::config::UpdateConfig;
use crate::error::UpdateError;

/// Lista sum kontrolnych wydania (format `sha256sum`).
pub const MANIFEST_NAME: &str = "SHA256SUMS";
/// Typ treści zapytania do API.
pub const API_ACCEPT: &str = "application/vnd.github+json";
pub const API_VERSION: &str = "2022-11-28";

/// Archiwum programu danej wersji: `teacherplay-app-<wersja>.zip`.
pub fn archive_name(v: &AppVersion) -> String {
    format!("teacherplay-app-{v}.zip")
}

/// Plik wydania.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    /// Rozmiar podany przez GitHub (pobrany plik musi go mieć).
    pub size: u64,
    pub url: String,
}

/// Najnowsze wydanie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: AppVersion,
    pub tag: String,
    pub archive: Asset,
    pub manifest: Asset,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    size: u64,
    #[serde(default)]
    state: Option<String>,
}

/// Adres zapytania o najnowsze wydanie.
pub fn latest_url(cfg: &UpdateConfig) -> Result<String, UpdateError> {
    check_slug(&cfg.owner)?;
    check_slug(&cfg.repo)?;
    Ok(format!(
        "{}/repos/{}/{}/releases/latest",
        cfg.api_base.trim_end_matches('/'),
        cfg.owner,
        cfg.repo
    ))
}

/// Odpowiedź API → wydanie do zainstalowania; `None` = brak wydania stabilnego
/// (szkic, wersja testowa).
pub fn parse_latest(json: &[u8], cfg: &UpdateConfig) -> Result<Option<ReleaseInfo>, UpdateError> {
    let rel: ApiRelease = serde_json::from_slice(json)
        .map_err(|e| UpdateError::InvalidRelease(format!("JSON: {e}")))?;
    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    let tag = rel.tag_name;
    let version = AppVersion::parse_tag(&tag)
        .map_err(|_| UpdateError::InvalidRelease(format!("znacznik {tag:?}")))?;
    // Znacznik trafia do adresu: dokładnie `vX.Y.Z` albo `X.Y.Z` (znaki SemVer).
    if tag != format!("v{version}") && tag != version.to_string() {
        return Err(UpdateError::InvalidRelease(format!("znacznik {tag:?}")));
    }
    if version.is_prerelease() {
        return Ok(None);
    }
    let base = format!(
        "{}/{}/{}/releases/download/{}",
        cfg.download_base.trim_end_matches('/'),
        cfg.owner,
        cfg.repo,
        tag
    );
    let find = |name: &str, limit: u64, what: &'static str| -> Result<Asset, UpdateError> {
        let a = rel
            .assets
            .iter()
            .find(|a| a.name == name)
            .ok_or_else(|| UpdateError::InvalidRelease(format!("brak pliku {name}")))?;
        if a.state.as_deref().is_some_and(|s| s != "uploaded") {
            return Err(UpdateError::InvalidRelease(format!(
                "plik {name} niegotowy"
            )));
        }
        if a.size == 0 {
            return Err(UpdateError::InvalidRelease(format!("pusty plik {name}")));
        }
        if a.size > limit {
            return Err(UpdateError::TooLarge { what, limit });
        }
        Ok(Asset {
            name: name.to_string(),
            size: a.size,
            url: format!("{base}/{name}"),
        })
    };
    let archive = find(
        &archive_name(&version),
        cfg.limits.max_archive_bytes,
        "archiwum",
    )?;
    let manifest = find(MANIFEST_NAME, cfg.limits.max_manifest_bytes, "SHA256SUMS")?;
    Ok(Some(ReleaseInfo {
        version,
        tag,
        archive,
        manifest,
    }))
}

fn check_slug(s: &str) -> Result<(), UpdateError> {
    let ok = !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !s.starts_with('.');
    if ok {
        Ok(())
    } else {
        Err(UpdateError::InvalidRelease(format!("repozytorium {s:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> UpdateConfig {
        UpdateConfig::github("1.0.0".parse().unwrap())
    }

    fn json(tag: &str, extra: &str, assets: &[(&str, u64)]) -> Vec<u8> {
        let a: Vec<String> = assets
            .iter()
            .map(|(n, s)| format!(r#"{{"name":"{n}","size":{s},"state":"uploaded","browser_download_url":"https://evil.example/{n}"}}"#))
            .collect();
        format!(
            r#"{{"tag_name":"{tag}","name":"x","body":"y"{extra},"assets":[{}]}}"#,
            a.join(",")
        )
        .into_bytes()
    }

    #[test]
    fn najnowsze_wydanie() {
        let j = json(
            "v1.3.0",
            "",
            &[
                ("teacherplay-app-1.3.0.zip", 5000),
                ("SHA256SUMS", 200),
                ("TeacherPlay-setup-1.3.0.exe", 9),
            ],
        );
        let r = parse_latest(&j, &cfg()).unwrap().unwrap();
        assert_eq!(r.version.to_string(), "1.3.0");
        assert_eq!(r.tag, "v1.3.0");
        assert_eq!(r.archive.size, 5000);
        // Adres budowany przez program, nie z odpowiedzi.
        assert_eq!(
            r.archive.url,
            "https://github.com/Kolachow/TeacherPlay/releases/download/v1.3.0/teacherplay-app-1.3.0.zip"
        );
        assert_eq!(
            r.manifest.url,
            "https://github.com/Kolachow/TeacherPlay/releases/download/v1.3.0/SHA256SUMS"
        );
        assert_eq!(
            latest_url(&cfg()).unwrap(),
            "https://api.github.com/repos/Kolachow/TeacherPlay/releases/latest"
        );
    }

    #[test]
    fn szkic_i_wersja_testowa_pomijane() {
        let assets = [("teacherplay-app-1.3.0.zip", 5), ("SHA256SUMS", 5)];
        assert_eq!(
            parse_latest(&json("v1.3.0", r#","draft":true"#, &assets), &cfg()).unwrap(),
            None
        );
        assert_eq!(
            parse_latest(&json("v1.3.0", r#","prerelease":true"#, &assets), &cfg()).unwrap(),
            None
        );
        let pre = [("teacherplay-app-1.4.0-beta.1.zip", 5), ("SHA256SUMS", 5)];
        assert_eq!(
            parse_latest(&json("v1.4.0-beta.1", "", &pre), &cfg()).unwrap(),
            None
        );
    }

    #[test]
    fn bledne_wydania() {
        let ok_assets = [("teacherplay-app-1.3.0.zip", 5), ("SHA256SUMS", 5)];
        for tag in [
            "1.3",
            "v1.3.0/../../x",
            "v1.3.0+build",
            "release-1.3.0",
            "v01.3.0",
            "V1.3.0",
        ] {
            assert!(
                matches!(
                    parse_latest(&json(tag, "", &ok_assets), &cfg()),
                    Err(UpdateError::InvalidRelease(_))
                ),
                "{tag}"
            );
        }
        // Archiwum innej wersji (np. stary plik pod nowym znacznikiem) – brak pliku.
        let other = [("teacherplay-app-1.2.0.zip", 5), ("SHA256SUMS", 5)];
        assert!(matches!(
            parse_latest(&json("v1.3.0", "", &other), &cfg()),
            Err(UpdateError::InvalidRelease(_))
        ));
        let no_sums = [("teacherplay-app-1.3.0.zip", 5)];
        assert!(parse_latest(&json("v1.3.0", "", &no_sums), &cfg()).is_err());
        let huge = [("teacherplay-app-1.3.0.zip", 1 << 40), ("SHA256SUMS", 5)];
        assert!(matches!(
            parse_latest(&json("v1.3.0", "", &huge), &cfg()),
            Err(UpdateError::TooLarge { .. })
        ));
        let empty = [("teacherplay-app-1.3.0.zip", 0), ("SHA256SUMS", 5)];
        assert!(parse_latest(&json("v1.3.0", "", &empty), &cfg()).is_err());
        assert!(parse_latest(b"<html>", &cfg()).is_err());
        let mut c = cfg();
        c.owner = "../x".into();
        assert!(latest_url(&c).is_err());
    }
}
