//! `keystone play`: check, write the load list, start the port with the loader,
//! wait, then turn what the loader saw into `status.json`.

use crate::game::{self, Config, Hook, Paths, Port};
use crate::state::{self, Entry, State, Status};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const LOADER_DLL: &str = "keystone-loader.dll";

#[derive(Debug, Serialize)]
pub struct Outcome {
    /// Mods handed to the loader, in load order.
    pub planned: Vec<String>,
    pub skipped: Vec<String>,
    pub exit_code: Option<i32>,
    pub crashed: bool,
    /// The mod blamed for a crash, and why.
    pub blamed: Option<(String, String)>,
    pub set_aside: Vec<String>,
    pub port_log: String,
    /// Whether the port loaded Keystone's loader; absent for a start without mods.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loader_ran: Option<bool>,
}

/// Where the loader DLL ships: beside keystone.exe, or `KEYSTONE_LOADER`.
pub fn loader_source() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KEYSTONE_LOADER") {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join(LOADER_DLL);
    p.is_file().then_some(p)
}

/// Writes `boot\keystone-loader.dll` and `boot\boot.txt` for the ok native mods, in order.
pub fn prepare(p: &Paths, plan: &state::Plan) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(&p.boot).map_err(|e| format!("cannot create {}: {e}", p.boot.display()))?;
    let src = loader_source().ok_or("keystone-loader.dll is not beside keystone.exe (or set KEYSTONE_LOADER)")?;
    let dst = p.boot.join(LOADER_DLL);
    // A running game keeps the DLL open: only replace it when it differs.
    let same = std::fs::read(&src).ok() == std::fs::read(&dst).ok();
    if !same {
        std::fs::copy(&src, &dst).map_err(|e| format!("cannot copy the loader (is the game still running?): {e}"))?;
    }
    let mut list = String::from("# written by keystone; one mod per line: <id>\\t<dll>\r\n");
    let mut started = Vec::new();
    let mut handed: std::collections::BTreeMap<PathBuf, Vec<(String, String, PathBuf)>> = Default::default();
    let mut packages: std::collections::BTreeMap<PathBuf, Vec<(String, PathBuf)>> = Default::default();
    for id in &plan.order {
        let v = plan.mods.iter().find(|v| &v.id == id).unwrap();
        let Some(entry) = &v.entry else { continue };
        match &v.handed_to {
            None => {
                let mut flags = Vec::new();
                if v.kind == "framework" {
                    flags.push("framework");
                    // VISE's core does nothing when loaded: it is started with its folder.
                    if v.provides.iter().any(|f| f == "vise") {
                        flags.push("vise");
                    }
                }
                let fw = if flags.is_empty() { String::new() } else { format!("\t{}", flags.join(",")) };
                list.push_str(&format!("{id}\t{entry}{fw}\r\n"))
            }
            Some((fw, provider)) => {
                let pdir = plan.mods.iter().find(|x| &x.id == provider).map(|x| x.dir.clone()).unwrap();
                if fw == "vicerpf" {
                    packages.entry(pdir).or_default().push((id.clone(), PathBuf::from(entry)));
                    started.push(id.clone());
                    continue;
                }
                let folder = framework_plugins(fw, &pdir).ok_or_else(|| format!("Keystone cannot hand mods to {fw} yet"))?;
                let files = handed.entry(folder).or_default();
                if fw == "vise" {
                    // A VISE mod's folder is laid out like VISE's own: plugins\, scripts\ (and mods\
                    // for its file overrides). All of it goes to the same places in VISE's folder.
                    for (rel, src) in vise_files(&v.dir) {
                        files.push((id.clone(), rel, src));
                    }
                } else {
                    let src = PathBuf::from(entry);
                    let ext = src.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "asi".into());
                    files.push((id.clone(), format!("{id}.{ext}"), src));
                }
            }
        }
        started.push(id.clone());
    }
    // Every framework folder Keystone placed files in before, plus today's.
    let mut folders: Vec<PathBuf> = handed.keys().cloned().collect();
    for v in &plan.mods {
        for fw in HANDS_TO {
            if let Some(f) = framework_plugins(fw, &v.dir) {
                if f.join(PLACED).is_file() && !folders.contains(&f) {
                    folders.push(f);
                }
            }
        }
    }
    for folder in folders {
        place(&folder, handed.get(&folder).map(Vec::as_slice).unwrap_or(&[]))?;
    }
    // vicerpf rebuilds the game's archives into its own mod folder: also when the last package went.
    for v in plan.mods.iter().filter(|v| v.state == State::Ok && v.provides.iter().any(|f| f == "vicerpf")) {
        let wanted = packages.get(&v.dir).map(Vec::as_slice).unwrap_or(&[]);
        crate::vicerpf::sync(p, &v.dir, plan.build.as_deref(), wanted, &|args| crate::vicerpf::call(&v.dir, args))?;
    }
    std::fs::write(p.boot.join("boot.txt"), list).map_err(|e| e.to_string())?;
    for f in ["results.txt", "faults.txt", "loading.json"] {
        let _ = std::fs::remove_file(p.state.join(f));
    }
    Ok(started)
}

