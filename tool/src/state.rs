//! The mods folder's state: scanning, checking against each other and the game,
//! load order, and `status.json` (docs/spec/mod-json.md sections 4-6).

use crate::game::Paths;
use crate::model::{self, Found};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Ok,
    Broken,
    SetAside,
    Disabled,
}

impl State {
    pub fn word(&self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Broken => "broken",
            State::SetAside => "set-aside",
            State::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Status {
    pub spec: u32,
    #[serde(default)]
    pub updated: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(default)]
    pub mods: BTreeMap<String, Entry>,
}

pub fn read_status(p: &Paths) -> Status {
    std::fs::read_to_string(p.state.join("status.json"))
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or(Status { spec: 1, ..Default::default() })
}

pub fn write_status(p: &Paths, s: &mut Status) -> std::io::Result<()> {
    std::fs::create_dir_all(&p.state)?;
    s.spec = 1;
    s.updated = now_iso();
    let tmp = p.state.join("status.json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(s).unwrap() + "\n")?;
    std::fs::rename(tmp, p.state.join("status.json"))
}

/// Every mod folder: `mods\<id>\` and `mods\.disabled\<id>\`, by id.
pub fn scan(p: &Paths) -> Vec<Found> {
    let mut out = Vec::new();
    for (dir, disabled) in [(&p.mods, false), (&p.disabled, true)] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if !path.is_dir() || name.starts_with('.') {
                continue;
            }
            out.push(Found { manifest: model::read_manifest(&path), folder: name, dir: path, disabled });
        }
    }
    out.sort_by(|a, b| a.id().cmp(b.id()));
    out
}

/// Loose files in `mods\` that are not in a mod folder (old flat-folder mods).
pub fn loose_files(p: &Paths) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(&p.mods) else { return vec![] };
    let mut v: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// One mod's verdict before a start.
#[derive(Debug, Clone, Serialize)]
pub struct Verdict {
    pub id: String,
    #[serde(skip)]
    pub kind: String,
    /// The mod folder.
    #[serde(skip)]
    pub dir: std::path::PathBuf,
    /// For a mod run by a framework: (framework id, the mod that provides it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handed_to: Option<(String, String)>,
    /// The frameworks this mod is (its mod.json's `provides`).
    #[serde(skip)]
    pub provides: Vec<String>,
    /// Port features it needs (its mod.json's `port.needs`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub port_needs: Vec<String>,
    pub state: State,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
}

/// The whole check: each mod's verdict, and the load order of the ok ones.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub build: Option<String>,
    pub mods: Vec<Verdict>,
    pub order: Vec<String>,
    pub notes: Vec<String>,
}

