use std::{
    fs,
    io::ErrorKind,
    path::{Path as FsPath, PathBuf},
};

use itertools::Itertools;
use miette::NamedSource;
use serde::de::DeserializeOwned;
use typed_index_collections::TiVec;

mod apply;
mod file;
mod resolve;

use file::{BuildFile, SettingsFile};
use resolve::Document;

use super::{
    Build, Builtin, LoadError, LoadErrorKind, Path, Plugin, ProjectId, Projects, Properties, ReferenceError, Relation,
    StartParameter, TaskId, TaskSpec, Tasks, action,
    config::{self, BUILD_FILE, BUILD_SRC, SETTINGS_FILE},
    error::{self, Source},
    name::{self, Name, Project},
    project, task,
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
    let Declarations {
        default_tasks,
        plugins,
        documents,
    } = documents(&dirs)?;
    let projects = Projects::new(name, paths, dirs, default_tasks, plugins);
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

#[derive(Default)]
struct Declarations {
    default_tasks: TiVec<ProjectId, Vec<String>>,
    plugins: TiVec<ProjectId, Vec<Plugin>>,
    documents: TiVec<ProjectId, Option<Document>>,
}

fn documents(dirs: &TiVec<ProjectId, PathBuf>) -> Result<Declarations, LoadError> {
    dirs.iter()
        .map(|dir| read::<BuildFile>(&dir.join(BUILD_FILE)).and_then(|file| file.map(declaration).transpose()))
        .process_results(|declarations| {
            declarations.fold(Declarations::default(), |mut all, declaration| {
                let (default_tasks, plugins, document) = declaration.unwrap_or_default();
                all.default_tasks.push(default_tasks);
                all.plugins.push(plugins);
                all.documents.push(document);
                all
            })
        })
}

type Declaration = (Vec<String>, Vec<Plugin>, Option<Document>);

fn declaration((source, file): (Source, BuildFile)) -> Result<Declaration, LoadError> {
    let BuildFile {
        plugins,
        default_tasks,
        tasks,
    } = file;
    let plugins = plugins
        .into_iter()
        .map(|id| id.get_ref().parse::<Plugin>().map_err(|_| id))
        .collect::<Result<Vec<_>, _>>();
    match plugins {
        Ok(plugins) => Ok((default_tasks, plugins, Some(Document { source, tasks }))),
        Err(id) => {
            let span = id.span().into();
            Err(LoadErrorKind::UnknownPlugin {
                id: id.into_inner(),
                src: source,
                span,
            }
            .into())
        }
    }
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