const PLACED: &str = ".keystone-placed.txt";

/// The frameworks Keystone hands mods to.
pub const HANDS_TO: [&str; 3] = ["scripthook-vi", "vise", "vicehook"];

/// Where a framework, installed in `provider_dir`, takes the files Keystone hands it.
fn framework_plugins(fw: &str, provider_dir: &Path) -> Option<PathBuf> {
    match fw {
        "scripthook-vi" => Some(provider_dir.join("shvi").join("plugins")),
        // VISE's own folder: it loads plugins\*.asi, runs scripts\*.luau and serves mods\.
        "vise" => Some(provider_dir.to_path_buf()),
        // ViceHook's .asi mods: run by VISE's own ViceHook.dll (MIT, ViceHook 0.6.0's exports), which
        // VISE loads before it scans plugins\, so a mod's ViceHook.dll imports bind to it.
        "vicehook" => Some(provider_dir.join("plugins")),
        _ => None,
    }
}

/// The folders of a VISE mod that are handed to VISE.
const VISE_DIRS: [&str; 3] = ["plugins", "scripts", "mods"];

/// Every file under a VISE mod's plugins\, scripts\ and mods\, as (path inside VISE's folder, file).
pub fn vise_files(dir: &Path) -> Vec<(String, PathBuf)> {
    fn walk(base: &Path, d: &Path, out: &mut Vec<(String, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut items: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        items.sort();
        for p in items {
            if p.is_dir() {
                walk(base, &p, out);
            } else if let Ok(rel) = p.strip_prefix(base) {
                out.push((rel.to_string_lossy().replace('/', "\\"), p.clone()));
            }
        }
    }
    let mut out = Vec::new();
    for sub in VISE_DIRS {
        walk(dir, &dir.join(sub), &mut out);
    }
    out
}

/// Makes `folder` hold exactly the files Keystone hands it, as (mod id, path
/// inside the folder, source), leaving the framework's own files alone. A list
/// of what Keystone placed is kept in the folder, so turned-off or set-aside
/// mods are taken out again. A file Keystone did not place is never replaced.
fn place(folder: &Path, mods: &[(String, String, PathBuf)]) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let list = folder.join(PLACED);
    let before: Vec<String> = std::fs::read_to_string(&list).unwrap_or_default().lines().map(String::from).collect();
    let mut now: Vec<String> = Vec::new();
    for (id, rel, src) in mods {
        if now.iter().any(|n| n.eq_ignore_ascii_case(rel)) {
            return Err(format!("{id} and another mod both have {rel}"));
        }
        let dst = folder.join(rel);
        let ours = before.iter().any(|b| b.eq_ignore_ascii_case(rel));
        let same = std::fs::read(src).ok() == std::fs::read(&dst).ok();
        if dst.exists() && !ours && !same {
            return Err(format!("{id} would replace {rel}, which belongs to its framework: rename it in the mod"));
        }
        if !same {
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::copy(src, &dst).map_err(|e| format!("cannot place {id} for its framework: {e}"))?;
        }
        now.push(rel.clone());
    }
    for old in before.iter().filter(|b| !now.iter().any(|n| n.eq_ignore_ascii_case(b))) {
        let path = folder.join(old);
        let _ = std::fs::remove_file(&path);
        // Folders the removed file leaves empty go too, up to the framework's folder.
        let mut d = path.parent();
        while let Some(dir) = d.filter(|d| d.starts_with(folder) && *d != folder) {
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
            d = dir.parent();
        }
    }
    std::fs::write(&list, now.join("\r\n")).map_err(|e| e.to_string())
}

