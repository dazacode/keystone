//! `keystone pack` (zip a mod for a release) and `keystone convert` (make a
//! loose `.dll`/`.asi` into a mod folder).

use crate::model::{self, ModJson};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Zips `dir` into `<id>-<version>.zip` in `out`; returns the file and its SHA-256.
pub fn pack(dir: &Path, out: &Path) -> Result<(PathBuf, String), String> {
    let m = model::read_manifest(dir)?;
    let problems = model::validate(&m, dir, None);
    if !problems.is_empty() {
        return Err(format!("fix these first:\n  {}", problems.join("\n  ")));
    }
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let zip_path = out.join(format!("{}-{}.zip", m.id, m.version));
    let file = std::fs::File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut files = Vec::new();
    collect(dir, dir, &mut files);
    files.sort();
    for rel in files {
        let name = format!("{}/{}", m.id, rel.replace('\\', "/"));
        z.start_file(name, opts).map_err(|e| e.to_string())?;
        z.write_all(&std::fs::read(dir.join(&rel)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    let sha = hex(&Sha256::digest(std::fs::read(&zip_path).map_err(|e| e.to_string())?));
    Ok((zip_path, sha))
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "heartbeat.txt" {
            continue;
        }
        if p.is_dir() {
            collect(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.display().to_string());
        }
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Turns a loose plugin file into `mods\<id>\` with a `mod.json`.
pub fn convert(file: &Path, mods: &Path, id: &str, author: &str) -> Result<PathBuf, String> {
    if !model::valid_id(id) {
        return Err(format!("id \"{id}\" must be <author>.<name>, lowercase a-z 0-9 -, one dot"));
    }
    let ext = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext != "dll" && ext != "asi" {
        return Err("only .dll and .asi files can be converted for now".into());
    }
    if !model::is_pe64(file) {
        return Err(format!("{} is not a 64-bit Windows DLL", file.display()));
    }
    let dir = mods.join(id);
    if dir.exists() {
        return Err(format!("{} already exists", dir.display()));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    std::fs::copy(file, dir.join(&name)).map_err(|e| e.to_string())?;
    let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
    let m = ModJson {
        spec: model::SPEC,
        id: id.into(),
        name: stem,
        version: "0.0.0".into(),
        description: "Converted from a loose plugin file by keystone convert.".into(),
        authors: vec![author.into()],
        license: "LicenseRef-Unknown".into(),
        kind: "plugin".into(),
        framework: Some(model::Framework { id: "native".into(), version: None }),
        entry: Some(name),
        builds: vec!["*".into()],
        ..Default::default()
    };
    std::fs::write(dir.join("mod.json"), serde_json::to_string_pretty(&m).unwrap() + "\n").map_err(|e| e.to_string())?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_lowercase() {
        assert_eq!(hex(&[0xab, 0x01]), "ab01");
    }
}
