//! Port features (docs/spec/ports.md): a mod may need the port itself to do
//! something, such as draw an app on the in-game phone (`phone-media`). Keystone
//! never changes the installed port. It builds a patched copy on the player's
//! PC from the port's public source and a source patch, keeps it in
//! `mods\.keystone\ports\`, and starts it in place of the stock program while
//! a mod that needs the feature is on. When the port updates, or a patch stops
//! applying, the stock program runs and Keystone says why.

use crate::game::{Paths, Port};
use crate::state::{self, Plan, State};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// How to build a port kind from source.
struct Source {
    kind: &'static str,
    repo: &'static str,
    /// The tag for a version (`{v}` is replaced).
    tag: &'static str,
    /// Cargo arguments, and the program it makes (under target\<triple>\release).
    cargo: &'static [&'static str],
    rustflags: &'static str,
    made: &'static str,
}

const SOURCES: &[Source] = &[Source {
    kind: "vodka",
    repo: "https://github.com/skuza-oss/vodka",
    tag: "v{v}",
    cargo: &["build", "--release", "--locked", "-p", "larp", "--target", "x86_64-pc-windows-msvc"],
    rustflags: "-C target-cpu=x86-64-v3",
    made: "x86_64-pc-windows-msvc/release/vodka.exe",
}];

fn source(kind: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.kind == kind)
}

/// The installed port's version: the first `## <version>` heading of its CHANGELOG.md.
pub fn port_version(port: &Port) -> Option<String> {
    let text = std::fs::read_to_string(port.dir.join("CHANGELOG.md")).ok()?;
    let line = text.lines().find(|l| l.starts_with("## "))?;
    let v = line[3..].split_whitespace().next()?.trim_start_matches('v');
    v.chars().next()?.is_ascii_digit().then(|| v.to_string())
}

/// Folders patches are looked for in: `KEYSTONE_PORTS`, then `ports\` beside
/// keystone.exe, then the repository's `ports\` (a build from source).
fn patch_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(p) = std::env::var_os("KEYSTONE_PORTS") {
        roots.push(PathBuf::from(p));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        roots.push(dir.join("ports"));
        if let Some(repo) = dir.parent().and_then(Path::parent) {
            roots.push(repo.join("ports"));
        }
    }
    roots
}

/// The patch for a feature on a port version: `<root>\<kind>\<feature>\<version>.patch`,
/// else the newest `*.patch` there (it is checked before use).
pub fn find_patch(kind: &str, feature: &str, version: &str) -> Option<PathBuf> {
    for root in patch_roots() {
        let dir = root.join(kind).join(feature);
        let exact = dir.join(format!("{version}.patch"));
        if exact.is_file() {
            return Some(exact);
        }
        let mut all: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "patch"))
            .collect();
        all.sort();
        if let Some(p) = all.pop() {
            return Some(p);
        }
    }
    None
}

fn sha256_file(p: &Path) -> Option<String> {
    let bytes = std::fs::read(p).ok()?;
    Some(format!("{:x}", Sha256::digest(&bytes)))
}

/// What a built port is: written as `build.json` beside it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Built {
    pub kind: String,
    pub version: String,
    pub features: Vec<String>,
    /// SHA-256 of each patch used, by feature.
    pub patches: BTreeMap<String, String>,
    pub program: String,
    pub sha256: String,
    pub built: String,
}

fn cache_dir(p: &Paths, kind: &str, version: &str, features: &BTreeSet<String>) -> PathBuf {
    let f: Vec<&str> = features.iter().map(String::as_str).collect();
    p.state.join("ports").join(format!("{kind}-{version}-{}", f.join("+")))
}

/// The features the mods that will load need.
pub fn needed(plan: &Plan) -> BTreeMap<String, Vec<String>> {
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for v in plan.mods.iter().filter(|v| v.state == State::Ok) {
        for n in &v.port_needs {
            by.entry(n.clone()).or_default().push(v.id.clone());
        }
    }
    by
}

/// Where a play stands on port features.
#[derive(Debug, Clone, Serialize)]
pub struct Choice {
    /// Features the mods need, and which mods.
    pub needs: BTreeMap<String, Vec<String>>,
    /// The program to start, relative to the port folder (the stock one when no build fits).
    pub program: Option<String>,
    /// The patched build used, if any.
    pub built: Option<Built>,
    /// Why the stock program runs although a feature is needed.
    pub fallback: Option<String>,
    /// Whether `build` could fix that (a patch exists for every feature).
    #[serde(skip)]
    pub buildable: bool,
}

