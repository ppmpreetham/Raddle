use std::{
    fs,
    io::ErrorKind,
    path::{Path as FsPath, PathBuf},
};

use itertools::Itertools;
use miette::NamedSource;
use serde::de::DeserializeOwned;
use typed_index_collections::TiVec;

use super::{
    Build, LoadError, LoadErrorKind, Path, ProjectId, Projects,
    error::Source,
    file::{BUILD_FILE, BuildFile, SETTINGS_FILE, SettingsFile},
    name::{self, Name, Project},
    project,
    resolve::{self, Unresolved},
};

const BUILD_SRC: &str = "buildSrc";

pub fn load(start: &FsPath) -> Result<(Build, ProjectId), LoadError> {
    let start = canonical(start)?;
    let root = start
        .ancestors()
        .find(|dir| dir.join(SETTINGS_FILE).is_file())
        .unwrap_or(&start);
    let settings = read::<SettingsFile>(&root.join(SETTINGS_FILE))?;
    if settings.is_none() && !root.join(BUILD_FILE).is_file() {
        return Err(LoadErrorKind::NoBuild { dir: start }.into());
    }
    let SettingsFile { name, include } = settings.map_or_default(|(_, settings)| settings);
    let root_name = name.map_or_else(|| root_name(root), |name| Ok(Name::<Project>::into_string(name)))?;
    let mut paths = project::ordered(include.into_iter().map(Into::into));
    let mut dirs: TiVec<ProjectId, PathBuf> = paths.iter().map(|path| project::dir(root, path)).collect();
    match problem(&paths, &dirs) {
        Some(Problem::ReservedName) => return Err(LoadErrorKind::ReservedName.into()),
        Some(Problem::MissingDir(id)) => {
            let (path, dir) = (paths.swap_remove(id), dirs.swap_remove(id));
            return Err(LoadErrorKind::MissingProjectDir { path, dir }.into());
        }
        None => {}
    }
    let Some(current) = dirs.position(|dir| canonical(dir).is_ok_and(|dir| dir == start)) else {
        return Err(LoadErrorKind::OutsideBuild { dir: start, root_name }.into());
    };
    let (mut sources, files): (TiVec<ProjectId, Option<Source>>, TiVec<ProjectId, _>) = dirs
        .iter()
        .map(|dir| read::<BuildFile>(&dir.join(BUILD_FILE)))
        .process_results(|files| files.map(Option::unzip).unzip())?;
    let (default_tasks, tasks): (TiVec<ProjectId, _>, Vec<_>) = files
        .into_iter()
        .map(|file| file.map_or_default(|file| (file.default_tasks, file.tasks)))
        .unzip();
    let projects = Projects::new(root_name, paths, dirs, default_tasks);
    let tasks = resolve::tasks(
        &projects,
        tasks.into_iter().enumerate().map(|(id, tasks)| (id.into(), tasks)),
    )
    .map_err(|unresolved| match unresolved {
        Unresolved::Duplicate(name) => LoadError::from(LoadErrorKind::DuplicateTask(name)),
        Unresolved::Reference { project, reason, span } => {
            let src = sources[project]
                .take()
                .unwrap_or_else(|| NamedSource::new("", String::new()));
            LoadErrorKind::Reference { reason, src, span }.into()
        }
    })?;
    Ok((Build { projects, tasks }, current))
}

enum Problem {
    ReservedName,
    MissingDir(ProjectId),
}

fn problem(paths: &TiVec<ProjectId, Path>, dirs: &TiVec<ProjectId, PathBuf>) -> Option<Problem> {
    if paths
        .iter()
        .any(|path| path.depth() == 1 && path.name() == Some(BUILD_SRC))
    {
        return Some(Problem::ReservedName);
    }
    dirs.iter_enumerated()
        .skip(1)
        .find(|(_, dir)| !dir.is_dir())
        .map(|(id, _)| Problem::MissingDir(id))
}

fn root_name(root: &FsPath) -> Result<String, LoadError> {
    let name = root
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());
    name::validate(&name, "project name").map(|()| name).map_err(Into::into)
}

fn canonical(path: &FsPath) -> Result<PathBuf, LoadError> {
    dunce::canonicalize(path).map_err(|source| {
        LoadErrorKind::Read {
            path: path.to_path_buf(),
            source,
        }
        .into()
    })
}

fn read<T: DeserializeOwned>(path: &FsPath) -> Result<Option<(Source, T)>, LoadError> {
    let text = match fs::read_to_string(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        text => text.map_err(|source| LoadErrorKind::Read {
            path: path.to_path_buf(),
            source,
        })?,
    };
    let name = path.display().to_string();
    match toml::from_str(&text) {
        Ok(value) => Ok(Some((NamedSource::new(name, text), value))),
        Err(error) => Err(LoadErrorKind::Syntax {
            message: error.message().to_owned(),
            span: error.span().map(Into::into),
            src: NamedSource::new(name, text),
        }
        .into()),
    }
}
