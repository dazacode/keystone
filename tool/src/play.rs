//! `keystone play`: check, write the load list, start the port with the loader,
//! wait, then turn what the loader saw into `status.json`.

use crate::game::{Config, Paths, Port};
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
        }
        other => return Err(format!("port kind \"{other}\" has no way to load the loader yet (vodka and larp do)")),
    }
    Ok(c)
}

/// Starts the port and waits for it. `on_start` gets the process id.
pub fn run(cfg: &Config, p: &Paths, port: &Port, plan: &state::Plan, clean: bool) -> Result<Outcome, String> {
    let started = if clean { Vec::new() } else { prepare(p, plan)? };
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
    let crashes_before = newest_crash_report(port);
    let status = cmd.spawn().map_err(|e| format!("cannot start the port: {e}"))?.wait().map_err(|e| e.to_string())?;
    let code = status.code();
    let skipped = plan.mods.iter().filter(|v| v.state != State::Ok).map(|v| v.id.clone()).collect();
    let port_crash_report = newest_crash_report(port) != crashes_before;
    let mut o = Outcome { planned: started, skipped, exit_code: code, crashed: false, blamed: None, set_aside: vec![], port_log: port_log.display().to_string() };
    if !clean {
        settle(p, plan, &mut o, port_crash_report);
    }
    Ok(o)
}

/// The newest file in the port's `crashes` folder (larp-family ports write crash reports there).
fn newest_crash_report(port: &Port) -> Option<std::time::SystemTime> {
    std::fs::read_dir(port.dir.join("crashes")).ok()?.flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max()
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
