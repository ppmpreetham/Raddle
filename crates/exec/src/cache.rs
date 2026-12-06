use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

use blake3::{Hash, Hasher};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use raddle_deps::File as Root;
use raddle_model::{FilePattern, Path as TaskPath};
use tar::{Archive, Builder};
use tempfile::{NamedTempFile, TempDir};
use walkdir::WalkDir;

use super::{
    ActionError,
    config::{CACHE_KEY_VERSION, CACHE_RETENTION},
    fingerprint,
};

pub fn key(inputs: Hash) -> Hash {
    Hasher::new()
        .update(CACHE_KEY_VERSION.as_bytes())
        .update(inputs.as_bytes())
        .finalize()
}

pub fn load<'a>(
    cache: &Path,
    key: Hash,
    state: &Path,
    dir: &Path,
    outputs: impl IntoIterator<Item = &'a FilePattern>,
    task: &TaskPath,
) -> Result<bool, ActionError> {
    let failed = |source| ActionError::CacheLoad {
        key: key.to_hex().to_string(),
        task: task.to_string(),
        source,
    };
    let entry = cache.join(key.to_hex().as_str());
    let archive = match File::open(&entry) {
        Ok(archive) => archive,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(failed(error)),
    };
    let staged = stage(archive, state).map_err(failed)?;
    let existing = fingerprint::files(outputs.into_iter().map(|pattern| Root::Pattern(dir, pattern))).map_err(
        |error| match error {
            ActionError::Fingerprint { source, .. } => failed(source),
            error => error,
        },
    )?;
    restore(staged.path(), dir, &existing).map_err(failed)?;
    File::options()
        .write(true)
        .open(&entry)
        .and_then(|entry| entry.set_modified(SystemTime::now()))
        .ok();
    Ok(true)
}

pub fn store(cache: &Path, key: Hash, dir: &Path, produced: &[PathBuf], task: &TaskPath) -> Result<(), ActionError> {
    let inside = |path: &PathBuf| {
        path.strip_prefix(dir)
            .is_ok_and(|name| name.components().all(|part| matches!(part, Component::Normal(_))))
    };
    if !produced.iter().all(inside) {
        return Ok(());
    }
    write(cache, key, dir, produced).map_err(|source| ActionError::CacheStore {
        key: key.to_hex().to_string(),
        task: task.to_string(),
        source,
    })
}

pub fn prune(cache: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(cache) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let expired = SystemTime::now()
        .checked_sub(CACHE_RETENTION)
        .unwrap_or(SystemTime::UNIX_EPOCH);
    entries.into_iter().try_for_each(|entry| {
        let modified = entry.and_then(|entry| Ok((entry.metadata()?.modified()?, entry.path())));
        match modified {
            Ok((modified, path)) if modified < expired => vanished(fs::remove_file(path)),
            Ok(_) => Ok(()),
            Err(error) => vanished(Err(error)),
        }
    })
}

fn vanished(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn stage(archive: File, state: &Path) -> io::Result<TempDir> {
    fs::create_dir_all(state)?;
    let staged = tempfile::tempdir_in(state)?;
    Archive::new(GzDecoder::new(archive)).unpack(staged.path())?;
    Ok(staged)
}

fn restore(staged: &Path, dir: &Path, existing: &[PathBuf]) -> io::Result<()> {
    existing.iter().try_for_each(fs::remove_file)?;
    WalkDir::new(staged).into_iter().try_for_each(|entry| {
        let entry = entry?;
        if !entry.file_type().is_file() {
            return Ok(());
        }
        let target = dir.join(entry.path().strip_prefix(staged).map_err(io::Error::other)?);
        target.parent().map_or(Ok(()), fs::create_dir_all)?;
        fs::rename(entry.path(), &target).or_else(|error| match error.kind() {
            ErrorKind::CrossesDevices => fs::copy(entry.path(), &target).map(drop),
            _ => Err(error),
        })
    })
}

fn write(cache: &Path, key: Hash, dir: &Path, produced: &[PathBuf]) -> io::Result<()> {
    fs::create_dir_all(cache)?;
    let mut archive = Builder::new(GzEncoder::new(NamedTempFile::new_in(cache)?, Compression::default()));
    produced.iter().try_for_each(|path| {
        let name = path.strip_prefix(dir).map_err(io::Error::other)?;
        archive.append_path_with_name(path, name)
    })?;
    archive
        .into_inner()?
        .finish()?
        .persist(cache.join(key.to_hex().as_str()))
        .map(drop)
        .map_err(|error| error.error)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File},
        time::SystemTime,
    };

    use super::prune;
    use crate::config::CACHE_RETENTION;

    #[test]
    fn prune_removes_entries_unused_for_the_retention_period() {
        let cache = tempfile::tempdir().expect("cache dir exists");
        let [expired, recent] = ["expired", "recent"].map(|name| cache.path().join(name));
        [&expired, &recent]
            .iter()
            .for_each(|entry| fs::write(entry, "entry").expect("entry is writable"));
        let old = SystemTime::now() - CACHE_RETENTION * 2;
        File::options()
            .write(true)
            .open(&expired)
            .and_then(|entry| entry.set_modified(old))
            .expect("entry is touchable");
        prune(cache.path()).expect("cache prunes");
        assert_eq!([expired.exists(), recent.exists()], [false, true]);
    }
}