pub fn check(p: &Paths, build: Option<&str>, status: &Status) -> Plan {
    let found = scan(p);
    let mut notes = Vec::new();
    for f in loose_files(p) {
        notes.push(format!("loose file mods\\{f} is not in a mod folder: Keystone ignores it (`keystone convert` makes it a mod)"));
    }
    // Ids that would be loaded, for requires/conflicts.
    let mut verdicts: BTreeMap<String, Verdict> = BTreeMap::new();
    let mut manifests = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for f in &found {
        let id = f.id().to_string();
        let mut problems = Vec::new();
        let mut state = State::Ok;
        match &f.manifest {
            Err(e) => problems.push(e.clone()),
            Ok(m) => {
                problems.extend(model::validate(m, &f.dir, Some(&f.folder)));
                if !m.builds.is_empty() && !m.builds.iter().any(|b| b == "*" || Some(b.as_str()) == build) {
                    if let Some(b) = build {
                        problems.push(format!("made for {} but this game is {b}", m.builds.join(", ")));
                    }
                }
                manifests.insert(id.clone(), m.clone());
            }
        }
        if !seen.insert(id.clone()) {
            problems.push("two folders have this id".into());
        }
        if !problems.is_empty() {
            state = State::Broken;
        }
        if f.disabled {
            state = State::Disabled;
        } else if state == State::Ok {
            if let Some(e) = status.mods.get(&id) {
                if e.state == State::SetAside {
                    state = State::SetAside;
                    problems.push(format!(
                        "set aside after the last start: {} (`keystone fix {id}` to try again)",
                        e.reason.clone().unwrap_or_default()
                    ));
                }
            }
        }
        let entry = f.manifest.as_ref().ok().and_then(|m| m.entry.as_ref()).map(|e| f.dir.join(e).display().to_string());
        verdicts.insert(id.clone(), Verdict {
            id,
            state,
            problems,
            entry,
            kind: f.manifest.as_ref().map(|m| m.kind.clone()).unwrap_or_default(),
            dir: f.dir.clone(),
            handed_to: None,
            provides: f.manifest.as_ref().map(|m| m.provides.keys().cloned().collect()).unwrap_or_default(),
            port_needs: f.manifest.as_ref().ok().and_then(|m| m.port.as_ref()).map(|n| n.needs.clone()).unwrap_or_default(),
        });
    }

    // Dependencies and conflicts, repeated until nothing changes (a broken
    // dependency breaks its dependents).
    loop {
        let ok: BTreeSet<String> = verdicts.values().filter(|v| v.state == State::Ok).map(|v| v.id.clone()).collect();
        let mut changed = false;
        for id in &ok {
            let m = &manifests[id];
            let mut why = Vec::new();
            for (dep, req) in &m.requires {
                match manifests.get(dep) {
                    Some(dm) if ok.contains(dep) => {
                        let fits = semver::VersionReq::parse(req)
                            .ok()
                            .zip(semver::Version::parse(&dm.version).ok())
                            .is_some_and(|(r, v)| r.matches(&v));
                        if !fits {
                            why.push(format!("needs {dep} {req}, found {}", dm.version));
                        }
                    }
                    Some(_) => why.push(format!("needs {dep}, which is not loading")),
                    None => why.push(format!("needs {dep}, which is not installed")),
                }
            }
            let mut provider = None;
            if let Some(fw) = m.framework.as_ref().filter(|f| f.id != "native") {
                let want = fw.version.as_deref().and_then(|v| semver::VersionReq::parse(v).ok());
                let found = ok.iter().find(|pid| {
                    manifests[*pid].provides.get(&fw.id).is_some_and(|v| {
                        want.as_ref().is_none_or(|r| semver::Version::parse(v).is_ok_and(|v| r.matches(&v)))
                    })
                });
                match found {
                    Some(pid) => provider = Some((fw.id.clone(), pid.clone())),
                    None => why.push(format!(
                        "needs the {} framework{}: install it as a mod (a mod folder whose mod.json provides it)",
                        fw.id,
                        fw.version.as_deref().map(|v| format!(" {v}")).unwrap_or_default()
                    )),
                }
            }
            verdicts.get_mut(id).unwrap().handed_to = provider;
            for c in &m.conflicts {
                if ok.contains(c) && c < id {
                    why.push(format!("conflicts with {c} (turn one of them off)"));
                }
            }
            if !why.is_empty() {
                let v = verdicts.get_mut(id).unwrap();
                v.state = State::Broken;
                v.problems.extend(why);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let ok: Vec<String> = verdicts.values().filter(|v| v.state == State::Ok).map(|v| v.id.clone()).collect();
    let (order, cycle) = load_order(&ok, &manifests);
    for id in cycle {
        let v = verdicts.get_mut(&id).unwrap();
        v.state = State::Broken;
        v.problems.push("its load order rules form a loop with other mods".into());
    }
    Plan { build: build.map(String::from), mods: verdicts.into_values().collect(), order, notes }
}

/// Topological order: requires and loadAfter before, loadBefore after, ties by id.
/// Returns (order, ids caught in a loop).
fn load_order(ok: &[String], m: &BTreeMap<String, model::ModJson>) -> (Vec<String>, Vec<String>) {
    let set: BTreeSet<&String> = ok.iter().collect();
    let mut before: BTreeMap<&String, BTreeSet<&String>> = ok.iter().map(|i| (i, BTreeSet::new())).collect();
    for id in ok {
        let mm = &m[id];
        let fw_providers: Vec<String> = match mm.framework.as_ref().filter(|f| f.id != "native") {
            Some(f) => ok.iter().filter(|p| m[*p].provides.contains_key(&f.id)).cloned().collect(),
            None => vec![],
        };
        for d in mm.requires.keys().chain(mm.load_after.iter()).chain(fw_providers.iter()) {
            if let Some(d) = set.get(d) {
                before.get_mut(id).unwrap().insert(d);
            }
        }
        for d in &mm.load_before {
            if let Some(d) = set.get(d) {
                before.get_mut(d).unwrap().insert(id);
            }
        }
    }
    let mut order = Vec::new();
    let mut done: BTreeSet<&String> = BTreeSet::new();
    loop {
        let next = before.iter().find(|(id, deps)| !done.contains(*id) && deps.iter().all(|d| done.contains(d)));
        match next {
            Some((id, _)) => {
                let id = *id;
                done.insert(id);
                order.push(id.clone());
            }
            None => break,
        }
    }
    let cycle = ok.iter().filter(|i| !done.contains(i)).cloned().collect();
    (order, cycle)
}

/// The loader's `results.txt`: id -> (state, reason), last line wins.
pub fn read_results(p: &Paths) -> BTreeMap<String, (String, String)> {
    let mut m = BTreeMap::new();
    if let Ok(t) = std::fs::read_to_string(p.state.join("results.txt")) {
        for line in t.lines() {
            let mut it = line.splitn(3, '\t');
            if let (Some(id), Some(st)) = (it.next(), it.next()) {
                m.insert(id.to_string(), (st.to_string(), it.next().unwrap_or("").to_string()));
            }
        }
    }
    m
}

/// A line of the loader's `faults.txt`.
#[derive(Debug, Clone, Serialize)]
pub struct Fault {
    pub at: String,
    pub id: String,
    pub what: String,
    pub offset: String,
    pub stopped_thread: bool,
    /// `stopped-thread`, `in-game-thread` or `framework`.
    pub kind: String,
}

pub fn read_faults(p: &Paths) -> Vec<Fault> {
    let Ok(t) = std::fs::read_to_string(p.state.join("faults.txt")) else { return vec![] };
    t.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 5).then(|| Fault {
                at: f[0].into(),
                id: f[1].into(),
                what: f[2].into(),
                offset: f[3].into(),
                stopped_thread: f[4] == "stopped-thread",
                kind: f[4].to_string(),
            })
        })
        .collect()
}