/// The command that starts the port with the loader in its mods path.
pub fn port_command(cfg: &Config, p: &Paths, port: &Port) -> Result<Command, String> {
    let exe = port.exe.as_deref().ok_or("the port has no program set (keystone init --port-exe)")?;
    let exe_path = port.dir.join(exe);
    if !exe_path.is_file() {
        return Err(format!("the port program {} is missing", exe_path.display()));
    }
    let mut c = Command::new(&exe_path);
    c.current_dir(&port.dir);
    let game_exe = p.game_exe().display().to_string();
    for a in &port.args {
        c.arg(a.replace("{game_exe}", &game_exe));
    }
    for (k, v) in &port.env {
        let v = match v.strip_prefix("./") {
            Some(rel) => port.dir.join(rel).display().to_string(),
            None => v.clone(),
        };
        c.env(k, v);
    }
    let _ = cfg;
    match port.kind.as_str() {
        "vodka" | "larp" => {
            c.env("LARP_MODS_DIR", &p.boot);
            c.env(BOOT_VAR, &p.boot);
        }
        other => return Err(format!("port kind \"{other}\" has no way to load the loader yet (vodka and larp do)")),
    }
    Ok(c)
}

/// Tells a loader copied into the port's own mods folder where `boot\` is.
const BOOT_VAR: &str = "KEYSTONE_BOOT";

/// Said when a port program has no way to load mods.
pub fn no_hook(exe: &Path) -> String {
    format!("{} has no mods loading, so no mod can run on it: use a newer build of the port", exe.display())
}

/// The loader's place in the mods folder a port reads beside its program.
fn port_loader(exe: &Path) -> PathBuf {
    exe.parent().unwrap_or(exe).join("mods").join(LOADER_DLL)
}

/// Makes sure the port will find the loader. Ports that read `LARP_MODS_DIR` need
/// nothing; the others get a copy in their mods folder, idle without `KEYSTONE_BOOT`.
pub fn hook_port(p: &Paths, exe: &Path) -> Result<Hook, String> {
    let hook = game::mods_hook(exe);
    if hook == Hook::Folder {
        let (src, dst) = (p.boot.join(LOADER_DLL), port_loader(exe));
        if std::fs::read(&src).ok() != std::fs::read(&dst).ok() {
            std::fs::create_dir_all(dst.parent().unwrap()).map_err(|e| format!("cannot create the port's mods folder: {e}"))?;
            std::fs::copy(&src, &dst).map_err(|e| format!("cannot put the loader in the port's mods folder (is the game still running?): {e}"))?;
        }
    }
    Ok(hook)
}

/// Takes the loader out of the port's mods folder again.
pub fn unhook_port(exe: &Path) {
    let _ = std::fs::remove_file(port_loader(exe));
}

/// The program of the port in `dir`, for launchers that only give the folder.
fn program_in(dir: &Path) -> Option<PathBuf> {
    let (kind, root) = game::find_port(dir)?;
    let exe = game::port_defaults(kind, &root).exe?;
    Some(root.join(exe))
}

/// `hook_port` for `keystone prepare --port-dir`: the extra environment, or a warning.
pub fn hook_for_launcher(p: &Paths, port_dir: &Path, r: &mut Prepared) -> Result<(), String> {
    let Some(exe) = program_in(port_dir) else { return Ok(()) };
    match hook_port(p, &exe)? {
        Hook::Env => {}
        Hook::Folder => {
            r.env.insert(BOOT_VAR.into(), p.boot.display().to_string());
        }
        Hook::None => r.warnings.push(no_hook(&exe)),
    }
    Ok(())
}

