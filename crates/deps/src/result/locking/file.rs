use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Seek, Write},
    path::Path,
};

use super::{
    config::{LOCK_COMMENT, LOCK_EMPTY_ENTRY, LOCK_ENTRY_SEPARATOR, LOCK_HEADER, LOCK_ID_SEPARATOR},
    error::Failure,
};

pub type LockFile = BTreeMap<String, Vec<String>>;

pub fn read(path: &Path) -> Result<LockFile, Failure> {
    match fs::read_to_string(path) {
        Ok(text) => parse(path, &text),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(LockFile::new()),
        Err(error) => Err(Failure::Local(format!("Unable to load unique lockfile: {error}"))),
    }
}

fn parse(path: &Path, text: &str) -> Result<LockFile, Failure> {
    let mut state = LockFile::new();
    let mut empty = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with(LOCK_COMMENT) {
            continue;
        }
        if let Some(ids) = line.strip_prefix(LOCK_EMPTY_ENTRY) {
            empty.extend(ids.split(LOCK_ID_SEPARATOR).filter(|id| !id.is_empty()));
            continue;
        }
        let mut parts = line.trim_end_matches(LOCK_ENTRY_SEPARATOR).split(LOCK_ENTRY_SEPARATOR);
        let (Some(dependency), Some(ids), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(Failure::LockFileLine {
                path: path.to_path_buf(),
                line: line.to_owned(),
            });
        };
        ids.split(LOCK_ID_SEPARATOR).for_each(|id| {
            state.entry(id.to_owned()).or_default().push(dependency.to_owned());
        });
    }
    empty.into_iter().for_each(|id| {
        state.entry(id.to_owned()).or_default();
    });
    Ok(state)
}

pub fn update(path: &Path, id: &str, entries: Option<Vec<String>>, regenerate: &str) -> Result<(), Failure> {
    let failed = |error: std::io::Error| Failure::Local(format!("Unable to write unique lockfile: {error}"));
    if entries.is_none() && !path.is_file() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(failed)?;
    }
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(failed)?;
    file.lock().map_err(failed)?;
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(failed)?;
    let mut state = parse(path, &text)?;
    match entries {
        Some(entries) => {
            state.insert(id.to_owned(), entries);
        }
        None => {
            state.remove(id);
        }
    }
    let rendered = if state.is_empty() {
        String::new()
    } else {
        render(&state, regenerate)
    };
    write(&mut file, &rendered).map_err(failed)?;
    drop(file);
    if state.is_empty() {
        fs::remove_file(path).map_err(failed)?;
    }
    Ok(())
}

fn write(file: &mut File, text: &str) -> std::io::Result<()> {
    file.set_len(0)?;
    file.rewind()?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

fn render(state: &LockFile, regenerate: &str) -> String {
    let mut dependencies: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut empty = Vec::new();
    state.iter().for_each(|(id, entries)| {
        if entries.is_empty() {
            empty.push(id.as_str());
        }
        entries
            .iter()
            .for_each(|entry| dependencies.entry(entry).or_default().push(id));
    });
    let mut lines = LOCK_HEADER.iter().map(|&line| line.to_owned()).collect::<Vec<_>>();
    lines.push(regenerate.to_owned());
    dependencies.into_iter().for_each(|(dependency, mut ids)| {
        ids.sort_unstable();
        lines.push(format!("{dependency}{LOCK_ENTRY_SEPARATOR}{}", ids.join(",")));
    });
    empty.sort_unstable();
    lines.push(format!("{LOCK_EMPTY_ENTRY}{}", empty.join(",")));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}
