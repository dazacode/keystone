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
    let mut handed: std::collections::BTreeMap<PathBuf, Vec<(String, PathBuf)>> = Default::default();
    for id in &plan.order {
        let v = plan.mods.iter().find(|v| &v.id == id).unwrap();
        let Some(entry) = &v.entry else { continue };
        match &v.handed_to {
            None => {
                let fw = if v.kind == "framework" { "\tframework" } else { "" };
                list.push_str(&format!("{id}\t{entry}{fw}\r\n"))
            }
            Some((fw, provider)) => {
                let pdir = plan.mods.iter().find(|x| &x.id == provider).map(|x| x.dir.clone()).unwrap();
                let plugins = framework_plugins(fw, &pdir).ok_or_else(|| format!("Keystone cannot hand mods to {fw} yet"))?;
                handed.entry(plugins).or_default().push((id.clone(), PathBuf::from(entry)));
            }
        }
        started.push(id.clone());
    }
    // Every framework plugins folder Keystone placed files in before, plus today's.
    let mut folders: Vec<PathBuf> = handed.keys().cloned().collect();
    for v in &plan.mods {
        for fw in ["scripthook-vi"] {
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

/// Where a framework, installed in `provider_dir`, loads its plugins from.
fn framework_plugins(fw: &str, provider_dir: &Path) -> Option<PathBuf> {
    match fw {
        "scripthook-vi" => Some(provider_dir.join("shvi").join("plugins")),
        _ => None,
    }
}

/// Makes `folder` hold exactly the files Keystone hands it (`<id>.<ext>`),
/// leaving the framework's own files alone. A list of what Keystone placed is
/// kept in the folder, so turned-off or set-aside mods are taken out again.
fn place(folder: &Path, mods: &[(String, PathBuf)]) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let list = folder.join(PLACED);
    let before: Vec<String> = std::fs::read_to_string(&list).unwrap_or_default().lines().map(String::from).collect();
    let mut now = Vec::new();
    for (id, src) in mods {
        let ext = src.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "asi".into());
        let name = format!("{id}.{ext}");
        let dst = folder.join(&name);
        if std::fs::read(src).ok() != std::fs::read(&dst).ok() {
            std::fs::copy(src, &dst).map_err(|e| format!("cannot place {id} for its framework: {e}"))?;
        }
        now.push(name);
    }
    for old in before.iter().filter(|b| !now.contains(b)) {
        let _ = std::fs::remove_file(folder.join(old));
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
    let mut cmd = port_command(cfg, p, port)?;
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
