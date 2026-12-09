use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    iter,
    path::{Path, PathBuf},
};

use itertools::{Either, Itertools};
use raddle_deps::File as Root;
use raddle_model::FilePattern;
use rustc_hash::FxHashSet;
use walkdir::WalkDir;
use zip::{CompressionMethod, DateTime, ZipWriter, write::SimpleFileOptions};

use super::{
    ActionError,
    config::{ARCHIVE_DATE, ARCHIVE_DIRECTORY_MODE, ARCHIVE_FILE_MODE, MANIFEST, MANIFEST_DIRECTORY, MANIFEST_FILE},
    fingerprint,
};

struct Entry {
    source: PathBuf,
    relative: PathBuf,
    directory: bool,
}

pub fn delete<'a>(dir: &Path, patterns: impl IntoIterator<Item = &'a FilePattern>) -> Result<bool, ActionError> {
    patterns.into_iter().try_fold(false, |deleted, pattern| {
        if !pattern.is_path() {
            return fingerprint::files([Root::Pattern(dir, pattern)])?
                .into_iter()
                .try_fold(deleted, |_, path| remove(path, false));
        }
        let path = dir.join(pattern.as_ref());
        match fs::symlink_metadata(&path) {
            Ok(metadata) => remove(path, metadata.is_dir()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(deleted),
            Err(source) => Err(ActionError::Remove {
                path,
                directory: false,
                source,
            }),
        }
    })
}

fn remove(path: PathBuf, directory: bool) -> Result<bool, ActionError> {
    let removed = if directory {
        fs::remove_dir_all(&path)
    } else {
        fs::remove_file(&path)
    };
    removed.map(|()| true).map_err(|source| ActionError::Remove {
        path,
        directory,
        source,
    })
}

pub fn copy<'a>(dir: &Path, from: impl IntoIterator<Item = Root<'a>>, into: &FilePattern) -> Result<bool, ActionError> {
    let target = dir.join(into.as_ref());
    visit(from, |source, relative, directory| {
        let destination = target.join(relative);
        let copied = if directory {
            fs::create_dir_all(&destination)
        } else {
            destination
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::copy(&source, &destination).map(drop))
        };
        copied.map_err(|error| ActionError::Copy {
            from: source,
            to: destination,
            source: error,
        })
    })
}

pub fn zip<'a>(
    dir: &Path,
    from: impl IntoIterator<Item = Root<'a>>,
    archive: &FilePattern,
    manifest: bool,
) -> Result<bool, ActionError> {
    let archive = dir.join(archive.as_ref());
    let (year, month, day) = ARCHIVE_DATE;
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::from_date_and_time(year, month, day, 0, 0, 0).unwrap_or_default());
    let mut added = false;
    let written = archive
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| File::create(&archive))
        .map_err(Failure::Create)
        .and_then(|file| {
            let mut writer = ZipWriter::new(file);
            if manifest {
                writer
                    .add_directory(MANIFEST_DIRECTORY, options.unix_permissions(ARCHIVE_DIRECTORY_MODE))
                    .and_then(|()| writer.start_file(MANIFEST_FILE, options.unix_permissions(ARCHIVE_FILE_MODE)))
                    .map_err(io::Error::other)
                    .and_then(|()| writer.write_all(MANIFEST))
                    .map_err(Failure::Create)?;
            }
            added = visit(from, |source, relative, directory| {
                if manifest && (named(relative, MANIFEST_DIRECTORY) || named(relative, MANIFEST_FILE)) {
                    return Ok(());
                }
                add(&mut writer, source, relative, directory, options)
            })?;
            writer
                .finish()
                .map(drop)
                .map_err(|error| Failure::Create(io::Error::other(error)))
        });
    written.map(|()| added).map_err(|failure| match failure {
        Failure::Walk(error) => error,
        Failure::Add(file, source) => ActionError::Zip { file, archive, source },
        Failure::Create(source) => ActionError::ZipCreate { archive, source },
    })
}

