//! `mod.json` (docs/spec/mod-json.md) and the checks on one mod by itself.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SPEC: u32 = 1;
pub const KINDS: &[&str] = &["script", "plugin", "framework", "data", "asset"];
pub const FRAMEWORKS: &[&str] = &["native", "scripthook-vi", "vise", "vicehook", "vicerpf"];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Framework {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// `port` in mod.json: features the port must have for the mod to work
/// fully, such as `phone-media` (an app drawn on the in-game phone).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PortNeeds {
    #[serde(default)]
    pub needs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Release {
    pub url: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModJson {
    pub spec: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<Framework>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default)]
    pub builds: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub requires: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_after: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_before: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Release>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
    /// What the mod needs the port itself to do (docs/spec/ports.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<PortNeeds>,
    /// Frameworks this mod is, by id and version (kind "framework").
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provides: BTreeMap<String, String>,
}

/// A mod folder as found on disk.
#[derive(Debug, Clone)]
pub struct Found {
    /// The folder name (should equal the id).
    pub folder: String,
    pub dir: PathBuf,
    pub disabled: bool,
    /// Parsed manifest, or why it could not be read.
    pub manifest: Result<ModJson, String>,
}

impl Found {
    pub fn id(&self) -> &str {
        self.manifest.as_ref().map(|m| m.id.as_str()).unwrap_or(&self.folder)
    }
}

pub fn read_manifest(dir: &Path) -> Result<ModJson, String> {
    let path = dir.join("mod.json");
    let text = std::fs::read_to_string(&path).map_err(|_| "no mod.json in its folder".to_string())?;
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text).map_err(|e| format!("mod.json is not valid: {e}"))
}

pub fn valid_id(id: &str) -> bool {
    let mut parts = id.split('.');
    let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ok(a) && ok(b)
}

/// Problems with one mod on its own (no other mods, no game). Empty = fine.
pub fn validate(m: &ModJson, dir: &Path, folder: Option<&str>) -> Vec<String> {
    let mut p = Vec::new();
    if m.spec != SPEC {
        p.push(format!("spec is {}, this tool reads spec {SPEC}", m.spec));
    }
    if !valid_id(&m.id) {
        p.push(format!("id \"{}\" must be <author>.<name>, lowercase a-z 0-9 -, one dot", m.id));
    }
    if let Some(f) = folder {
        if f != m.id {
            p.push(format!("folder is \"{f}\" but id is \"{}\": rename the folder to the id", m.id));
        }
    }
    for (field, v) in [("name", &m.name), ("license", &m.license)] {
        if v.trim().is_empty() {
            p.push(format!("{field} is empty"));
        }
    }
    if m.authors.is_empty() {
        p.push("authors is empty".into());
    }
    if semver::Version::parse(&m.version).is_err() {
        p.push(format!("version \"{}\" is not semver (like 1.0.0)", m.version));
    }
    if !KINDS.contains(&m.kind.as_str()) {
        p.push(format!("kind \"{}\" is not one of {}", m.kind, KINDS.join(", ")));
    }
    if m.kind == "asset" {
        p.push("kind \"asset\" is reserved: no loader can serve models or textures yet".into());
    }
    match (&m.framework, m.kind.as_str()) {
        (None, "data") => {}
        (None, _) => p.push("framework is missing".into()),
        (Some(f), _) => {
            if !FRAMEWORKS.contains(&f.id.as_str()) {
                p.push(format!("framework \"{}\" is not one of {}", f.id, FRAMEWORKS.join(", ")));
            }
            if let Some(v) = &f.version {
                if semver::VersionReq::parse(v).is_err() {
                    p.push(format!("framework version \"{v}\" is not a semver range"));
                }
            }
        }
    }
    if m.kind == "framework" {
        if m.provides.is_empty() {
            p.push("a framework mod must say what it provides (\"provides\": {\"scripthook-vi\": \"0.4.0\"})".into());
        }
        for (id, v) in &m.provides {
            if semver::Version::parse(v).is_err() {
                p.push(format!("provides {id} \"{v}\" is not semver"));
            }
        }
    }
    if matches!(m.kind.as_str(), "script" | "plugin" | "framework") {
        match &m.entry {
            None => p.push("entry is missing".into()),
            Some(e) => {
                let path = dir.join(e);
                if e.contains("..") || Path::new(e).is_absolute() {
                    p.push(format!("entry \"{e}\" must be a path inside the mod folder"));
                } else if !path.is_file() {
                    p.push(format!("entry file \"{e}\" is missing"));
                } else if m.kind != "script" && !is_pe64(&path) {
                    p.push(format!("entry \"{e}\" is not a 64-bit Windows DLL"));
                }
            }
        }
    }
    if m.framework.as_ref().is_some_and(|f| f.id == "vicerpf") {
        // A vicerpf package: files for the game's archives, installed by vicerpf itself.
        if m.kind != "data" {
            p.push("a mod for vicerpf must be kind \"data\"".into());
        }
        match &m.entry {
            None => p.push("entry is missing: the vicerpf package (a folder or .zip with vicerpf-mod.json)".into()),
            Some(e) if e.contains("..") || Path::new(e).is_absolute() => p.push(format!("entry \"{e}\" must be a path inside the mod folder")),
            Some(e) => {
                if let Err(why) = crate::vicerpf::package_name(&dir.join(e)) {
                    p.push(format!("entry \"{e}\": {why}"));
                }
            }
        }
    }
    if m.provides.contains_key("vicerpf") && !dir.join(crate::vicerpf::PROGRAM).is_file() {
        p.push(format!("{} is missing: put it beside vicerpf_mods.dll in this folder", crate::vicerpf::PROGRAM));
    }
    if m.builds.is_empty() {
        p.push("builds is empty (use [\"*\"] for any build the framework supports)".into());
    }
    for (dep, req) in &m.requires {
        if semver::VersionReq::parse(req).is_err() {
            p.push(format!("requires {dep} \"{req}\" is not a semver range"));
        }
    }
    if let Some(r) = &m.release {
        if !r.url.starts_with("https://") {
            p.push("release.url must be https".into());
        }
        if r.sha256.len() != 64 || !r.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            p.push("release.sha256 must be 64 hex digits".into());
        }
    }
    p
}

