pub mod javac;
pub mod launch;
pub mod scripts;

use std::{
    env::{self, consts::EXE_EXTENSION},
    fs,
    path::{Path, PathBuf},
};

use itertools::Itertools;
use raddle_deps::File as Root;

use super::{
    ActionError,
    config::{self, BIN_DIRECTORY, JAVA_HOME, JAVAC, PATH_VARIABLE},
    fingerprint,
};

fn home() -> Result<PathBuf, ActionError> {
    env::var_os(JAVA_HOME)
        .map(PathBuf::from)
        .or_else(|| {
            env::split_paths(&env::var_os(PATH_VARIABLE)?)
                .map(|dir| dir.join(JAVAC).with_extension(EXE_EXTENSION))
                .find(|javac| javac.is_file())
                .and_then(|javac| fs::canonicalize(javac).ok())
                .and_then(|javac| Some(javac.parent()?.parent()?.to_path_buf()))
        })
        .ok_or(ActionError::NoToolchain)
}

fn tool(home: &Path, name: &str) -> PathBuf {
    home.join(BIN_DIRECTORY).join(name).with_extension(EXE_EXTENSION)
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
    let entries = roots.into_iter().try_fold(Vec::new(), |mut entries, root| {
        match root {
            Root::Path(path) => entries.push(path),
            Root::Pattern(dir, pattern) if pattern.is_path() => entries.push(dir.join(pattern.as_ref())),
            root @ Root::Pattern(..) => entries.extend(fingerprint::files([root])?),
        }
        Ok::<_, ActionError>(entries)
    })?;
    Ok(entries.into_iter().unique().collect())
}