fn named(relative: &Path, name: &str) -> bool {
    let mut names = name.split('/');
    relative
        .iter()
        .all(|part| names.next().is_some_and(|name| part.eq_ignore_ascii_case(name)))
        && names.next().is_none()
}

enum Failure {
    Walk(ActionError),
    Add(PathBuf, io::Error),
    Create(io::Error),
}

impl From<ActionError> for Failure {
    fn from(error: ActionError) -> Self {
        Self::Walk(error)
    }
}

fn add(
    writer: &mut ZipWriter<File>,
    source: PathBuf,
    relative: &Path,
    directory: bool,
    options: SimpleFileOptions,
) -> Result<(), Failure> {
    let added = if directory {
        writer
            .add_directory_from_path(relative, options.unix_permissions(ARCHIVE_DIRECTORY_MODE))
            .map_err(io::Error::other)
    } else {
        writer
            .start_file_from_path(relative, options.unix_permissions(ARCHIVE_FILE_MODE))
            .map_err(io::Error::other)
            .and_then(|()| File::open(&source))
            .and_then(|mut file| io::copy(&mut file, writer).map(drop))
    };
    added.map_err(|error| Failure::Add(source, error))
}

fn visit<'a, E: From<ActionError>>(
    from: impl IntoIterator<Item = Root<'a>>,
    mut apply: impl FnMut(PathBuf, &Path, bool) -> Result<(), E>,
) -> Result<bool, E> {
    let mut seen = FxHashSet::default();
    entries(from).try_for_each(|entry| {
        let Entry {
            source,
            relative,
            directory,
        } = entry?;
        if seen.contains(&relative) {
            return if directory {
                Ok(())
            } else {
                Err(ActionError::Duplicate {
                    entry: relative.iter().map(|part| part.to_string_lossy()).join("/"),
                }
                .into())
            };
        }
        apply(source, &relative, directory)?;
        seen.insert(relative);
        Ok::<_, E>(())
    })?;
    Ok(!seen.is_empty())
}

fn entries<'a>(from: impl IntoIterator<Item = Root<'a>>) -> impl Iterator<Item = Result<Entry, ActionError>> {
    from.into_iter()
        .flat_map(|root| {
            let (dir, pattern) = match root {
                Root::Path(path) => return Either::Left(iter::once(Ok(path))),
                Root::Pattern(dir, pattern) if pattern.is_path() => {
                    return Either::Left(iter::once(Ok(dir.join(pattern.as_ref()))));
                }
                Root::Pattern(dir, pattern) => (dir, pattern),
            };
            Either::Right(match fingerprint::files([Root::Pattern(dir, pattern)]) {
                Ok(files) => Either::Left(files.into_iter().map(Ok)),
                Err(error) => Either::Right(iter::once(Err(error))),
            })
        })
        .filter(|root| root.as_ref().is_ok_and(|root| root.exists()) || root.is_err())
        .flat_map(|root| match root {
            Ok(root) => Either::Left(walk(root)),
            Err(error) => Either::Right(iter::once(Err(error))),
        })
}

fn walk(root: PathBuf) -> impl Iterator<Item = Result<Entry, ActionError>> {
    let directory = root.is_dir();
    WalkDir::new(&root)
        .min_depth(usize::from(directory))
        .sort_by_file_name()
        .into_iter()
        .map(move |entry| {
            let entry = entry.map_err(|error| ActionError::Fingerprint {
                path: error.path().unwrap_or(&root).to_path_buf(),
                source: error.into(),
            })?;
            let relative = if directory {
                entry
                    .path()
                    .strip_prefix(&root)
                    .map_or_else(|_| entry.path().to_path_buf(), Path::to_path_buf)
            } else {
                PathBuf::from(entry.file_name())
            };
            Ok(Entry {
                directory: entry.file_type().is_dir(),
                source: entry.into_path(),
                relative,
            })
        })
}
