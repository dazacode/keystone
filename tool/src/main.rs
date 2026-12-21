//! keystone: one tool for a GTA VI game folder's `mods\`.
//! Run it alone for the TUI; run it with a command for the CLI (`--json` on
//! every command, for scripts and AI agents). Exit codes: 0 ok, 1 refused,
//! 2 usage error, 3 failure.

mod game;
mod model;
mod pack;
mod play;
mod ports;
mod setup;
mod state;
mod tui;
mod vicerpf;

use clap::{Parser, Subcommand};
use game::{Config, Paths};
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "keystone", version, about = "One mods folder for every GTA VI build. Run without a command for the TUI.")]
struct Cli {
    /// The game folder (the one with game_scarlett_master.exe). Default: from `keystone init`.
    #[arg(long, global = true)]
    game: Option<PathBuf>,
    /// Print JSON (for scripts and AI agents).
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Asks for the game and port folders, checks them and says what is ready.
    Setup,
    /// Remember the game folder and the port that starts it (`setup` without questions).
    Init {
        /// vodka or larp (also larp-more-better). Default: found from --port-dir.
        #[arg(long)]
        port: Option<String>,
        #[arg(long)]
        port_dir: Option<PathBuf>,
        /// The port's program, inside --port-dir, when it has another name.
        #[arg(long)]
        port_exe: Option<String>,
        /// series-s or series-x (larp-family ports).
        #[arg(long)]
        console: Option<String>,
        /// Extra argument for the port (repeat for more).
        #[arg(long = "arg", allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The mods and their state.
    List,
    /// Check every mod against the game and each other; changes nothing.
    Check,
    /// Check, then start the game with the mods that passed; record what happened.
    Play {
        /// Start without any mods.
        #[arg(long)]
        clean: bool,
    },
    /// For launchers that start the port themselves: check, then write the loader and the
    /// load list (no port build, nothing started). Prints the environment for the port.
    Prepare {
        /// The port's folder: notes its newest crash report, so `settle` can tell a new one.
        #[arg(long)]
        port_dir: Option<PathBuf>,
    },
    /// For launchers, after the port they started closed: record what the loader saw and
    /// set aside the mod behind a crash.
    Settle {
        /// The port process's exit code: decimal or 0x-hex (0xC0000005).
        #[arg(long, allow_hyphen_values = true)]
        exit_code: String,
        /// The port's folder (default: the one given to `prepare`, else `keystone init`'s).
        #[arg(long)]
        port_dir: Option<PathBuf>,
        /// The port's output, if the launcher kept it (shown in the outcome).
        #[arg(long)]
        port_log: Option<PathBuf>,
    },
    /// A mod's log (or Keystone's own, without an id).
    Log {
        id: Option<String>,
        #[arg(short = 'n', default_value_t = 40)]
        lines: usize,
    },
    /// Everything that is wrong, and what to do about it.
    Doctor,
    /// Try a set-aside or broken mod again: check it, and clear "set aside" if it passes.
    Fix {
        id: String,
        /// Needed to change anything.
        #[arg(long)]
        yes: bool,
    },
    /// Turn a mod back on.
    Enable { id: String },
    /// Turn a mod off (moves it to mods\.disabled).
    Disable { id: String },
    /// Check one mod folder (for creators).
    Validate { dir: PathBuf },
    /// Zip a mod folder for a release and print its SHA-256.
    Pack {
        dir: PathBuf,
        #[arg(long, default_value = "dist")]
        out: PathBuf,
    },
    /// Port features mods need (docs/spec/ports.md): what is needed and built.
    Port {
        #[command(subcommand)]
        action: Option<PortCmd>,
    },
    /// Make a loose .dll/.asi into a mod folder.
    Convert {
        file: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long, default_value = "unknown")]
        author: String,
    },
}

#[derive(Subcommand)]
enum PortCmd {
    /// Build the port from its source with the patches the mods need (or --feature).
    Build {
        /// A feature to build in (repeat for more). Default: what the mods that are on need.
        #[arg(long = "feature")]
        features: Vec<String>,
    },
}

/// A failure with its exit code.
struct Fail(u8, String);

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail(3, s)
    }
}

fn main() -> ExitCode {
    // Started by a double-click, the window closes with the program: keep what it says readable.
    let hold = setup::owns_window();
    if hold {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| {
            default(i);
            setup::wait_for_enter();
        }));
    }
    let cli = Cli::parse();
    let json = cli.json;
    let result = run(cli);
    let failed = result.is_err();
    let code = report(result, json);
    if hold && failed {
        setup::wait_for_enter();
    }
    code
}

