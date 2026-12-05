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
    Build, LoadError, LoadErrorKind, Path, ProjectId, Projects, Properties, StartParameter,
    config::{BUILD_FILE, BUILD_SRC, SETTINGS_FILE},
    error::Source,
    file::{BuildFile, SettingsFile},
    name::{self, Name, Project},
    project,
    resolve::{self, Document},
};

struct Layout {
    name: String,
    paths: TiVec<ProjectId, Path>,
    dirs: TiVec<ProjectId, PathBuf>,
}

pub fn load(start: &FsPath, parameter: StartParameter) -> Result<(Build, ProjectId), LoadError> {
    let start = canonical(start)?;
    let Layout { name, paths, dirs } = layout(&start)?;
    let Some(current) = dirs.position(|dir| canonical(dir).is_ok_and(|dir| dir == start)) else {
        return Err(LoadErrorKind::OutsideBuild {
            dir: start,
            root_name: name,
        }
        .into());
    };
    let (default_tasks, documents) = documents(&dirs)?;
    let projects = Projects::new(name, paths, dirs, default_tasks);
    let tasks = resolve::tasks(&projects, documents)?;
    let properties = Properties::load(&projects, parameter)?;
    Ok((
        Build {
            projects,
            tasks,
            properties,
        },
        current,
    ))
}

fn layout(start: &FsPath) -> Result<Layout, LoadError> {
    let root = start
        .ancestors()
        .find(|dir| dir.join(SETTINGS_FILE).is_file())
        .unwrap_or(start);
    let settings = read::<SettingsFile>(&root.join(SETTINGS_FILE))?;
    if settings.is_none() && !root.join(BUILD_FILE).is_file() {
        return Err(LoadErrorKind::NoBuild {
            dir: start.to_path_buf(),
        }
        .into());
    }
    let SettingsFile { name, include } = settings.map_or_default(|(_, settings)| settings);
    let name = name.map_or_else(|| root_name(root), |name| Ok(Name::<Project>::into_string(name)))?;
    let paths = project::ordered(include.into_iter().map(Into::into));
    let dirs: TiVec<ProjectId, PathBuf> = paths.iter().map(|path| project::dir(root, path)).collect();
    let mut layout = Layout { name, paths, dirs };
    if layout
        .paths
        .iter()
        .any(|path| path.depth() == 1 && path.name() == Some(BUILD_SRC))
    {
        return Err(LoadErrorKind::ReservedName.into());
    }
    if let Some(missing) = layout.dirs.iter().skip(1).position(|dir| !dir.is_dir()) {
        let missing = ProjectId::from(missing + 1);
        let (path, dir) = (layout.paths.swap_remove(missing), layout.dirs.swap_remove(missing));
        return Err(LoadErrorKind::MissingProjectDir { path, dir }.into());
    }
    Ok(layout)
}

type Documents = (TiVec<ProjectId, Vec<String>>, TiVec<ProjectId, Option<Document>>);

fn documents(dirs: &TiVec<ProjectId, PathBuf>) -> Result<Documents, LoadError> {
    dirs.iter()
        .map(|dir| read::<BuildFile>(&dir.join(BUILD_FILE)))
        .process_results(|files| {
            files
                .map(|file| {
                    file.map_or_default(|(source, BuildFile { default_tasks, tasks })| {
                        (default_tasks, Some(Document { source, tasks }))
                    })
                })
                .unzip()
        })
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