/// `loading.json`: which mod the loader was on, and its stage.
pub fn read_loading(p: &Paths) -> Option<(Option<String>, String)> {
    let t = std::fs::read_to_string(p.state.join("loading.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&t).ok()?;
    Some((v["mod"].as_str().map(String::from), v["stage"].as_str().unwrap_or("").to_string()))
}

/// Appends a line to a mod's log in the spec's format.
pub fn log_line(p: &Paths, who: &str, level: &str, stage: &str, msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(&p.logs);
    let line = format!("{} {:<5} {who} {stage} {msg}\r\n", now_iso(), level);
    for f in [p.mod_log(who), p.logs.join("keystone.log")] {
        if let Ok(mut h) = std::fs::OpenOptions::new().create(true).append(true).open(&f) {
            let _ = h.write_all(line.as_bytes());
        }
        if who == "keystone" {
            break;
        }
    }
}

/// The last `n` lines of a log file.
pub fn tail(path: &Path, n: usize) -> Vec<String> {
    let Ok(t) = std::fs::read_to_string(path) else { return vec![] };
    let lines: Vec<String> = t.lines().map(String::from).collect();
    lines[lines.len().saturating_sub(n)..].to_vec()
}

/// UTC now as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Paths;

    fn write_mod(p: &Paths, id: &str, extra: &str) {
        let d = p.mods.join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("mod.json"),
            format!(
                r#"{{"spec":1,"id":"{id}","name":"x","version":"1.0.0","authors":["a"],"license":"MIT",
                "kind":"data","builds":["*"]{extra}}}"#
            ),
        )
        .unwrap();
    }

    #[test]
    fn order_follows_requires_and_breaks_on_missing() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(t.path());
        write_mod(&p, "a.app", r#","requires":{"a.lib":">=1.0"}"#);
        write_mod(&p, "a.lib", "");
        write_mod(&p, "a.orphan", r#","requires":{"a.missing":"*"}"#);
        let plan = check(&p, Some("xbox-1.0.2.1"), &Status::default());
        assert_eq!(plan.order, vec!["a.lib", "a.app"]);
        let orphan = plan.mods.iter().find(|v| v.id == "a.orphan").unwrap();
        assert_eq!(orphan.state, State::Broken);
        assert!(orphan.problems[0].contains("not installed"));
    }

    #[test]
    fn wrong_build_and_set_aside() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(t.path());
        write_mod(&p, "a.old", "");
        std::fs::write(
            p.mods.join("a.old/mod.json"),
            r#"{"spec":1,"id":"a.old","name":"x","version":"1.0.0","authors":["a"],"license":"MIT","kind":"data","builds":["xbox-1.0.1.0"]}"#,
        )
        .unwrap();
        write_mod(&p, "a.crashy", "");
        let mut st = Status::default();
        st.mods.insert("a.crashy".into(), Entry { state: State::SetAside, stage: None, reason: Some("access violation".into()), since: None, log: None });
        let plan = check(&p, Some("xbox-1.0.2.1"), &st);
        let get = |id: &str| plan.mods.iter().find(|v| v.id == id).unwrap().clone();
        assert_eq!(get("a.old").state, State::Broken);
        assert_eq!(get("a.crashy").state, State::SetAside);
        assert!(plan.order.is_empty());
    }

    #[test]
    fn date() {
        assert_eq!(now_iso().len(), 20);
    }
}

#[cfg(test)]
mod framework_tests {
    use super::*;
    use crate::game::Paths;

    fn put(p: &Paths, id: &str, json: &str) {
        let d = p.mods.join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("mod.json"), json).unwrap();
    }

    #[test]
    fn framework_mods_are_handed_to_their_provider() {
        let t = tempfile::tempdir().unwrap();
        let p = Paths::new(t.path());
        let base = r#""spec":1,"name":"x","version":"1.0.0","authors":["a"],"license":"MIT","builds":["*"]"#;
        put(&p, "a.plug", &format!(r#"{{{base},"id":"a.plug","kind":"data","framework":{{"id":"scripthook-vi","version":">=0.4"}}}}"#));
        let plan = check(&p, None, &Status::default());
        assert_eq!(plan.mods[0].state, State::Broken, "no provider yet");
        put(&p, "z.shvi", &format!(r#"{{{base},"id":"z.shvi","kind":"data","provides":{{"scripthook-vi":"0.4.0"}}}}"#));
        let plan = check(&p, None, &Status::default());
        let plug = plan.mods.iter().find(|v| v.id == "a.plug").unwrap();
        assert_eq!(plug.state, State::Ok, "{:?}", plug.problems);
        assert_eq!(plug.handed_to, Some(("scripthook-vi".into(), "z.shvi".into())));
        assert_eq!(plan.order, vec!["z.shvi", "a.plug"]);
    }
}
