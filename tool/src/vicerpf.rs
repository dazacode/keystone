//! Data mods for vicerpf (https://github.com/0x000NULL/vicerpf): packages of files
//! for the game's archives. vicerpf is installed as a framework mod whose folder holds
//! `vicerpf.exe` and its mod loader, `vicerpf_mods.dll`. That folder is vicerpf's mods
//! folder: before a start Keystone has vicerpf install the packages of the mods that
//! are on, and uninstall the ones it installed before that are not.

use crate::game::Paths;
use crate::state;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const PROGRAM: &str = "vicerpf.exe";
const MANIFEST: &str = "vicerpf-mod.json";
/// What Keystone installed, in vicerpf's folder.
const RECORD: &str = ".keystone-vicerpf.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Installed {
    /// The Keystone mod.
    id: String,
    /// The package's name in vicerpf.
    name: String,
    /// The package's files and the game build, to see a change.
    stamp: String,
}

/// The name in a package's `vicerpf-mod.json`: a folder, or a zip with it at
/// the top, in `data\` or in its one top folder (as vicerpf takes them).
pub fn package_name(path: &Path) -> Result<String, String> {
    let text = if path.is_dir() {
        std::fs::read_to_string(path.join(MANIFEST)).map_err(|_| format!("no {MANIFEST} in it"))?
    } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        let file = std::fs::File::open(path).map_err(|_| "the file is missing".to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("not a zip: {e}"))?;
        let name = zip
            .file_names()
            .filter(|n| {
                let n = n.replace('\\', "/");
                n == MANIFEST || n.split_once('/').is_some_and(|(_, rest)| rest == MANIFEST)
            })
            .min_by_key(|n| n.len())
            .map(String::from)
            .ok_or_else(|| format!("no {MANIFEST} in the zip"))?;
        let mut s = String::new();
        zip.by_name(&name).map_err(|e| e.to_string())?.read_to_string(&mut s).map_err(|e| e.to_string())?;
        s
    } else {
        return Err(format!("not a vicerpf package (a folder or .zip with {MANIFEST})"));
    };
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{MANIFEST} is not valid: {e}"))?;
    match v["name"].as_str() {
        // It becomes a command-line argument.
        Some(n) if !n.trim().is_empty() && !n.starts_with('-') => Ok(n.to_string()),
        _ => Err(format!("{MANIFEST} has no usable name")),
    }
}

/// Changes when a file of the package changes (path, size, time) or the game build does.
fn stamp(path: &Path, build: Option<&str>) -> String {
    fn walk(p: &Path, h: &mut Sha256) {
        if p.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
            inside.sort();
            inside.iter().for_each(|q| walk(q, h));
        } else if let Ok(m) = std::fs::metadata(p) {
            h.update(format!("{}|{}|{:?}\n", p.display(), m.len(), m.modified().ok()));
        }
    }
    let mut h = Sha256::new();
    h.update(build.unwrap_or("?"));
    walk(path, &mut h);
    crate::pack::hex(&h.finalize())
}

/// Runs vicerpf; its output, or the reason it gives (the last line on stderr).
pub fn call(dir: &Path, args: &[OsString]) -> Result<String, String> {
    let exe = dir.join(PROGRAM);
    let out = std::process::Command::new(&exe)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason");
    Err(last.trim_start_matches("error: ").to_string())
}

type Run<'a> = &'a dyn Fn(&[OsString]) -> Result<String, String>;

