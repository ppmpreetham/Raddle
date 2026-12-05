use std::{
    collections::BTreeSet,
    fs::File,
    hash::{self, Hash as _},
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf},
};

use blake3::{Hash, Hasher};
use glob::Pattern;
use raddle_model::{Command, FilePattern, TaskSpec};
use walkdir::WalkDir;

use super::ActionError;

const SEPARATOR: [u8; 1] = [0];
const STATE_DIR: &str = ".raddle";

pub fn inputs(dir: &Path, spec: &TaskSpec, command: &Command) -> Result<Hash, ActionError> {
    let mut hasher = Hasher::new();
    command.hash(&mut Feed(&mut hasher));
    spec.outputs()
        .iter()
        .for_each(|pattern| word(&mut hasher, pattern.as_ref()));
    hash_files(&mut hasher, dir, spec.inputs())?;
    Ok(hasher.finalize())
}

pub fn outputs(dir: &Path, spec: &TaskSpec) -> Result<Hash, ActionError> {
    let mut hasher = Hasher::new();
    hash_files(&mut hasher, dir, spec.outputs())?;
    Ok(hasher.finalize())
}

fn hash_files(hasher: &mut Hasher, dir: &Path, patterns: &[FilePattern]) -> Result<(), ActionError> {
    files(dir, patterns)?.into_iter().try_for_each(|file| {
        let relative = file.strip_prefix(dir).unwrap_or(&file);
        hasher.update(relative.to_string_lossy().as_bytes()).update(&SEPARATOR);
        match File::open(&file).and_then(|content| hasher.update_reader(content)) {
            Ok(_) => {
                hasher.update(&SEPARATOR);
                Ok(())
            }
            Err(source) => Err(unreadable(file, source)),
        }
    })
}

fn files(dir: &Path, patterns: &[FilePattern]) -> Result<BTreeSet<PathBuf>, ActionError> {
    let base = Pattern::escape(&dir.to_string_lossy());
    patterns.iter().try_fold(BTreeSet::new(), |mut files, pattern| {
        let literal = Pattern::escape(pattern.as_ref()) == pattern.as_ref();
        glob::glob(&format!("{base}/{}", pattern.as_ref()))
            .map_err(|error| unreadable(dir.to_path_buf(), io::Error::new(ErrorKind::InvalidInput, error)))?
            .try_for_each(|found| {
                let found = found.map_err(|error| unreadable(error.path().to_path_buf(), error.into()))?;
                collect(dir, found, literal, &mut files)
            })?;
        Ok(files)
    })
}

fn collect(dir: &Path, found: PathBuf, literal: bool, files: &mut BTreeSet<PathBuf>) -> Result<(), ActionError> {
    if !(literal && found.is_dir()) {
        if found.is_file() && is_tracked(dir, &found) {
            files.insert(found);
        }
        return Ok(());
    }
    WalkDir::new(&found).into_iter().try_for_each(|entry| {
        let entry = entry.map_err(|error| {
            let path = error.path().unwrap_or(&found).to_path_buf();
            unreadable(path, error.into())
        })?;
        if entry.file_type().is_file() && is_tracked(dir, entry.path()) {
            files.insert(entry.into_path());
        }
        Ok(())
    })
}

fn is_tracked(dir: &Path, path: &Path) -> bool {
    path.strip_prefix(dir).map_or(true, |relative| {
        relative.components().next() != Some(Component::Normal(STATE_DIR.as_ref()))
    })
}

const fn unreadable(path: PathBuf, source: io::Error) -> ActionError {
    ActionError::Fingerprint { path, source }
}

struct Feed<'h>(&'h mut Hasher);

impl hash::Hasher for Feed<'_> {
    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    fn finish(&self) -> u64 {
        self.0
            .finalize()
            .as_bytes()
            .first_chunk()
            .copied()
            .map_or(0, u64::from_le_bytes)
    }
}

fn word(hasher: &mut Hasher, text: &str) {
    hasher
        .update(&u64::try_from(text.len()).unwrap_or(u64::MAX).to_le_bytes())
        .update(text.as_bytes());
}