fn report(result: Result<(), Fail>, json: bool) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(code, msg)) => {
            if json {
                println!("{}", serde_json::json!({ "ok": false, "error": msg, "exit": code }));
            }
            eprintln!("keystone: {msg}");
            ExitCode::from(code)
        }
    }
}

fn out<T: Serialize>(json: bool, value: &T, text: impl FnOnce()) {
    if json {
        println!("{}", serde_json::to_string_pretty(value).unwrap());
    } else {
        text();
    }
}

pub struct Ctx {
    pub cfg: Config,
    pub paths: Paths,
    pub build: Result<String, String>,
}

fn ctx(game: Option<PathBuf>) -> Result<Ctx, Fail> {
    let mut cfg = game::load_config().unwrap_or_default();
    if let Some(g) = game {
        cfg.game = g;
    }
    if cfg.game.as_os_str().is_empty() {
        return Err(Fail(2, "no game folder: run `keystone setup`, or keystone init --game <folder>".into()));
    }
    if !cfg.game.is_dir() {
        return Err(Fail(3, format!("the game folder {} is missing", cfg.game.display())));
    }
    let paths = Paths::new(&cfg.game);
    let build = game::detect_build(&cfg.game);
    Ok(Ctx { cfg, paths, build })
}

fn run(cli: Cli) -> Result<(), Fail> {
    let json = cli.json;
    let Some(cmd) = cli.cmd else {
        if !json && cli.game.is_none() && setup::needed() && std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            setup::run()?;
            println!("\nPress Enter to open Keystone.");
            setup::read_line();
        }
        let c = ctx(cli.game)?;
        return tui::run(c).map_err(|e| Fail(3, e));
    };
    match cmd {
        Cmd::Setup => {
            if json {
                return Err(Fail(2, "setup asks questions: use keystone init --game <folder> --port-dir <folder> --json".into()));
            }
            setup::run()?;
        }
        Cmd::Init { port, port_dir, port_exe, console, args } => {
            let game = cli.game.ok_or_else(|| Fail(2, "init needs --game <folder>".into()))?;
            let game = game::find_game(&game).ok_or_else(|| Fail(3, format!("{} has no {}", game.display(), game::GAME_EXE)))?;
            let mut cfg = game::load_config().unwrap_or_default();
            cfg.game = game;
            if port_dir.is_none() && (port.is_some() || port_exe.is_some()) {
                return Err(Fail(2, "--port and --port-exe need --port-dir".into()));
            }
            if let Some(dir) = port_dir {
                let (kind, dir) = match (port, game::find_port(&dir)) {
                    _ if port_exe.is_some() => ("larp".to_string(), dir),
                    (None, Some((k, d))) => (k.to_string(), d),
                    (Some(k), Some((f, d))) if k == f => (k, d),
                    (Some(k), _) => (k, dir),
                    (None, None) => return Err(Fail(3, format!("no port in {}: it has no vodka.exe or larp.exe (another program name: --port-exe <file>)", dir.display()))),
                };
                let mut p = game::port_defaults(&kind, &dir);
                if port_exe.is_some() {
                    p.exe = port_exe;
                }
                if let Some(e) = p.exe.as_ref().filter(|e| !p.dir.join(e).is_file()) {
                    return Err(Fail(3, format!("the port program {} is missing: check --port and --port-dir", p.dir.join(e).display())));
                }
                if let Some(c) = console {
                    if let Some(i) = p.args.iter().position(|a| a == "--console") {
                        p.args[i + 1] = c;
                    }
                }
                p.args.extend(args);
                cfg.port = Some(p);
            }
            std::fs::create_dir_all(cfg.game.join("mods")).map_err(|e| Fail(3, e.to_string()))?;
            game::save_config(&cfg).map_err(|e| Fail(3, e.to_string()))?;
            let build = game::detect_build(&cfg.game);
            out(json, &serde_json::json!({ "ok": true, "config": cfg, "build": build.as_ref().ok() }), || {
                println!("Saved {}", game::config_path().display());
                setup::summary(&cfg);
            });
        }
        Cmd::List => {
            let c = ctx(cli.game)?;
            let st = state::read_status(&c.paths);
            let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
            out(json, &plan.mods, || {
                if plan.mods.is_empty() {
                    println!("No mods in {}", c.paths.mods.display());
                }
                for v in &plan.mods {
                    println!("{:<10} {}{}", v.state.word(), v.id, v.problems.first().map(|p| format!("  ({p})")).unwrap_or_default());
                }
            });
        }
        Cmd::Check => {
            let c = ctx(cli.game)?;
            let st = state::read_status(&c.paths);
            let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
            out(json, &plan, || print_plan(&c, &plan));
        }
        Cmd::Play { clean } => {
            let c = ctx(cli.game)?;
            let port = c.cfg.port.clone().ok_or_else(|| Fail(2, "no port set: run `keystone setup`, or keystone init --game <folder> --port-dir <folder>".into()))?;
            if let Err(e) = &c.build {
                return Err(Fail(1, format!("refusing to start: {e}")));
            }
            let st = state::read_status(&c.paths);
            let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
            if !json {
                print_plan(&c, &plan);
                println!("Starting {}... (close the game to come back here)", port.kind);
            }
            let o = play::run(&c.cfg, &c.paths, &port, &plan, clean)?;
            out(json, &o, || print_outcome(&o));
        }
        Cmd::Prepare { port_dir } => {
            let c = ctx(cli.game)?;
            if let Err(e) = &c.build {
                return Err(Fail(1, format!("refusing to prepare: {e}")));
            }
            if !play::loader_source().is_some_and(|l| l.is_file()) {
                return Err(Fail(1, "keystone-loader.dll is not beside keystone.exe (or set KEYSTONE_LOADER)".into()));
            }
            let st = state::read_status(&c.paths);
            let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
            let mut r = play::prepare_launch(&c.paths, &plan)?;
            if let Some(d) = &port_dir {
                play::hook_for_launcher(&c.paths, d, &mut r)?;
            }
            for w in &r.warnings {
                state::log_line(&c.paths, "keystone", "WARN", "port", w);
            }
            play::write_marker(&c.paths, port_dir.as_deref())?;
            state::log_line(
                &c.paths,
                "keystone",
                "INFO",
                "play",
                &format!("prepared {} mod(s) for a launcher to start the port{}", r.planned.len(), if r.needs_port_features.is_empty() { "" } else { " (some need port features a stock port lacks)" }),
            );
            if !r.needs_port_features.is_empty() {
                state::log_line(&c.paths, "keystone", "WARN", "port", &format!("port features needed by {}; a stock port started by a launcher does not have them", r.needs_port_features.join(", ")));
            }
            out(json, &r, || {
                print_plan(&c, &plan);
                println!("Prepared {} mod(s). Start the port with:", r.planned.len());
                for (k, v) in &r.env {
                    println!("  {k}={v}");
                }
                println!("Loader: {}", r.loader.display());
                if !r.needs_port_features.is_empty() {
                    println!("Warning: these mods need port features a stock port does not have: {} (keystone port).", r.needs_port_features.join(", "));
                }
                for w in &r.warnings {
                    println!("Warning: {w}");
                }
                println!("When the port closes: keystone settle --exit-code <code>");
            });
        }
        Cmd::Settle { exit_code, port_dir, port_log } => {
            let c = ctx(cli.game)?;
            let code = play::parse_exit_code(&exit_code).map_err(|e| Fail(2, e))?;
            let st = state::read_status(&c.paths);
            let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
            let port_dir = port_dir.or_else(|| play::marker_port_dir(&c.paths)).or_else(|| c.cfg.port.as_ref().map(|p| p.dir.clone()));
            let crash_report = play::new_crash_report(&c.paths, port_dir.as_deref());
            let log = port_log.map(|l| l.display().to_string()).unwrap_or_default();
            let o = play::finish(&c.paths, &plan, play::planned(&plan), Some(code), crash_report, log, false);
            if let Some(d) = &port_dir {
                play::unhook_for_launcher(d);
            }
            play::clear_marker(&c.paths);
            out(json, &o, || print_outcome(&o));
        }
        Cmd::Port { action } => {
            let c = ctx(cli.game)?;
            let port = c.cfg.port.clone().ok_or_else(|| Fail(2, "no port set: run `keystone setup`, or keystone init --game <folder> --port-dir <folder>".into()))?;
            let st = state::read_status(&c.paths);
            let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
            match action {
                None => {
                    let needs = ports::needed(&plan);
                    let version = ports::port_version(&port);
                    let built = ports::cached(&c.paths);
                    out(json, &serde_json::json!({ "port": port.kind, "version": version, "needs": needs, "built": built }), || {
                        println!("Port:   {} {}", port.kind, version.clone().unwrap_or_else(|| "(version unknown)".into()));
                        if needs.is_empty() {
                            println!("Needs:  nothing (no mod that is on needs a port feature)");
                        }
                        for (f, ids) in &needs {
                            let patch = version.as_deref().and_then(|v| ports::find_patch(&port.kind, f, v));
                            println!("Needs:  {f}  for {}  (patch: {})", ids.join(", "), patch.map(|q| q.display().to_string()).unwrap_or_else(|| "none".into()));
                        }
                        for b in &built {
                            println!("Built:  {} {} with {}  ({})", b.kind, b.version, b.features.join(", "), b.built);
                        }
                    });
                }
                Some(PortCmd::Build { features }) => {
                    let b = ports::build(&c.paths, &port, &plan, &features, &|s| if !json { println!("{s}") })?;
                    out(json, &b, || println!("Built {} {} with {}. `keystone play` uses it while a mod needs it.", b.kind, b.version, b.features.join(", ")));
                }
            }
        }
        Cmd::Log { id, lines } => {
            let c = ctx(cli.game)?;
            let who = id.unwrap_or_else(|| "keystone".into());
            let path = c.paths.mod_log(&who);
            let t = state::tail(&path, lines);
            out(json, &serde_json::json!({ "id": who, "file": path, "lines": t }), || {
                if t.is_empty() {
                    println!("No log for {who} yet.");
                }
                for l in &t {
                    println!("{l}");
                }
            });
        }
        Cmd::Doctor => {
            let c = ctx(cli.game)?;
            let d = doctor(&c);
            let bad = d.iter().any(|f| f.level == "error");
            out(json, &d, || {
                if d.is_empty() {
                    println!("Nothing wrong found.");
                }
                for f in &d {
                    println!("[{}] {}\n        -> {}", f.level, f.what, f.fix);
                }
            });
            if bad && !json {
                return Err(Fail(1, "problems found".into()));
            }
        }
        Cmd::Fix { id, yes } => {
            let c = ctx(cli.game)?;
            let mut st = state::read_status(&c.paths);
            let mut fresh = st.clone();
            fresh.mods.remove(&id);
            let plan = state::check(&c.paths, c.build.as_deref().ok(), &fresh);
            let v = plan.mods.iter().find(|v| v.id == id).ok_or_else(|| Fail(3, format!("no mod {id}")))?;
            if v.state != state::State::Ok {
                let r = serde_json::json!({ "id": id, "fixed": false, "problems": v.problems });
                out(json, &r, || {
                    println!("{id} still has problems; Keystone cannot fix these itself:");
                    for p in &v.problems {
                        println!("  - {p}");
                    }
                });
                return Err(Fail(3, format!("{id} is not fixed")));
            }
            if !yes {
                return Err(Fail(1, format!("{id} passes its checks now; run again with --yes to clear \"set aside\" and load it next time")));
            }
            st.mods.remove(&id);
            state::write_status(&c.paths, &mut st).map_err(|e| Fail(3, e.to_string()))?;
            state::log_line(&c.paths, &id, "INFO", "fix", "checks pass: cleared, it loads at the next start");
            out(json, &serde_json::json!({ "id": id, "fixed": true }), || println!("{id}: checks pass, it loads at the next start."));
        }
        Cmd::Enable { id } => {
            let c = ctx(cli.game)?;
            play::move_mod(&c.paths, &id, true).map_err(|e| Fail(3, e))?;
            out(json, &serde_json::json!({ "id": id, "enabled": true }), || println!("{id} is on."));
        }
        Cmd::Disable { id } => {
            let c = ctx(cli.game)?;
            play::move_mod(&c.paths, &id, false).map_err(|e| Fail(3, e))?;
            out(json, &serde_json::json!({ "id": id, "enabled": false }), || println!("{id} is off."));
        }
        Cmd::Validate { dir } => {
            let m = model::read_manifest(&dir).map_err(|e| Fail(3, e))?;
            let folder = dir.file_name().map(|f| f.to_string_lossy().into_owned());
            let p = model::validate(&m, &dir, folder.as_deref());
            out(json, &serde_json::json!({ "id": m.id, "ok": p.is_empty(), "problems": p }), || {
                if p.is_empty() {
                    println!("{} is valid.", m.id);
                }
                for x in &p {
                    println!("  - {x}");
                }
            });
            if !p.is_empty() {
                return Err(Fail(3, format!("{} has {} problem(s)", m.id, p.len())));
            }
        }
        Cmd::Pack { dir, out: dest } => {
            let (zip, sha) = pack::pack(&dir, &dest).map_err(|e| Fail(3, e))?;
            out(json, &serde_json::json!({ "file": zip, "sha256": sha }), || {
                println!("{}\nsha256 {sha}", zip.display());
                println!("Upload it as a release asset, then put its link and this sha256 in mod.json's \"release\".");
            });
        }
        Cmd::Convert { file, id, author } => {
            let c = ctx(cli.game)?;
            let dir = pack::convert(&file, &c.paths.mods, &id, &author).map_err(|e| Fail(3, e))?;
            out(json, &serde_json::json!({ "id": id, "dir": dir }), || {
                println!("Made {}. Fill in its mod.json (name, version, license, builds) and check it with keystone check.", dir.display())
            });
        }
    }
    Ok(())
}