/// A PE file for x86-64 (machine 0x8664).
pub fn is_pe64(path: &Path) -> bool {
    pe_header(path).is_some_and(|h| h.machine == 0x8664)
}

pub struct PeHeader {
    pub machine: u16,
    pub timestamp: u32,
}

pub fn pe_header(path: &Path) -> Option<PeHeader> {
    use std::io::Read;
    let mut buf = vec![0u8; 4096];
    let n = std::fs::File::open(path).ok()?.read(&mut buf).ok()?;
    let buf = &buf[..n];
    if buf.get(0..2)? != b"MZ" {
        return None;
    }
    let off = u32::from_le_bytes(buf.get(0x3c..0x40)?.try_into().ok()?) as usize;
    if buf.get(off..off + 4)? != b"PE\0\0" {
        return None;
    }
    let machine = u16::from_le_bytes(buf.get(off + 4..off + 6)?.try_into().ok()?);
    let timestamp = u32::from_le_bytes(buf.get(off + 8..off + 12)?.try_into().ok()?);
    Some(PeHeader { machine, timestamp })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert!(valid_id("someone.bouncy-horn"));
        assert!(!valid_id("Someone.horn"));
        assert!(!valid_id("horn"));
        assert!(!valid_id("a.b.c"));
        assert!(!valid_id(".b"));
    }

    #[test]
    fn missing_fields_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let m: ModJson = serde_json::from_str(
            r#"{"spec":1,"id":"a.b","name":"B","version":"x","kind":"plugin","entry":"b.dll","builds":[]}"#,
        )
        .unwrap();
        let p = validate(&m, dir.path(), Some("a.b"));
        let all = p.join("\n");
        assert!(all.contains("version"), "{all}");
        assert!(all.contains("framework is missing"), "{all}");
        assert!(all.contains("entry file"), "{all}");
        assert!(all.contains("builds is empty"), "{all}");
        assert!(all.contains("license is empty"), "{all}");
    }
}
