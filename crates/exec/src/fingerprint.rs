use std::{
    fs::{self, File},
    hash::{self, Hash as _},
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf},
};

use blake3::{Hash, Hasher};
use glob::Pattern;
use parking_lot::Mutex;
use raddle_deps::{File as Root, Session};
use raddle_model::{Action, Build, FileSource, Projects, TaskSpec};
use walkdir::WalkDir;

use super::{
    ActionError, Outcome,
    config::STATE_DIR,
    history::{Entry, FileHash, Files, Record},
    job::Execution,
};

pub fn record(
    (dir, spec): (&Path, &TaskSpec),
    inputs: Hash,
    outcome: Outcome,
    files: &Mutex<Files>,
) -> Result<Execution, ActionError> {
    let outputs = outputs(dir, spec, files)?;
    Ok(Execution {
        outcome,
        entry: Entry::Stored(Record {
            inputs: *inputs.as_bytes(),
            outputs: *outputs.hash.as_bytes(),
            produced: outputs.files,
        }),
    })
}

pub fn roots<'a>(
    (build, session): (&'a Build, &Session),
    dir: &'a Path,
    sources: impl IntoIterator<Item = &'a FileSource>,
) -> Result<Vec<Root<'a>>, ActionError> {
    sources.into_iter().try_fold(Vec::new(), |mut roots, source| {
        match source {
            FileSource::Pattern(pattern) => roots.push(Root::Pattern(dir, pattern)),
            FileSource::Outputs(task) => {
                let tasks = build.tasks();
                let dir = build.projects().dir(tasks.project(*task));
                roots.extend(tasks.spec(*task).outputs().map(|pattern| Root::Pattern(dir, pattern)));
            }
            FileSource::Configuration(configuration) => {
                roots.extend(raddle_deps::files_in(build, *configuration, session)?);
            }
        }
        Ok(roots)
    })
}

pub fn inputs(
    (build, session): (&Build, &Session),
    dir: &Path,
    spec: &TaskSpec,
    action: &Action,
    cache: &Mutex<Files>,
) -> Result<Hash, ActionError> {
    let mut hasher = Hasher::new();
    action.hash(&mut Feed(&mut hasher));
    if let Action::GenerateMavenPom { publication, .. } = action {
        raddle_publish::pom(build, *publication)?.hash(&mut Feed(&mut hasher));
    }
    hasher.update(&u64::try_from(spec.outputs().count()).unwrap_or(u64::MAX).to_le_bytes());
    spec.outputs().for_each(|pattern| word(&mut hasher, pattern.as_ref()));
    let base = build.projects().dir(Projects::ROOT);
    hash_files(&mut hasher, base, roots((build, session), dir, spec.inputs())?, cache)?;
    hash_files(&mut hasher, base, roots((build, session), dir, spec.sources())?, cache)?;
    Ok(hasher.finalize())
}

pub fn is_empty<'a>(roots: impl IntoIterator<Item = Root<'a>>) -> Result<bool, ActionError> {
    Ok(files(roots)?.is_empty())
}

pub fn clean(dir: &Path, previous: Option<&Record>) -> Result<bool, ActionError> {
    let produced = previous.into_iter().flat_map(|record| &record.produced);
    produced
        .filter(|path| path.starts_with(dir))
        .try_fold(false, |cleaned, path| match fs::remove_file(path) {
            Ok(()) => {
                prune(dir, path);
                Ok(true)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(cleaned),
            Err(source) => Err(ActionError::Delete {
                path: path.clone(),
                source,
            }),
        })
}

fn prune(dir: &Path, path: &Path) {
    path.ancestors()
        .skip(1)
        .take_while(|parent| *parent != dir && parent.starts_with(dir))
        .all(|parent| fs::remove_dir(parent).is_ok());
}

pub struct Outputs {
    pub hash: Hash,
    pub files: Vec<PathBuf>,
}

pub fn outputs(dir: &Path, spec: &TaskSpec, cache: &Mutex<Files>) -> Result<Outputs, ActionError> {
    let mut hasher = Hasher::new();
    let files = hash_files(
        &mut hasher,
        dir,
        spec.outputs().map(|pattern| Root::Pattern(dir, pattern)),
        cache,
    )?;
    Ok(Outputs {
        hash: hasher.finalize(),
        files,
    })
}

fn hash_files<'a>(
    hasher: &mut Hasher,
    base: &Path,
    roots: impl IntoIterator<Item = Root<'a>>,
    cache: &Mutex<Files>,
) -> Result<Vec<PathBuf>, ActionError> {
    files(roots)?
        .into_iter()
        .map(|file| match snapshot(&file, cache) {
            Ok(hash) => {
                word(hasher, &file.strip_prefix(base).unwrap_or(&file).to_string_lossy());
                hasher.update(&hash);
                Ok(file)
            }
            Err(source) => Err(unreadable(file, source)),
        })
        .collect()
}

fn snapshot(file: &Path, cache: &Mutex<Files>) -> io::Result<[u8; 32]> {
    let metadata = fs::metadata(file)?;
    let (len, modified) = (metadata.len(), metadata.modified()?);
    let cached = cache.lock().get(file).copied();
    if let Some(cached) = cached.filter(|cached| cached.len == len && cached.modified == modified) {
        return Ok(cached.hash);
    }
    let hash = *Hasher::new().update_reader(File::open(file)?)?.finalize().as_bytes();
    cache
        .lock()
        .insert(file.to_path_buf(), FileHash { len, modified, hash });
    Ok(hash)
}

pub fn files<'a>(roots: impl IntoIterator<Item = Root<'a>>) -> Result<Vec<PathBuf>, ActionError> {
    let mut base: Option<(&Path, String)> = None;
    let mut files = roots.into_iter().try_fold(Vec::new(), |mut files, root| {
        let (dir, pattern) = match root {
            Root::Pattern(dir, pattern) => (dir, pattern),
            Root::Path(path) => {
                if path.is_file() {
                    files.push(path);
                }
                return Ok::<_, ActionError>(files);
            }
        };
        if base.as_ref().is_none_or(|(last, _)| *last != dir) {
            base = Some((dir, Pattern::escape(&dir.to_string_lossy())));
        }
        let base = base.as_ref().map_or_default(|(_, escaped)| escaped.as_str());
        let escaped = Pattern::escape(pattern.as_ref());
        let literal = pattern.is_path();
        let text = if pattern.is_literal() {
            &escaped
        } else {
            pattern.as_ref()
        };
        glob::glob(&format!("{base}/{text}"))
            .map_err(|error| unreadable(dir.to_path_buf(), io::Error::new(ErrorKind::InvalidInput, error)))?
            .try_for_each(|found| {
                let found = found.map_err(|error| unreadable(error.path().to_path_buf(), error.into()))?;
                collect(dir, found, literal, &mut files)
            })?;
        Ok(files)
    })?;
    files.sort_unstable();
    files.dedup();
    Ok(files)
}

fn collect(dir: &Path, found: PathBuf, literal: bool, files: &mut Vec<PathBuf>) -> Result<(), ActionError> {
    if !(literal && found.is_dir()) {
        if found.is_file() && is_tracked(dir, &found) {
            files.push(found);
        }
        return Ok(());
    }
    WalkDir::new(&found).into_iter().try_for_each(|entry| {
        let entry = entry.map_err(|error| {
            let path = error.path().unwrap_or(&found).to_path_buf();
            unreadable(path, error.into())
        })?;
        if entry.file_type().is_file() && is_tracked(dir, entry.path()) {
            files.push(entry.into_path());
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
