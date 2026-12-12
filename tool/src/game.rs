//! Where things are: the tool's config, the game folder, its build, the port.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const GAME_EXE: &str = "game_scarlett_master.exe";

/// Known builds, by the PE timestamp of the game program. Identifiers only.
pub const BUILDS: &[(u32, &str)] = &[(1794606036, "xbox-1.0.2.1")];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Port {
    /// `vodka`, `larp` or `custom`.
    pub kind: String,
    /// The port's folder.
    pub dir: PathBuf,
    /// Program to start, relative to `dir` (default per kind).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
    /// Arguments; `{game_exe}` is replaced with the game program's full path.
    #[serde(default)]
    pub args: Vec<String>,
    /// Extra environment; values relative to `dir` when they start with `./`.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    pub game: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<Port>,
}

pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("KEYSTONE_CONFIG") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("keystone").join("config.json")
}

pub fn load_config() -> Option<Config> {
    let text = std::fs::read_to_string(config_path()).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn save_config(c: &Config) -> std::io::Result<()> {
    let p = config_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(p, serde_json::to_string_pretty(c).unwrap() + "\n")
}

/// Paths inside one game folder.
#[derive(Debug, Clone)]
pub struct Paths {
    pub game: PathBuf,
    pub mods: PathBuf,
    pub disabled: PathBuf,
    pub state: PathBuf,
    pub boot: PathBuf,
    pub logs: PathBuf,
}

impl Paths {
    pub fn new(game: &Path) -> Self {
        let mods = game.join("mods");
        let state = mods.join(".keystone");
        Paths {
            game: game.to_path_buf(),
            disabled: mods.join(".disabled"),
            boot: state.join("boot"),
            logs: state.join("logs"),
            mods,
            state,
        }
    }
    pub fn game_exe(&self) -> PathBuf {
        self.game.join(GAME_EXE)
    }
    pub fn mod_log(&self, id: &str) -> PathBuf {
        self.logs.join(format!("{id}.log"))
    }
}

/// The build id of the game folder's program, or why it is unknown.
pub fn detect_build(game: &Path) -> Result<String, String> {
    let exe = game.join(GAME_EXE);
    if !exe.is_file() {
        return Err(format!("no {GAME_EXE} in the game folder"));
    }
    let h = crate::model::pe_header(&exe).ok_or_else(|| format!("{GAME_EXE} is not a Windows program"))?;
    BUILDS
        .iter()
        .find(|(ts, _)| *ts == h.timestamp)
        .map(|(_, id)| id.to_string())
        .ok_or_else(|| format!("unknown build (PE timestamp {}): add it to the build list", h.timestamp))
}

/// Defaults for a port kind found in `dir`: program, arguments and the
/// environment its own launcher sets, for the folders that exist.
pub fn port_defaults(kind: &str, dir: &Path) -> Port {
    let mut env = BTreeMap::new();
    let mut add = |k: &str, rel: &str| {
        if dir.join(rel.trim_start_matches("./")).exists() {
            env.insert(k.to_string(), rel.to_string());
        }
    };
    match kind {
        "vodka" | "larp" => {
            add("LARP_DLSS_PATH", "./dlss");
            add("LARP_STREAMLINE_DIR", "./streamline");
            add("LARP_MFG_UNLOCKER", "./mfg/MFGUnlocker.dll");
            add("LARP_FSR_PATH", "./fsr");
            add("LARP_CACHE_DIR", "./cache");
            // Saves: keep the port's own data folder, or the game would start a new one.
            add("LARP_DATA_DIR", "./data");
        }
        _ => {}
    }
    let exe = match kind {
        "vodka" => Some("vodka.exe".to_string()),
        "larp" => Some(if dir.join("bin/larp.exe").is_file() { "bin/larp.exe" } else { "larp.exe" }.to_string()),
        _ => None,
    };
    let args = match kind {
        "vodka" | "larp" => vec!["run".into(), "{game_exe}".into(), "--execute".into(), "--console".into(), "series-s".into()],
        _ => vec![],
    };
    Port { kind: kind.to_string(), dir: dir.to_path_buf(), exe, args, env }
}

/// Folders the larp-family ports load DLLs from by themselves, unguarded.
pub fn unguarded_folders(port: Option<&Port>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(p) = port {
        v.push(p.dir.join("mods"));
        if let Some(exe) = &p.exe {
            if let Some(parent) = p.dir.join(exe).parent() {
                v.push(parent.join("mods"));
            }
        }
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(l).join("larp").join("mods"));
    }
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vodka_defaults_only_name_existing_folders() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("data")).unwrap();
        let p = port_defaults("vodka", d.path());
        assert_eq!(p.exe.as_deref(), Some("vodka.exe"));
        assert_eq!(p.env.get("LARP_DATA_DIR").map(String::as_str), Some("./data"));
        assert!(!p.env.contains_key("LARP_DLSS_PATH"));
    }
}