fn print_outcome(o: &play::Outcome) {
    println!("The game closed (exit {}).", o.exit_code.map(|c| format!("0x{:08X}", c as u32)).unwrap_or("?".into()));
    if o.loader_ran == Some(false) {
        println!("The port did not load Keystone's loader, so no mods ran. Run `keystone doctor`.");
    }
    if let Some((id, why)) = &o.blamed {
        println!("Crash caused by {id}: {why}. It is set aside for the next start.");
    } else if o.crashed {
        println!("The game crashed, but no mod was running code at the time.");
    }
    for id in &o.set_aside {
        println!("Set aside: {id}  (keystone log {id})");
    }
}

fn print_plan(c: &Ctx, plan: &state::Plan) {
    println!("Game:  {} ({})", c.paths.game.display(), c.build.clone().unwrap_or_else(|e| e));
    for v in &plan.mods {
        println!("{:<10} {}", v.state.word(), v.id);
        for p in &v.problems {
            println!("           - {p}");
        }
    }
    if !plan.order.is_empty() {
        println!("Load order: {}", plan.order.join(" -> "));
    }
    for n in &plan.notes {
        println!("Note: {n}");
    }
}

#[derive(Serialize)]
pub struct Finding {
    pub level: &'static str,
    pub what: String,
    pub fix: String,
}

