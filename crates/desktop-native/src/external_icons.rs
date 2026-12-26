//! Crawled icons are user files, independent of the installation directory.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const ICON_GROUPS: [&str; 5] = ["pet", "skill", "element", "skill_type", "buffs"];

fn png_files(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", directory.display())),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_type().map_err(|error| error.to_string())?.is_file()
            && entry.path().extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
        {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn json_files(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", directory.display())),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_type().map_err(|error| error.to_string())?.is_file()
            && entry.path().extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn pet_icon_count(data_root: &Path) -> Result<usize, String> {
    let mut count = 0usize;
    let mut mega_families = BTreeSet::new();
    for path in json_files(&data_root.join("pets_w_skill_json"))? {
        let Ok(text) = fs::read_to_string(&path) else { continue; };
        let Ok(pet) = serde_json::from_str::<Value>(&text) else { continue; };
        if !pet.is_object() {
            continue;
        }
        let evolution = &pet["evolution"];
        if evolution.get("stage").and_then(Value::as_str) == Some("mega") {
            let family = evolution.get("chain").and_then(Value::as_array)
                .and_then(|chain| chain.first()).and_then(Value::as_str)
                .or_else(|| evolution.get("prev").and_then(Value::as_array).and_then(|prev| prev.first()).and_then(Value::as_str))
                .map(str::to_owned)
                .or_else(|| pet.get("name").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_owned());
            mega_families.insert(family);
        } else {
            count += 1;
        }
    }
    Ok(count + mega_families.len())
}

fn skill_icon_count(data_root: &Path) -> Result<usize, String> {
    let mut count = 0usize;
    for path in json_files(&data_root.join("skills_database"))? {
        let Ok(text) = fs::read_to_string(&path) else { continue; };
        let Ok(value) = serde_json::from_str::<Value>(&text) else { continue; };
        if let Some(items) = value.as_array() {
            count += items.len();
        } else if value.is_object() {
            count += 1;
        }
    }
    Ok(count)
}

/// Expected icon counts: fixed groups use the current UI requirements, pet/skill counts
/// follow the bundled data. Mega forms within the same evolution family count once.
pub fn external_icon_expectations(data_root: &Path) -> Result<BTreeMap<String, usize>, String> {
    let mut expected = BTreeMap::new();
    expected.insert("buffs".to_owned(), 4);
    expected.insert("element".to_owned(), 18);
    expected.insert("skill_type".to_owned(), 4);
    expected.insert("pet".to_owned(), pet_icon_count(data_root)?);
    expected.insert("skill".to_owned(), skill_icon_count(data_root)?);
    Ok(expected)
}

/// Ensure the external folders exist without importing or modifying icons.
pub fn prepare_external_icons(user_data: &Path) -> Result<PathBuf, String> {
    let root = user_data.join("icons");
    for group in ICON_GROUPS {
        fs::create_dir_all(root.join(group)).map_err(|error| format!("{}: {error}", root.display()))?;
    }
    Ok(root)
}

/// Paths only: WebView loads images on demand rather than transferring all PNGs through IPC.
pub fn external_icon_files(root: &Path) -> Result<BTreeMap<String, BTreeMap<String, String>>, String> {
    ICON_GROUPS.into_iter().map(|group| {
        let icons = png_files(&root.join(group))?.into_iter().map(|path| {
            let name = path.file_stem().and_then(|name| name.to_str()).ok_or("Invalid icon filename")?.to_owned();
            Ok((name, path.to_string_lossy().into_owned()))
        }).collect::<Result<_, String>>()?;
        Ok((group.to_owned(), icons))
    }).collect()
}
