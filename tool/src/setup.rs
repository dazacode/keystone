//! `keystone setup`: asks for the two folders Keystone needs, checks them and
//! says what is ready. Also runs when `keystone.exe` is opened before it knows them.

use crate::game::{self, Config, Hook, Paths, Port};
use crate::{play, state, Fail};
use std::io::Write;
use std::path::Path;

/// Whether this process is alone in its console: started by a double-click, so
/// the window closes the moment the program ends.
#[cfg(windows)]
pub fn owns_window() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut ids = [0u32; 2];
    // SAFETY: `ids` holds the two entries the count says.
    let n = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
    n == 1 && std::io::IsTerminal::is_terminal(&std::io::stdin())
}

#[cfg(not(windows))]
pub fn owns_window() -> bool {
    false
}

/// A line from the player; `None` when there is no more input.
pub fn read_line() -> Option<String> {
    let mut s = String::new();
    match std::io::stdin().read_line(&mut s) {
        Ok(n) if n > 0 => Some(s),
        _ => None,
    }
}

pub fn wait_for_enter() {
    eprintln!("\nPress Enter to close this window.");
    read_line();
}

fn port_ready(cfg: &Config) -> bool {
    cfg.port.as_ref().is_some_and(|p| p.exe.as_ref().is_some_and(|e| p.dir.join(e).is_file()))
}

/// Whether the saved folders are missing or no longer there.
pub fn needed() -> bool {
    let cfg = game::load_config().unwrap_or_default();
    !cfg.game.join(game::GAME_EXE).is_file() || !port_ready(&cfg)
}

/// Asks until `check` takes the answer. Enter alone keeps `current` or, when
/// `skip` allows it, gives `None`.
fn ask<T>(question: &str, current: Option<&Path>, skip: Option<&str>, check: impl Fn(&Path) -> Result<T, String>) -> Result<Option<T>, Fail> {
    println!("\n{question}");
    if let Some(c) = current {
        println!("  Enter alone keeps {}", c.display());
    } else if let Some(s) = skip {
        println!("  {s}");
    }
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        let line = read_line().ok_or_else(|| Fail(2, "setup stopped: nothing was saved".into()))?;
        let given = game::clean_path(&line);
        let path = match (given.as_os_str().is_empty(), current) {
            (false, _) => given.as_path(),
            (true, Some(c)) => c,
            (true, None) if skip.is_some() => return Ok(None),
            (true, None) => continue,
        };
        match check(path) {
            Ok(v) => return Ok(Some(v)),
            Err(e) => println!("  {e}"),
        }
    }
}

/// The port in a folder the player gave. The saved one keeps its arguments.
fn port_at(path: &Path, saved: Option<&Port>) -> Result<Port, String> {
    if let Some(p) = saved.filter(|p| p.dir == path && p.exe.as_ref().is_some_and(|e| p.dir.join(e).is_file())) {
        return Ok(p.clone());
    }
    let (kind, dir) = game::find_port(path)
        .ok_or_else(|| format!("No vodka.exe or larp.exe in {}. Give the folder you unzipped the port into.", path.display()))?;
    Ok(match saved {
        Some(p) if p.dir == dir && p.kind == kind => p.clone(),
        _ => game::port_defaults(kind, &dir),
    })
}

pub fn run() -> Result<(), Fail> {
    let mut cfg = game::load_config().unwrap_or_default();
    println!("Keystone setup: two folders. Paste a path, or drag the folder into this window, then press Enter.");
    let current = Some(cfg.game.clone()).filter(|g| g.join(game::GAME_EXE).is_file());
    let found = ask(&format!("1. Your game folder (the one with {})", game::GAME_EXE), current.as_deref(), None, |p| {
        game::find_game(p).ok_or_else(|| format!("No {} in {}.", game::GAME_EXE, p.display()))
    })?;
    if let Some(g) = found {
        cfg.game = g;
    }
    let current = if port_ready(&cfg) { cfg.port.as_ref().map(|p| p.dir.clone()) } else { None };
    let port = ask(
        "2. Your port's folder (VODKA, larp or larp-more-better: the program that starts the game)",
        current.as_deref(),
        Some("Enter alone skips this, if a launcher such as VILauncher starts the game for you"),
        |p| port_at(p, cfg.port.as_ref()),
    )?;
    cfg.port = port;
    std::fs::create_dir_all(cfg.game.join("mods")).map_err(|e| Fail(3, format!("cannot create the mods folder: {e}")))?;
    game::save_config(&cfg).map_err(|e| Fail(3, format!("cannot save {}: {e}", game::config_path().display())))?;
    println!();
    summary(&cfg);
    Ok(())
}

/// What is ready and what is not, after `setup` and `init`.
pub fn summary(cfg: &Config) {
    let mut ready = true;
    let mut line = |ok: bool, what: &str, text: String| {
        ready &= ok;
        println!("{} {what:<7} {text}", if ok { "[ok]     " } else { "[problem]" });
    };
    let build = game::detect_build(&cfg.game);
    line(build.is_ok(), "Game", format!("{} ({})", cfg.game.display(), build.clone().unwrap_or_else(|e| e)));
    match &cfg.port {
        None => line(false, "Port", "not set: Keystone cannot start the game itself (keystone setup)".into()),
        Some(p) => {
            let exe = p.dir.join(p.exe.as_deref().unwrap_or_default());
            if game::mods_hook(&exe) == Hook::None {
                line(false, "Port", play::no_hook(&exe));
            } else {
                line(true, "Port", format!("{} ({})", exe.display(), p.kind));
            }
        }
    }
    match play::loader_source().filter(|l| l.is_file()) {
        Some(_) => line(true, "Loader", format!("{} (Keystone gives it to the port; do not copy it anywhere)", play::LOADER_DLL)),
        None => line(false, "Loader", format!("{} is not beside keystone.exe: unzip the whole keystone-win64.zip into one folder", play::LOADER_DLL)),
    }
    let paths = Paths::new(&cfg.game);
    let plan = state::check(&paths, build.as_deref().ok(), &state::read_status(&paths));
    let good = plan.mods.iter().filter(|v| v.state == state::State::Ok).count();
    line(true, "Mods", format!("{} ({} found, {good} ready)", paths.mods.display(), plan.mods.len()));
    if ready {
        println!("\nReady. Always start the game from Keystone (p in its window, or `keystone play`):\nstarted from the port's own launcher, the game runs without these mods.");
    } else {
        println!("\nNot ready yet: see [problem] above.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_keeps_the_saved_ports_arguments() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("vodka.exe"), "x").unwrap();
        let mut saved = game::port_defaults("vodka", t.path());
        saved.args.push("--mine".into());
        assert_eq!(port_at(t.path(), Some(&saved)).unwrap().args, saved.args);
        assert!(!port_at(t.path(), None).unwrap().args.contains(&"--mine".to_string()));
        assert!(port_at(&t.path().join("nothing"), None).is_err());
    }
}