/// Undoes `hook_for_launcher`.
pub fn unhook_for_launcher(port_dir: &Path) {
    if let Some(exe) = program_in(port_dir) {
        unhook_port(&exe);
    }
}

/// What `keystone prepare` hands a launcher that starts the port itself.
#[derive(Debug, Serialize)]
pub struct Prepared {
    /// Environment the port needs to load the loader.
    pub env: std::collections::BTreeMap<String, String>,
    /// Mods handed to the loader, in load order.
    pub planned: Vec<String>,
    pub skipped: Vec<String>,
    /// Mods that need a port feature (`port.needs`) a stock port does not have.
    pub needs_port_features: Vec<String>,
    /// The loader DLL in `boot\`.
    pub loader: PathBuf,
    /// What the player should know, such as a port that cannot load mods.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// The mods that did not pass their checks (or are off): not loaded.
fn skipped(plan: &state::Plan) -> Vec<String> {
    plan.mods.iter().filter(|v| v.state != State::Ok).map(|v| v.id.clone()).collect()
}

/// The mods `prepare` hands to the loader or a framework, in load order.
pub fn planned(plan: &state::Plan) -> Vec<String> {
    plan.order.iter().filter(|id| plan.mods.iter().any(|v| &v.id == *id && v.entry.is_some())).cloned().collect()
}

/// The first half of a start: everything before the port runs (the loader,
/// the load list, files handed to frameworks). Builds and starts nothing.
pub fn prepare_launch(p: &Paths, plan: &state::Plan) -> Result<Prepared, String> {
    let planned = prepare(p, plan)?;
    let mut needs: Vec<String> = crate::ports::needed(plan).into_values().flatten().collect();
    needs.sort();
    needs.dedup();
    let mut env = std::collections::BTreeMap::new();
    env.insert("LARP_MODS_DIR".to_string(), p.boot.display().to_string());
    Ok(Prepared { env, planned, skipped: skipped(plan), needs_port_features: needs, loader: p.boot.join(LOADER_DLL), warnings: vec![] })
}

/// The second half of a start, after the port closed: the outcome, and (unless
/// it ran without mods) the loader's results and the blame for a crash.
pub fn finish(p: &Paths, plan: &state::Plan, planned: Vec<String>, exit_code: Option<i32>, port_crash_report: bool, port_log: String, clean: bool) -> Outcome {
    let mut o = Outcome { planned, skipped: skipped(plan), exit_code, crashed: false, blamed: None, set_aside: vec![], port_log, loader_ran: None };
    if !clean {
        settle(p, plan, &mut o, port_crash_report);
    }
    o
}

/// Starts the port and waits for it. `on_start` gets the process id.
pub fn run(cfg: &Config, p: &Paths, port: &Port, plan: &state::Plan, clean: bool) -> Result<Outcome, String> {
    let started = if clean { Vec::new() } else { prepare_launch(p, plan)?.planned };
    // Port features the mods need: a patched build of the port, if one fits.
    let mut port = port.clone();
    let mut features = Vec::new();
    if !clean {
        let mut choice = crate::ports::choose(p, &port, plan);
        // No fitting build (none yet, the port updated, a patch changed): build
        // one now. On any failure the stock port runs and the log says why.
        let failed = crate::ports::failed_before(p, &port, plan);
        if choice.built.is_none() && choice.buildable && failed.is_some() {
            choice.fallback = Some("the patched port failed to build last time for this version and patch (see mods\\.keystone\\ports\\build-*.log; `keystone port build` tries again). Starting the stock port".into());
        }
        if choice.built.is_none() && choice.buildable && failed.is_none() {
            let say = |s: &str| {
                state::log_line(p, "keystone", "INFO", "port", s);
                eprintln!("keystone: {s}");
            };
            say(&format!("{}: building a patched port first", choice.fallback.as_deref().unwrap_or("").trim_end_matches(". Starting the stock port")));
            match crate::ports::build(p, &port, plan, &[], &say) {
                Ok(_) => choice = crate::ports::choose(p, &port, plan),
                Err(e) => choice.fallback = Some(format!("the patched port did not build: {e}. Starting the stock port")),
            }
        }
        if let Some(why) = &choice.fallback {
            state::log_line(p, "keystone", "WARN", "port", why);
            eprintln!("keystone: {why}");
        }
        if let Some(b) = &choice.built {
            state::log_line(p, "keystone", "INFO", "port", &format!("starting the patched {} {} ({}) as {}", b.kind, b.version, b.features.join(", "), choice.program.as_deref().unwrap_or("?")));
            features = b.features.clone();
        }
        port.exe = choice.program.clone();
    }
    let port = &port;
    let mut cmd = port_command(cfg, p, port)?;
    let exe = PathBuf::from(cmd.get_program());
    if !clean && hook_port(p, &exe)? == Hook::None {
        return Err(format!("{} (`keystone play --clean` starts it without mods)", no_hook(&exe)));
    }
    if !features.is_empty() {
        cmd.env("KEYSTONE_PORT_FEATURES", features.join(","));
    }
    if clean {
        cmd.env("LARP_NO_MODS", "1");
    }
    std::fs::create_dir_all(&p.logs).map_err(|e| e.to_string())?;
    let port_log = p.logs.join("port-last-run.log");
    let out = std::fs::File::create(&port_log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err)).stdin(Stdio::null());
    state::log_line(p, "keystone", "INFO", "play", &format!("starting {} with {} mod(s){}", port.kind, started.len(), if clean { " (clean: no mods)" } else { "" }));
    let crashes_before = newest_crash_report(&port.dir);
    let status = cmd.spawn().map_err(|e| format!("cannot start the port: {e}")).and_then(|mut c| c.wait().map_err(|e| e.to_string()));
    if !clean {
        unhook_port(&exe);
    }
    let status = status?;
    let code = status.code();
    let port_crash_report = newest_crash_report(&port.dir) != crashes_before;
    Ok(finish(p, plan, started, code, port_crash_report, port_log.display().to_string(), clean))
}

