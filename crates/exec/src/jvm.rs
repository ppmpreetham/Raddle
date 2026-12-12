pub mod javac;
pub mod javadoc;

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command as Process,
};

use raddle_deps::File as Root;
use raddle_model::{Build, Toolchain};

use super::{ActionError, config, config::ARGUMENTS_FILE_PREFIX, fingerprint, operations};

fn toolchain(build: &Build) -> Result<&Toolchain, ActionError> {
    build.toolchain().ok_or(ActionError::NoToolchain)
}

fn launched(executable: &Path, file: &Path) -> Process {
    let mut argument = OsString::from(ARGUMENTS_FILE_PREFIX);
    argument.push(file);
    let mut process = Process::new(executable);
    process.arg(argument);
    process
}

fn created(directory: PathBuf) -> Result<PathBuf, ActionError> {
    match fs::create_dir_all(&directory) {
        Ok(()) => Ok(directory),
        Err(source) => Err(ActionError::CreateDirectory {
            path: directory,
            source,
        }),
    }
}

fn entries(roots: Vec<Root<'_>>) -> Result<Vec<PathBuf>, ActionError> {
    roots.into_iter().try_fold(Vec::new(), |mut entries, root| {
        match root {
            Root::Path(path) => entries.push(path),
            Root::Pattern(dir, pattern) if pattern.is_path() => entries.push(dir.join(pattern.as_ref())),
            root @ Root::Pattern(..) => entries.extend(fingerprint::files([root])?),
        }
        Ok(entries)
    })
}
