//! `SHA256SUMS` – manifest wydania w formacie `sha256sum`:
//!
//! ```text
//! <64 znaki hex>  teacherplay-app-1.3.0.zip
//! <64 znaki hex>  TeacherPlay-setup-1.3.0.exe
//! ```
//!
//! Jedna linia na plik: skrót (wielkość liter dowolna), spacja, opcjonalnie druga spacja
//! albo `*`, nazwa pliku. Puste linie i `#…` pomijane, CRLF i BOM dopuszczalne. Nazwa
//! archiwum zawiera wersję, więc manifest starego wydania nie pasuje do nowego (replay).

use std::collections::BTreeMap;

use crate::error::UpdateError;

const MAX_LINES: usize = 1000;
const MAX_NAME: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sha256Sums {
    entries: BTreeMap<String, [u8; 32]>,
}

impl Sha256Sums {
    pub fn parse(bytes: &[u8]) -> Result<Self, UpdateError> {
        let bad = |m: String| UpdateError::InvalidManifest(m);
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let text = std::str::from_utf8(bytes).map_err(|_| bad("nie UTF-8".into()))?;
        let mut entries = BTreeMap::new();
        for (i, line) in text.split('\n').enumerate() {
            if i >= MAX_LINES {
                return Err(bad("za dużo linii".into()));
            }
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let (hex, rest) = line
                .split_at_checked(64)
                .ok_or_else(|| bad(format!("linia {}", i + 1)))?;
            let hash = from_hex(hex).ok_or_else(|| bad(format!("linia {}: skrót", i + 1)))?;
            let rest = rest
                .strip_prefix(' ')
                .ok_or_else(|| bad(format!("linia {}", i + 1)))?;
            let name = rest
                .strip_prefix(' ')
                .or_else(|| rest.strip_prefix('*'))
                .unwrap_or(rest);
            if name.is_empty() || name.len() > MAX_NAME || name.chars().any(char::is_control) {
                return Err(bad(format!("linia {}: nazwa", i + 1)));
            }
            match entries.insert(name.to_string(), hash) {
                Some(prev) if prev != hash => {
                    return Err(bad(format!("dwa różne skróty dla {name}")));
                }
                _ => {}
            }
        }
        Ok(Sha256Sums { entries })
    }

    /// Skrót pliku o dokładnie tej nazwie.
    pub fn get(&self, name: &str) -> Option<&[u8; 32]> {
        self.entries.get(name)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}

pub fn from_hex(s: &str) -> Option<[u8; 32]> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let nib = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = (nib(b[2 * i])? << 4) | nib(b[2 * i + 1])?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H1: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const H2: &str = "FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210";

    #[test]
    fn poprawny_manifest() {
        let text = format!(
            "\u{FEFF}# TeacherPlay 1.3.0\r\n{H1}  teacherplay-app-1.3.0.zip\r\n{H2} *TeacherPlay-setup-1.3.0.exe\r\n\r\n{H1} single.zip\n"
        );
        let m = Sha256Sums::parse(text.as_bytes()).unwrap();
        assert_eq!(m.len(), 3);
        assert_eq!(to_hex(m.get("teacherplay-app-1.3.0.zip").unwrap()), H1);
        assert_eq!(
            to_hex(m.get("TeacherPlay-setup-1.3.0.exe").unwrap()),
            H2.to_lowercase()
        );
        assert!(m.get("single.zip").is_some());
        assert!(m.get("teacherplay-app-1.2.0.zip").is_none());
        assert!(m.get("TEACHERPLAY-APP-1.3.0.ZIP").is_none());
    }

    #[test]
    fn bledne_manifesty() {
        for bad in [
            format!("{}  x.zip", &H1[..63]),
            format!("{}g  x.zip", &H1[..63]),
            format!("{H1}x.zip"),
            format!("{H1}  "),
            format!("{H1}  a\u{7}b"),
            format!("{H1}  x.zip\n{H2}  x.zip"),
        ] {
            assert!(Sha256Sums::parse(bad.as_bytes()).is_err(), "{bad:?}");
        }
        assert!(Sha256Sums::parse(&[0xFF, 0xFE]).is_err());
        // Ten sam wpis dwa razy z tym samym skrótem – w porządku.
        let dup = format!("{H1}  x.zip\n{H1}  x.zip");
        assert_eq!(Sha256Sums::parse(dup.as_bytes()).unwrap().len(), 1);
        assert!(Sha256Sums::parse(b"").unwrap().is_empty());
    }
}