/// The newest file in the port's `crashes` folder (larp-family ports write crash reports there).
fn newest_crash_report(port_dir: &Path) -> Option<std::time::SystemTime> {
    std::fs::read_dir(port_dir.join("crashes")).ok()?.flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max()
}

/// `mods\.keystone\launch.json`: written by `keystone prepare` for `keystone settle`.
const MARKER: &str = "launch.json";

fn millis(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Notes when `keystone prepare` ran and, with the port's folder, its newest
/// crash report then, so `keystone settle` can tell a new one.
pub fn write_marker(p: &Paths, port_dir: Option<&Path>) -> Result<(), String> {
    let v = serde_json::json!({
        "prepared": state::now_iso(),
        "prepared_ms": millis(std::time::SystemTime::now()),
        "port_dir": port_dir,
        "crash_baseline_ms": port_dir.and_then(newest_crash_report).map(millis),
    });
    std::fs::create_dir_all(&p.state).map_err(|e| e.to_string())?;
    std::fs::write(p.state.join(MARKER), serde_json::to_string_pretty(&v).unwrap() + "\n").map_err(|e| e.to_string())
}

/// Whether the port wrote a crash report since `keystone prepare`: newer than the
/// marker's baseline for this port folder, else newer than the prepare itself.
/// Without a marker or a port folder, no.
pub fn new_crash_report(p: &Paths, port_dir: Option<&Path>) -> bool {
    let Some(dir) = port_dir else { return false };
    let Some(m) = std::fs::read_to_string(p.state.join(MARKER)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
        return false;
    };
    let newest = newest_crash_report(dir).map(millis);
    let same_dir = m["port_dir"].as_str().is_some_and(|d| Path::new(d) == dir);
    if same_dir {
        return newest.is_some() && newest != m["crash_baseline_ms"].as_u64();
    }
    match (newest, m["prepared_ms"].as_u64()) {
        (Some(n), Some(at)) => n >= at,
        _ => false,
    }
}

/// The port folder `keystone prepare` was given, if any.
pub fn marker_port_dir(p: &Paths) -> Option<PathBuf> {
    let t = std::fs::read_to_string(p.state.join(MARKER)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&t).ok()?;
    v["port_dir"].as_str().map(PathBuf::from)
}

/// Removes the marker once the start it was for is settled.
pub fn clear_marker(p: &Paths) {
    let _ = std::fs::remove_file(p.state.join(MARKER));
}

/// An exit code as decimal (`-1073741819`) or hex (`0xC0000005`, as the i32 it is).
pub fn parse_exit_code(s: &str) -> Result<i32, String> {
    let t = s.trim();
    let n = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok().map(|v| v as i32),
        // Decimal, signed or as the unsigned value Windows shows (3221225477).
        None => t.parse::<i32>().ok().or_else(|| t.parse::<u32>().ok().map(|v| v as i32)),
    };
    n.ok_or_else(|| format!("--exit-code {s} is not a number (decimal or 0x-hex)"))
}