pub fn doctor(c: &Ctx) -> Vec<Finding> {
    let mut d = Vec::new();
    let mut add = |level, what: String, fix: &str| d.push(Finding { level, what, fix: fix.into() });
    if let Err(e) = &c.build {
        add("error", format!("game build: {e}"), "point --game at the folder with the game program, or add the build to the list");
    }
    match &c.cfg.port {
        None => add("error", "no port set".into(), "run `keystone setup`"),
        Some(p) => {
            if !p.exe.as_ref().is_some_and(|e| p.dir.join(e).is_file()) {
                add("error", format!("the port program is missing in {}", p.dir.display()), "run `keystone setup` and give the port's folder");
            } else if let Some(exe) = p.exe.as_ref().map(|e| p.dir.join(e)).filter(|e| game::mods_hook(e) == game::Hook::None) {
                add("error", play::no_hook(&exe), "update the port, then run `keystone setup`");
            }
        }
    }
    if play::loader_source().is_none() {
        add("error", "keystone-loader.dll is not beside keystone.exe".into(), "put it there (it ships in the same zip)");
    }
    for dir in game::unguarded_folders(c.cfg.port.as_ref()) {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                if n == play::LOADER_DLL {
                    continue; // left by a start that did not finish: idle without Keystone
                }
                if n.ends_with(".dll") || n.ends_with(".asi") {
                    add(
                        "warn",
                        format!("{} loads without Keystone's guard (the port loads its own folder {})", e.file_name().to_string_lossy(), dir.display()),
                        "keystone convert <file> --id <author>.<name>, then remove it from that folder",
                    );
                }
            }
        }
    }
    let st = state::read_status(&c.paths);
    let plan = state::check(&c.paths, c.build.as_deref().ok(), &st);
    for v in &plan.mods {
        match v.state {
            state::State::Broken => add("error", format!("{} is broken: {}", v.id, v.problems.join("; ")), "fix its mod.json or files, then keystone check"),
            state::State::SetAside => add("warn", format!("{} is set aside: {}", v.id, v.problems.join("; ")), "keystone log <id> to see why; keystone fix <id> --yes to try again"),
            _ => {}
        }
    }
    for n in plan.notes {
        add("info", n, "keystone convert <file> --id <author>.<name>");
    }
    for f in state::read_faults(&c.paths).iter().filter(|f| f.kind == "in-game-thread") {
        add("warn", format!("last run: {} {} at {}{} on a game thread", f.at, f.what, f.id, f.offset), "this mod can crash the game; keystone log <id>");
    }
    d
}