/// Makes vicerpf hold the packages of `wanted` (mod id, package) in that order,
/// leaving the ones the player installed by hand alone.
pub fn sync(p: &Paths, dir: &Path, build: Option<&str>, wanted: &[(String, PathBuf)], run: Run) -> Result<(), String> {
    let record = dir.join(RECORD);
    let mut ours: Vec<Installed> = std::fs::read_to_string(&record).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if ours.is_empty() && wanted.is_empty() {
        return Ok(());
    }
    let save = |ours: &[Installed]| {
        std::fs::write(&record, serde_json::to_string_pretty(ours).unwrap() + "\n").map_err(|e| format!("cannot write {}: {e}", record.display()))
    };
    let cmd = |verb: &str, rest: &[OsString]| {
        let mut a: Vec<OsString> = vec!["mod".into(), verb.into()];
        a.extend(rest.iter().cloned());
        a.extend(["--mods".into(), dir.into(), "--json".into()]);
        run(&a)
    };
    let list = || -> Result<Vec<String>, String> {
        let text = cmd("list", &[]).map_err(|e| format!("vicerpf cannot list its mods: {e}"))?;
        Ok(text.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()?["name"].as_str().map(String::from)).collect())
    };
    let say = |id: &str, msg: &str| {
        state::log_line(p, id, "INFO", "load", msg);
        eprintln!("keystone: {id}: {msg}");
    };
    let game = || p.game.clone().into_os_string();

    let mut want: Vec<(Installed, &Path)> = Vec::new();
    for (id, path) in wanted {
        let name = package_name(path).map_err(|e| format!("{id}: {e}"))?;
        if let Some((other, _)) = want.iter().find(|(w, _)| w.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("{id} and {} are both the vicerpf package {name}: turn one off (keystone disable {id})", other.id));
        }
        want.push((Installed { id: id.clone(), name, stamp: stamp(path, build) }, path));
    }

    let there = list()?;
    // The last installed first: a package may need one installed before it.
    for old in ours.clone().iter().rev().filter(|o| !want.iter().any(|(w, _)| w.name == o.name)) {
        if there.contains(&old.name) {
            say(&old.id, "taking its files out of the game's archives (vicerpf)");
            cmd("uninstall", &[game(), old.name.clone().into()]).map_err(|e| format!("vicerpf cannot uninstall {}: {e}", old.id))?;
        }
        ours.retain(|o| o != old);
        save(&ours)?;
    }
    for (w, path) in &want {
        let installed = there.contains(&w.name);
        let known = ours.iter().find(|o| o.name == w.name);
        if installed && known.is_some_and(|o| o.stamp == w.stamp) {
            continue;
        }
        if installed && known.is_none() {
            return Err(format!("{}: the package {} is already in vicerpf, not from Keystone: uninstall it there first", w.id, w.name));
        }
        say(&w.id, "putting its files into the game's archives (vicerpf); large archives take a while");
        cmd("install", &[game(), path.into()]).map_err(|e| format!("vicerpf cannot install {}: {e} (`keystone disable {}` starts without it)", w.id, w.id))?;
        ours.retain(|o| o.name != w.name);
        ours.push(w.clone());
        save(&ours)?;
    }

    // Keystone's load order. A package's own order rules come first: vicerpf refuses a move against them.
    let mut now = if want.len() > 1 { list()? } else { vec![] };
    for pair in want.windows(2) {
        let at = |n: &str| now.iter().position(|x| x == n);
        let (Some(a), Some(b)) = (at(&pair[0].0.name), at(&pair[1].0.name)) else { continue };
        if b < a {
            // It is taken out first, so this place is right after the one it follows.
            match cmd("order", &[game(), pair[1].0.name.clone().into(), (a + 1).to_string().into()]) {
                Ok(_) => now = list()?,
                Err(e) => state::log_line(p, &pair[1].0.id, "WARN", "load", &format!("vicerpf keeps its own order: {e}")),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A stand-in for vicerpf: its list of mods, and the changes it was asked for.
    #[derive(Default)]
    struct Fake {
        mods: RefCell<Vec<String>>,
        calls: RefCell<Vec<String>>,
    }

    impl Fake {
        fn run(&self, a: &[OsString]) -> Result<String, String> {
            let s: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
            let mut mods = self.mods.borrow_mut();
            let name = match s[1].as_str() {
                "list" => return Ok(mods.iter().map(|m| format!("{{\"name\":\"{m}\"}}\n")).collect()),
                "install" => package_name(Path::new(&s[3]))?,
                _ => s[3].clone(),
            };
            self.calls.borrow_mut().push(format!("{} {name}", s[1]));
            match s[1].as_str() {
                "install" if !mods.contains(&name) => mods.push(name),
                "uninstall" => mods.retain(|m| *m != name),
                "order" => {
                    mods.retain(|m| *m != name);
                    mods.insert(s[4].parse::<usize>().unwrap() - 1, name);
                }
                _ => {}
            }
            Ok(String::new())
        }
        fn calls(&self) -> Vec<String> {
            std::mem::take(&mut self.calls.borrow_mut())
        }
    }

    fn package(root: &Path, name: &str) -> (String, PathBuf) {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(MANIFEST), format!(r#"{{"name":"{name}"}}"#)).unwrap();
        (format!("a.{name}"), d)
    }

    #[test]
    fn installs_once_orders_and_takes_out() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(t.path());
        let dir = t.path().join("vicerpf");
        std::fs::create_dir_all(&dir).unwrap();
        let (one, two) = (package(t.path(), "one"), package(t.path(), "two"));
        let f = Fake::default();
        f.mods.borrow_mut().push("by-hand".into());
        let go = |w: &[(String, PathBuf)]| sync(&p, &dir, Some("b"), w, &|a| f.run(a));

        go(&[]).unwrap();
        go(&[one.clone(), two.clone()]).unwrap();
        assert_eq!(f.calls(), ["install one", "install two"]);
        go(&[one.clone(), two.clone()]).unwrap();
        assert!(f.calls().is_empty(), "nothing changed");
        go(&[two.clone(), one.clone()]).unwrap();
        assert_eq!(f.calls(), ["order one"]);
        assert_eq!(*f.mods.borrow(), ["by-hand", "two", "one"]);
        std::fs::write(two.1.join("new.txt"), "x").unwrap();
        go(&[two.clone(), one.clone()]).unwrap();
        assert_eq!(f.calls(), ["install two"], "a changed package is installed again");
        go(&[one.clone()]).unwrap();
        assert_eq!(f.calls(), ["uninstall two"]);
        go(&[]).unwrap();
        assert_eq!(*f.mods.borrow(), ["by-hand"], "the player's own stays");
        assert!(go(&[package(t.path(), "by-hand")]).unwrap_err().contains("not from Keystone"));
    }

    #[test]
    fn names_from_folders_and_zips() {
        use std::io::Write;
        let t = tempfile::tempdir().unwrap();
        assert_eq!(package_name(&package(t.path(), "one").1).unwrap(), "one");
        for inside in [MANIFEST.to_string(), format!("data/{MANIFEST}")] {
            let f = t.path().join("p.zip");
            let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
            z.start_file(inside, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(br#"{"name":"zipped"}"#).unwrap();
            z.finish().unwrap();
            assert_eq!(package_name(&f).unwrap(), "zipped");
        }
        assert!(package_name(&t.path().join("none.zip")).is_err());
        assert!(package_name(t.path()).is_err());
    }
}