/// Exit codes that are Windows crash statuses (0xC0000005 and friends).
fn crash_code(code: Option<i32>) -> bool {
    code.is_some_and(|c| (c as u32) >= 0xC000_0000)
}

/// After the game closed: record the loader's results, and set aside the mod
/// behind a crash.
pub fn settle(p: &Paths, plan: &state::Plan, o: &mut Outcome, port_crash_report: bool) {
    let mut st = state::read_status(p);
    st.build = plan.build.clone();
    let results = state::read_results(p);
    let faults = state::read_faults(p);
    let loading = state::read_loading(p);
    // `prepare` removed loading.json, and the loader always writes it.
    o.loader_ran = Some(loading.is_some());
    if loading.is_none() {
        state::log_line(p, "keystone", "WARN", "load", "the port did not load Keystone's loader: no mods ran");
    }
    let now = state::now_iso();
    let set = |st: &mut Status, id: &str, state: State, stage: &str, reason: &str| {
        st.mods.insert(
            id.to_string(),
            Entry { state, stage: Some(stage.into()), reason: Some(reason.into()), since: Some(now.clone()), log: Some(format!("logs/{id}.log")) },
        );
    };
    for v in &plan.mods {
        match v.state {
            State::Broken => set(&mut st, &v.id, State::Broken, "check", &v.problems.join("; ")),
            State::Disabled => {
                st.mods.insert(v.id.clone(), Entry { state: State::Disabled, stage: None, reason: None, since: None, log: None });
            }
            _ => {}
        }
    }
    for (id, (state_word, reason)) in &results {
        match state_word.as_str() {
            "ok" => {
                st.mods.insert(id.clone(), Entry { state: State::Ok, stage: None, reason: None, since: None, log: Some(format!("logs/{id}.log")) });
            }
            "broken" => set(&mut st, id, State::Broken, "load", reason),
            "set-aside" => {
                set(&mut st, id, State::SetAside, "run", reason);
                o.set_aside.push(id.clone());
            }
            _ => {}
        }
    }
    // Who to blame for a crash: the mod being loaded when the game died, else
    // the last mod with a fault on a game thread.
    let died_loading = loading.as_ref().and_then(|(m, stage)| (stage != "running").then(|| m.clone()).flatten());
    // A fault on a game thread only counts when the game really went down: code may
    // fault on purpose and handle it.
    o.crashed = crash_code(o.exit_code) || port_crash_report || died_loading.is_some();
    let game_thread_fault = faults.iter().rev().find(|f| f.kind == "in-game-thread").filter(|_| o.crashed);
    let blame = died_loading
        .map(|id| (id, "the game closed while this mod was loading".to_string()))
        .or_else(|| game_thread_fault.map(|f| (f.id.clone(), format!("{} at {}{} on a game thread", f.what, f.id, f.offset))));
    if let Some((id, why)) = &blame {
        set(&mut st, id, State::SetAside, "crash", why);
        state::log_line(p, id, "ERROR", "crash", &format!("the game closed: {why}. Set aside; `keystone fix {id}` tries it again"));
        if !o.set_aside.contains(id) {
            o.set_aside.push(id.clone());
        }
    } else if crash_code(o.exit_code) {
        state::log_line(p, "keystone", "WARN", "crash", &format!("the game crashed (exit 0x{:08X}) but no mod was running code at the time: likely not a mod", o.exit_code.unwrap() as u32));
    }
    o.blamed = blame;
    st.port = None;
    let _ = state::write_status(p, &mut st);
    state::log_line(p, "keystone", "INFO", "play", &format!("the game closed (exit {:?}); {} set aside", o.exit_code, o.set_aside.len()));
}

