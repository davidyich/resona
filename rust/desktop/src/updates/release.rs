//! GitHub's release feed is untrusted. Never accept a server-supplied path,
//! and never silently switch to a previous release when a package is missing.
use super::{Issue, Result};
use crate::{profile::PRODUCT, style::Language};
use semver::Version;
use serde_json::Value;
use std::sync::LazyLock;
use url::Url;

pub(super) const TEST: bool = cfg!(feature = "test-channel");
pub(super) const TAG_PREFIX: &str = "rust-v";
#[cfg(feature = "test-channel")]
pub(super) const REPO: &str = "davidyich/resona-work";
#[cfg(not(feature = "test-channel"))]
pub(super) const REPO: &str = "davidyich/resona";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Platform {
    Zip,
    Exe,
    Dmg,
}

impl Platform {
    pub(super) fn installation(exe: &std::path::Path) -> Option<&std::path::Path> {
        let dir = exe.parent()?;
        let marker = if TEST { ".gpui-Test" } else { ".gpui-Stable" };
        let other = if TEST { ".gpui-Stable" } else { ".gpui-Test" };
        (dir.is_absolute()
            && exe.file_name()?.eq_ignore_ascii_case("resona.exe")
            && !dir.join(other).try_exists().ok()?
            && [dir.join(marker), dir.join("Uninstall.exe")]
                .iter()
                .all(|p| {
                    super::cache::regular(p)
                        .ok()
                        .flatten()
                        .is_some_and(|m| m.is_file())
                }))
        .then_some(dir)
    }
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            return Self::Dmg;
        }
        if std::env::current_exe()
            .ok()
            .is_some_and(|path| Self::installation(&path).is_some())
        {
            Self::Exe
        } else {
            Self::Zip
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Exe => "exe",
            Self::Dmg => "dmg",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "zip" => Some(Self::Zip),
            "exe" => Some(Self::Exe),
            "dmg" => Some(Self::Dmg),
            _ => None,
        }
    }
    pub fn name(self, version: &Version) -> String {
        let product = PRODUCT.replace(' ', "-");
        match self {
            Self::Zip => format!("{product}-{version}-win-x64.zip"),
            Self::Exe => format!("{product}-Setup-{version}-win-x64.exe"),
            Self::Dmg => format!("{product}-{version}-mac-arm64.dmg"),
        }
    }
}

pub(super) fn version(text: &str) -> Option<Version> {
    let parsed = Version::parse(text).ok()?;
    if !parsed.build.is_empty() || parsed.major.max(parsed.minor).max(parsed.patch) > 99_999_999 {
        return None;
    }
    if TEST {
        let beta = parsed.pre.as_str().strip_prefix("beta.")?;
        if !(1..=8).contains(&beta.len())
            || beta.starts_with('0')
            || !beta.bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
    } else if !parsed.pre.is_empty() {
        return None;
    }
    Some(parsed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Asset {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub digest: String,
}

impl Asset {
    pub fn parse(item: &Value, name: String) -> Option<Self> {
        if item["name"] != name {
            return None;
        }
        let id = item["id"]
            .as_u64()
            .filter(|n| (1..=9007199254740991).contains(n))?;
        let size = item["size"]
            .as_u64()
            .filter(|n| (1..=1 << 30).contains(n))?;
        let digest = item["digest"].as_str()?;
        if !is_hash(digest.strip_prefix("sha256:")?) {
            return None;
        }
        Some(Self {
            id,
            name,
            size,
            digest: digest.into(),
        })
    }
}
pub(super) fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Release {
    pub version: Version,
    pub preview: bool,
    pub notes: String,
    pub asset: Option<Asset>,
}

fn bounded(text: &str, n: usize) -> &str {
    if text.len() <= n {
        return text;
    }
    let mut count = 0;
    for (idx, c) in text.char_indices() {
        count += c.len_utf16();
        if count > n {
            return &text[..idx];
        }
    }
    text
}

pub(super) fn latest(data: &Value, platform: Platform) -> Result<Release> {
    let mut best: Option<Release> = None;
    for item in data.as_array().ok_or(Issue::Network)? {
        let Some(v) = item["tag_name"]
            .as_str()
            .and_then(|s| s.strip_prefix(TAG_PREFIX))
            .and_then(version)
        else {
            continue;
        };
        let preview = item["prerelease"] == true;
        if item["draft"] != false
            || item["prerelease"] != TEST
            || best.as_ref().is_some_and(|r| r.version >= v)
        {
            continue;
        }
        let name = platform.name(&v);
        let asset = item["assets"]
            .as_array()
            .and_then(|items| items.iter().find(|a| a["name"] == name))
            .filter(|a| a["state"] == "uploaded")
            .and_then(|a| Asset::parse(a, name));
        let notes = bounded(item["body"].as_str().unwrap_or_default(), 125000).into();
        best = Some(Release {
            version: v,
            preview,
            notes,
            asset,
        });
    }
    best.ok_or(Issue::Package)
}

pub(crate) fn notes(body: &str, lang: Language) -> String {
    static HEADING: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)^#{1,2}\s+(English|Русский|Russian)\s*#*\s*$").unwrap()
    });
    static TITLE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)^#+ Resona [^\n]*\n*").unwrap());
    let mut fenced = false;
    let mut selected = None;
    let mut lines = Vec::new();
    let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
    for line in normalized.split('\n') {
        let start = line.trim_start();
        if start.starts_with("~~~") || start.starts_with("\u{60}\u{60}\u{60}") {
            fenced = !fenced;
        }
        if !fenced && let Some(m) = HEADING.captures(line) {
            selected = Some(if m[1].eq_ignore_ascii_case("english") {
                Language::En
            } else {
                Language::Ru
            });
        } else if selected == Some(lang) {
            lines.push(line);
        }
    }
    let text = if selected.is_some() {
        lines.join("\n")
    } else {
        body.to_owned()
    };
    bounded(TITLE.replace(text.trim(), "").trim(), 12000).to_owned()
}

pub(super) fn safe_link(value: &str) -> bool {
    value.encode_utf16().count() <= 4096
        && !value
            .chars()
            .any(|c| c <= ' ' || c == '\u{7f}' || c == '\\')
        && Url::parse(value).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str() == Some("github.com")
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && (url.path() == "/davidyich/resona"
                    || url.path().starts_with("/davidyich/resona/"))
        })
}
