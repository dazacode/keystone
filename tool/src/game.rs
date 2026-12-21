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

/// A path as people paste it: spaces and the quotes of "Copy as path" removed.
pub fn clean_path(s: &str) -> PathBuf {
    PathBuf::from(s.trim().trim_matches(|c| c == '"' || c == '\'').trim())
}

/// `path` itself (its folder, when it is a file), then the folders directly inside it.
fn near(path: &Path) -> Vec<PathBuf> {
    let dir = if path.is_file() { path.parent().unwrap_or(path).to_path_buf() } else { path.to_path_buf() };
    let mut inside: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    inside.sort();
    let mut v = vec![dir];
    v.extend(inside);
    v
}

/// The game folder at, or one level inside, `path` (a folder or the game program).
pub fn find_game(path: &Path) -> Option<PathBuf> {
    near(path).into_iter().find(|d| d.join(GAME_EXE).is_file())
}

/// The port at, or one level inside, `path` (a folder or the port's program): (kind, its folder).
pub fn find_port(path: &Path) -> Option<(&'static str, PathBuf)> {
    for d in near(path) {
        if d.join("vodka.exe").is_file() {
            return Some(("vodka", d));
        }
        if d.join("larp.exe").is_file() {
            // `bin\larp.exe`: the port's folder (saves, cache) is the one above.
            let bin = d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"));
            let above = d.parent().filter(|_| bin).map(Path::to_path_buf);
            return Some(("larp", above.unwrap_or(d)));
        }
        if d.join("bin/larp.exe").is_file() {
            return Some(("larp", d));
        }
    }
    None
}

/// How a larp-family port program loads mods.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hook {
    /// It reads `LARP_MODS_DIR` (VODKA).
    Env,
    /// Only its fixed folders, such as `mods\` beside its program (larp, larp-more-better).
    Folder,
    /// It has no mods loading.
    None,
}

/// Which hook a port program has, by the environment variables it knows.
pub fn mods_hook(exe: &Path) -> Hook {
    let bytes = std::fs::read(exe).unwrap_or_default();
    let has = |s: &[u8]| bytes.windows(s.len()).any(|w| w == s);
    if has(b"LARP_MODS_DIR") {
        Hook::Env
    } else if has(b"LARP_NO_MODS") {
        Hook::Folder
    } else {
        Hook::None
    }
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

    #[test]
    fn finds_what_people_point_at() {
        let t = tempfile::tempdir().unwrap();
        let port = t.path().join("dl").join("LarpMoreBetter");
        std::fs::create_dir_all(port.join("bin")).unwrap();
        std::fs::write(port.join("bin/larp.exe"), "x").unwrap();
        for p in [port.clone(), port.join("bin"), port.join("bin").join("larp.exe"), t.path().join("dl")] {
            assert_eq!(find_port(&p), Some(("larp", port.clone())), "{}", p.display());
        }
        let game = t.path().join("games").join("gta");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join(GAME_EXE), "x").unwrap();
        for p in [game.clone(), game.join(GAME_EXE), t.path().join("games")] {
            assert_eq!(find_game(&p), Some(game.clone()));
        }
        assert_eq!(find_game(&port), None);
        assert_eq!(find_port(&game), None);
        assert_eq!(clean_path(" \"D:\\Games\\GTA 6\" \r\n"), PathBuf::from("D:\\Games\\GTA 6"));
    }

    #[test]
    fn hook_by_the_variables_a_port_knows() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("p.exe");
        for (text, hook) in [("..LARP_MODS_DIRLARP_NO_MODS..", Hook::Env), ("..LARP_NO_MODS..", Hook::Folder), ("..", Hook::None)] {
            std::fs::write(&f, text).unwrap();
            assert_eq!(mods_hook(&f), hook);
        }
    }
}