/// Moves a mod folder between `mods\` and `mods\.disabled\`.
pub fn move_mod(p: &Paths, id: &str, enable: bool) -> Result<(), String> {
    let (from, to) = if enable { (p.disabled.join(id), p.mods.join(id)) } else { (p.mods.join(id), p.disabled.join(id)) };
    if !from.is_dir() {
        return Err(format!("{id} is not {}", if enable { "turned off" } else { "installed and on" }));
    }
    if to.exists() {
        return Err(format!("{} already exists", to.display()));
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&from, &to).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest file `model::is_pe64` takes for a 64-bit DLL.
    fn fake_dll(path: &Path) {
        let mut b = vec![0u8; 0x80];
        b[0..2].copy_from_slice(b"MZ");
        b[0x3c] = 0x40;
        b[0x40..0x44].copy_from_slice(b"PE\0\0");
        b[0x44..0x46].copy_from_slice(&0x8664u16.to_le_bytes());
        std::fs::write(path, b).unwrap();
    }

    fn put_mod(p: &Paths, id: &str, extra: &str) {
        let d = p.mods.join(id);
        std::fs::create_dir_all(&d).unwrap();
        fake_dll(&d.join("m.dll"));
        std::fs::write(
            d.join("mod.json"),
            format!(
                r#"{{"spec":1,"id":"{id}","name":"x","version":"1.0.0","authors":["a"],"license":"MIT",
                "kind":"plugin","entry":"m.dll","framework":{{"id":"native"}},"builds":["*"]{extra}}}"#
            ),
        )
        .unwrap();
    }

    fn plan(p: &Paths) -> state::Plan {
        state::check(p, None, &state::read_status(p))
    }

    #[test]
    fn exit_codes() {
        assert_eq!(parse_exit_code("0").unwrap(), 0);
        assert_eq!(parse_exit_code("1").unwrap(), 1);
        assert_eq!(parse_exit_code("0xc0000005").unwrap(), 0xC000_0005u32 as i32);
        assert_eq!(parse_exit_code("0XC0000005").unwrap(), 0xC000_0005u32 as i32);
        assert_eq!(parse_exit_code("-1073741819").unwrap(), 0xC000_0005u32 as i32);
        assert_eq!(parse_exit_code("3221225477").unwrap(), 0xC000_0005u32 as i32);
        assert!(parse_exit_code("crash").is_err());
        assert!(parse_exit_code("0x").is_err());
    }

    #[test]
    fn prepare_then_settle_blames_the_mod_that_was_loading() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(t.path());
        let loader = t.path().join("loader.dll");
        fake_dll(&loader);
        std::env::set_var("KEYSTONE_LOADER", &loader);
        put_mod(&p, "a.lib", "");
        put_mod(&p, "a.phone", r#","requires":{"a.lib":"*"},"port":{"needs":["phone-media"]}"#);
        put_mod(&p, "a.bad", r#","requires":{"a.missing":"*"}"#);
        let plan1 = plan(&p);
        let r = prepare_launch(&p, &plan1).unwrap();
        assert_eq!(r.planned, vec!["a.lib", "a.phone"]);
        assert_eq!(r.skipped, vec!["a.bad"]);
        assert_eq!(r.needs_port_features, vec!["a.phone"]);
        assert_eq!(r.env.get("LARP_MODS_DIR").map(PathBuf::from), Some(p.boot.clone()));
        assert!(r.loader.is_file());
        let boot = std::fs::read_to_string(p.boot.join("boot.txt")).unwrap();
        assert!(boot.find("a.lib").unwrap() < boot.find("a.phone").unwrap(), "{boot}");

        // The game died while a.phone was loading.
        std::fs::write(p.state.join("loading.json"), r#"{"mod":"a.phone","stage":"attach"}"#).unwrap();
        let plan2 = plan(&p);
        let o = finish(&p, &plan2, planned(&plan2), Some(0xC000_0005u32 as i32), false, String::new(), false);
        assert!(o.crashed);
        assert_eq!(o.blamed.as_ref().map(|b| b.0.as_str()), Some("a.phone"));
        assert_eq!(o.set_aside, vec!["a.phone"]);
        assert_eq!(state::read_status(&p).mods["a.phone"].state, State::SetAside);
        // The next prepare leaves it out.
        let r = prepare_launch(&p, &plan(&p)).unwrap();
        assert_eq!(r.planned, vec!["a.lib"]);
    }

    #[test]
    fn a_port_with_only_a_mods_folder_gets_the_loader_there() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(&t.path().join("game"));
        std::fs::create_dir_all(&p.boot).unwrap();
        fake_dll(&p.boot.join(LOADER_DLL));
        let port = t.path().join("port");
        std::fs::create_dir_all(port.join("bin")).unwrap();
        let exe = port.join("bin/larp.exe");
        std::fs::write(&exe, "LARP_NO_MODS").unwrap();
        let placed = port.join("bin/mods").join(LOADER_DLL);
        let prepared = || Prepared { env: Default::default(), planned: vec![], skipped: vec![], needs_port_features: vec![], loader: PathBuf::new(), warnings: vec![] };
        let mut r = prepared();
        hook_for_launcher(&p, &port, &mut r).unwrap();
        assert!(placed.is_file() && r.env.contains_key(BOOT_VAR) && r.warnings.is_empty());
        unhook_for_launcher(&port);
        assert!(!placed.exists());
        std::fs::write(&exe, "LARP_MODS_DIR").unwrap();
        assert_eq!(hook_port(&p, &exe).unwrap(), Hook::Env);
        std::fs::write(&exe, "nothing").unwrap();
        let mut r = prepared();
        hook_for_launcher(&p, &port, &mut r).unwrap();
        assert!(!placed.exists() && r.warnings.len() == 1);
    }

    #[test]
    fn clean_exit_sets_nothing_aside() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(t.path());
        put_mod(&p, "a.one", "");
        std::fs::create_dir_all(&p.state).unwrap();
        std::fs::write(p.state.join("results.txt"), "a.one\tok\n").unwrap();
        let pl = plan(&p);
        let o = finish(&p, &pl, planned(&pl), Some(0), false, String::new(), false);
        assert!(!o.crashed && o.blamed.is_none() && o.set_aside.is_empty());
        assert_eq!(o.loader_ran, Some(false), "no loading.json: the loader never ran");
        assert_eq!(state::read_status(&p).mods["a.one"].state, State::Ok);
    }

    #[test]
    fn marker_tells_a_new_crash_report() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(&t.path().join("game"));
        let port = t.path().join("port");
        let crashes = port.join("crashes");
        std::fs::create_dir_all(&crashes).unwrap();
        std::fs::write(crashes.join("old.txt"), "old").unwrap();
        // No marker: nothing to compare with.
        assert!(!new_crash_report(&p, Some(&port)));
        write_marker(&p, Some(&port)).unwrap();
        assert_eq!(marker_port_dir(&p).as_deref(), Some(port.as_path()));
        assert!(!new_crash_report(&p, Some(&port)), "the old report is the baseline");
        assert!(!new_crash_report(&p, None));
        let f = std::fs::File::create(crashes.join("new.txt")).unwrap();
        f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
        drop(f);
        assert!(new_crash_report(&p, Some(&port)));
        clear_marker(&p);
        assert!(!new_crash_report(&p, Some(&port)));
    }
}
