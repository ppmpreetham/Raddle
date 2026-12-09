use std::{
    borrow::Cow,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use super::config::{PATH_SEPARATOR, RESERVED_FILE_NAMES, UNSAFE_PATH_CHARACTERS};

pub fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|metadata| metadata.modified()).ok()
}

pub fn cached(dir: &Path, file: &str) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(file))
        .filter(|path| path.is_file())
        .max_by_key(|path| modified(path))
}

pub fn segment(part: &str) -> Cow<'_, str> {
    let stem = part.split('.').next().unwrap_or(part);
    let reserved = part.chars().all(|character| character == '.')
        || RESERVED_FILE_NAMES.iter().any(|name| name.eq_ignore_ascii_case(stem));
    if !reserved
        && !part.ends_with(['.', ' '])
        && !part.contains(|character: char| UNSAFE_PATH_CHARACTERS.contains(&character) || character.is_control())
    {
        return Cow::Borrowed(part);
    }
    let last = part.chars().count().saturating_sub(1);
    Cow::Owned(
        part.chars()
            .enumerate()
            .fold(String::with_capacity(part.len() + 2), |mut safe, (index, character)| {
                let trailing = index == last && matches!(character, '.' | ' ');
                if (reserved && index == 0)
                    || trailing
                    || UNSAFE_PATH_CHARACTERS.contains(&character)
                    || character.is_control()
                {
                    write!(safe, "%{:02X}", u32::from(character)).ok();
                } else {
                    safe.push(character);
                }
                safe
            }),
    )
}

pub fn within(root: &Path, key: &[&str]) -> PathBuf {
    key.iter().fold(root.to_path_buf(), |mut dir, part| {
        dir.push(&*segment(part));
        dir
    })
}

pub fn hex(digest: &[u8]) -> String {
    let hex = digest.iter().fold(String::with_capacity(40), |mut hex, byte| {
        write!(hex, "{byte:02x}").ok();
        hex
    });
    match hex.trim_start_matches('0') {
        "" => "0".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

pub fn file_name(url: &str) -> &str {
    url.rsplit(PATH_SEPARATOR).next().unwrap_or(url)
}

pub fn is_fresh(path: &Path, expiry: Duration) -> bool {
    modified(path).is_some_and(|modified| modified.elapsed().is_ok_and(|age| age < expiry))
}