/// Picks the program to start: a cached patched build that fits the installed
/// port version and the needed features, copied beside the stock program
/// (`<stock>.keystone.exe`; the port's own files, such as the D3D12 folder, are
/// found beside the program); else the stock program.
pub fn choose(p: &Paths, port: &Port, plan: &Plan) -> Choice {
    let needs = needed(plan);
    let mut c = Choice { needs: needs.clone(), program: port.exe.clone(), built: None, fallback: None, buildable: false };
    if needs.is_empty() {
        return c;
    }
    let features: BTreeSet<String> = needs.keys().cloned().collect();
    let list = features.iter().cloned().collect::<Vec<_>>().join(", ");
    let Some(version) = port_version(port) else {
        c.fallback = Some(format!("mods need port feature(s) {list}, but the {} port's version is unknown (no CHANGELOG.md): starting the stock port", port.kind));
        return c;
    };
    c.buildable = source(&port.kind).is_some() && features.iter().all(|f| find_patch(&port.kind, f, &version).is_some());
    let dir = cache_dir(p, &port.kind, &version, &features);
    let Some(built) = std::fs::read_to_string(dir.join("build.json")).ok().and_then(|t| serde_json::from_str::<Built>(&t).ok()) else {
        c.fallback = Some(format!(
            "mods need port feature(s) {list}; no patched {} {version} is built yet. Starting the stock port",
            port.kind
        ));
        return c;
    };
    // A patch that changed since the build means a rebuild.
    for f in &features {
        let now = find_patch(&port.kind, f, &version).and_then(|q| sha256_file(&q));
        if now.as_ref() != built.patches.get(f) {
            c.fallback = Some(format!("the {f} patch changed since the patched port was built. Starting the stock port"));
            return c;
        }
    }
    let Some(stock) = port.exe.as_deref() else {
        c.fallback = Some("the port has no program set".into());
        return c;
    };
    let target_name = format!("{}.keystone.exe", stock.trim_end_matches(".exe"));
    let target = port.dir.join(&target_name);
    if sha256_file(&target).as_deref() != Some(built.sha256.as_str()) {
        if let Err(e) = std::fs::copy(dir.join(&built.program), &target) {
            c.fallback = Some(format!("cannot place the patched port beside the stock one ({e}): starting the stock port"));
            return c;
        }
    }
    c.program = Some(target_name);
    c.built = Some(built);
    c
}

/// Runs a command, sending its output to `log`; Err with the last lines on failure.
fn run_logged(mut cmd: Command, log: &Path, what: &str) -> Result<(), String> {
    use std::io::Write;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| e.to_string())?;
    let mut f2 = file.try_clone().map_err(|e| e.to_string())?;
    let _ = writeln!(f2, "\n== {what}");
    let status = cmd
        .stdout(std::process::Stdio::from(file.try_clone().map_err(|e| e.to_string())?))
        .stderr(std::process::Stdio::from(file))
        .status()
        .map_err(|e| format!("{what}: cannot start ({e})"))?;
    if status.success() {
        return Ok(());
    }
    let tail = state::tail(log, 12).join("\n");
    Err(format!("{what} failed ({status}). Last lines of {}:\n{tail}", log.display()))
}

/// Builds the port with the patches for `features` (or every feature the mods
/// need), from the tag of the installed version, into the cache.
pub fn build(p: &Paths, port: &Port, plan: &Plan, only: &[String], progress: &dyn Fn(&str)) -> Result<Built, String> {
    let r = build_inner(p, port, plan, only, progress);
    if let Some(version) = port_version(port) {
        let features: BTreeSet<String> = if only.is_empty() { needed(plan).into_keys().collect() } else { only.iter().cloned().collect() };
        if !features.is_empty() {
            note_attempt(p, port, &version, &features, r.is_ok());
        }
    }
    if let Err(e) = &r {
        state::log_line(p, "keystone", "ERROR", "port", &format!("port build failed: {e}"));
    }
    r
}

fn build_inner(p: &Paths, port: &Port, plan: &Plan, only: &[String], progress: &dyn Fn(&str)) -> Result<Built, String> {
    let src = source(&port.kind).ok_or_else(|| format!("Keystone cannot build the {} port from source", port.kind))?;
    let version = port_version(port).ok_or("the port's version is unknown (no CHANGELOG.md in its folder)")?;
    let features: BTreeSet<String> = if only.is_empty() { needed(plan).into_keys().collect() } else { only.iter().cloned().collect() };
    if features.is_empty() {
        return Err("no mod that is on needs a port feature; name one with --feature".into());
    }
    for (tool, why) in [("git", "Git (git-scm.com)"), ("cargo", "Rust (rustup.rs)")] {
        let ok = Command::new(tool).arg("--version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
        if !ok {
            return Err(format!("building the port needs {why}, which is not installed"));
        }
    }
    let mut patches = BTreeMap::new();
    let mut files = Vec::new();
    for f in &features {
        let q = find_patch(&port.kind, f, &version).ok_or_else(|| format!("Keystone has no {f} patch for the {} port", port.kind))?;
        patches.insert(f.clone(), sha256_file(&q).ok_or("cannot read a patch")?);
        files.push(q);
    }
    let root = p.state.join("ports");
    let checkout = root.join("src").join(format!("{}-{version}", port.kind));
    let log = root.join(format!("build-{}-{version}.log", port.kind));
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&log);
    let tag = src.tag.replace("{v}", &version);
    if !checkout.join(".git").is_dir() {
        progress(&format!("downloading {} {tag} source", port.kind));
        let mut c = Command::new("git");
        c.args(["clone", "--quiet", "--depth", "1", "--branch", &tag, src.repo]).arg(&checkout);
        run_logged(c, &log, "git clone")?;
    }
    // A clean tree at the tag, then the patches, checked first.
    let mut c = Command::new("git");
    c.current_dir(&checkout).args(["reset", "--quiet", "--hard"]);
    run_logged(c, &log, "git reset")?;
    let mut c = Command::new("git");
    c.current_dir(&checkout).args(["clean", "--quiet", "-fd"]);
    run_logged(c, &log, "git clean")?;
    for (f, q) in features.iter().zip(&files) {
        progress(&format!("applying the {f} patch ({})", q.display()));
        let mut c = Command::new("git");
        c.current_dir(&checkout).args(["apply", "--check"]).arg(q);
        run_logged(c, &log, &format!("{f} patch check")).map_err(|e| format!("the {f} patch does not apply to {} {version}: {e}", port.kind))?;
        let mut c = Command::new("git");
        c.current_dir(&checkout).arg("apply").arg(q);
        run_logged(c, &log, &format!("{f} patch"))?;
    }
    let target = std::env::var_os("KEYSTONE_PORT_TARGET").map(PathBuf::from).unwrap_or_else(|| root.join("target"));
    progress(&format!("building (cargo; the first build takes 10 minutes or more; log: {})", log.display()));
    let mut c = Command::new("cargo");
    c.current_dir(&checkout).args(src.cargo).env("CARGO_TARGET_DIR", &target).env("RUSTFLAGS", src.rustflags);
    if std::env::var_os("CARGO_BUILD_JOBS").is_none() {
        c.env("CARGO_BUILD_JOBS", "4");
    }
    run_logged(c, &log, "cargo build")?;
    let made = target.join(src.made);
    let dir = cache_dir(p, &port.kind, &version, &features);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let program = made.file_name().unwrap().to_string_lossy().to_string();
    std::fs::copy(&made, dir.join(&program)).map_err(|e| format!("cannot keep the build: {e}"))?;
    let built = Built {
        kind: port.kind.clone(),
        version,
        features: features.into_iter().collect(),
        patches,
        sha256: sha256_file(&dir.join(&program)).unwrap_or_default(),
        program,
        built: state::now_iso(),
    };
    std::fs::write(dir.join("build.json"), serde_json::to_string_pretty(&built).unwrap()).map_err(|e| e.to_string())?;
    state::log_line(p, "keystone", "INFO", "port", &format!("built {} {} with {}", built.kind, built.version, built.features.join(", ")));
    Ok(built)
}

/// A key for one attempt: port version and each patch's hash.
fn attempt_key(port: &Port, version: &str, features: &BTreeSet<String>) -> String {
    let mut k = format!("{} {version}", port.kind);
    for f in features {
        let h = find_patch(&port.kind, f, version).and_then(|q| sha256_file(&q)).unwrap_or_default();
        k.push_str(&format!(" {f}={h}"));
    }
    k
}

fn failed_file(p: &Paths) -> PathBuf {
    p.state.join("ports").join("failed.txt")
}

/// Whether a build of this exact version and patches already failed (so
/// `keystone play` does not try again each start; `keystone port build` does).
pub fn failed_before(p: &Paths, port: &Port, plan: &Plan) -> Option<String> {
    let version = port_version(port)?;
    let features: BTreeSet<String> = needed(plan).into_keys().collect();
    let key = attempt_key(port, &version, &features);
    std::fs::read_to_string(failed_file(p)).ok()?.lines().any(|l| l == key).then_some(key)
}

fn note_attempt(p: &Paths, port: &Port, version: &str, features: &BTreeSet<String>, ok: bool) {
    let key = attempt_key(port, version, features);
    let mut lines: Vec<String> = std::fs::read_to_string(failed_file(p)).unwrap_or_default().lines().filter(|l| *l != key).map(String::from).collect();
    if !ok {
        lines.push(key);
    }
    let _ = std::fs::write(failed_file(p), lines.join("\n"));
}

/// The patched builds kept in the cache.
pub fn cached(p: &Paths) -> Vec<Built> {
    std::fs::read_dir(p.state.join("ports"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("build.json")).ok())
        .filter_map(|t| serde_json::from_str(&t).ok())
        .collect()
}
