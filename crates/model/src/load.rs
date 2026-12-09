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
mod catalog;
mod configure;
mod dependencies;
mod file;
mod plugin;
mod resolve;
mod strategy;

use apply::TaskFiles;
use catalog::CatalogFile;
use dependencies::DependencyFile;
use file::{BuildFile, SettingsFile};
use plugin::{Convention, Plugin};

use super::{
    AttributeValue, Build, Builtin, CapabilityRequest, CatalogError, Configuration, ConfigurationId, Configurations,
    Credentials, Exclude, FilePattern, FileSource, IvyRepository, IvyRoot, LoadError, LoadErrorKind, Module,
    ModuleDependency, NotationError, Path, ProjectId, Projects, Properties, ReferenceError, Relation, Repository,
    StartParameter, TaskId, TaskSpec, Tasks, action,
    config::{self, BUILD_FILE, BUILD_SRC, CATALOG_FILE, DEFAULT_STATUS, INTEGRATION_STATUS, SETTINGS_FILE},
    dependency::{self, Catalog, CatalogVersion, Dependency, Library, Options, RichVersion, VersionConstraint},
    error::{self, Source},
    name::{self, Name, Project},
    project, resolution, task,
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
        mut sources,
        tasks,
        dependencies,
    } = documents(&dirs)?;
    let rules = plugins
        .iter()
        .map(|plugins| plugins.iter().flat_map(|plugin| plugin.rules()).copied().collect())
        .collect();
    let status = plugins
        .iter()
        .map(|plugins| {
            if plugins
                .iter()
                .any(|plugin| plugin.applies(Convention::IntegrationStatus))
            {
                INTEGRATION_STATUS
            } else {
                DEFAULT_STATUS
            }
        })
        .collect();
    let projects = Projects::new(name, paths, dirs, default_tasks, rules, status);
    let catalog = catalog(projects.dir(Projects::ROOT))?;
    let declared = resolve::declare(&projects, tasks, &plugins)?;
    let jvm = plugins
        .iter()
        .map(|plugins| plugins.iter().any(|plugin| plugin.applies(Convention::JvmEcosystem)))
        .collect::<Vec<_>>();
    let (configurations, strategies) =
        configure::configurations(&projects, dependencies, &declared, catalog, &mut sources, &jvm)?;
    let tasks = declared.finish(&projects, &configurations, &mut sources)?;
    let properties = Properties::load(&projects, parameter)?;
    Ok((
        Build {
            projects,
            tasks,
            configurations,
            strategies,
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
    sources: TiVec<ProjectId, Option<Source>>,
    tasks: TiVec<ProjectId, TaskFiles>,
    dependencies: TiVec<ProjectId, DependencyFile>,
}

fn documents(dirs: &TiVec<ProjectId, PathBuf>) -> Result<Declarations, LoadError> {
    dirs.iter()
        .map(|dir| read::<BuildFile>(&dir.join(BUILD_FILE)).and_then(|file| file.map(declaration).transpose()))
        .process_results(|declarations| {
            declarations.fold(Declarations::default(), |mut all, declaration| {
                let (default_tasks, plugins, source, tasks, dependencies) = declaration.unwrap_or_default();
                all.default_tasks.push(default_tasks);
                all.plugins.push(plugins);
                all.sources.push(source);
                all.tasks.push(tasks);
                all.dependencies.push(dependencies);
                all
            })
        })
}

type Declaration = (Vec<String>, Vec<Plugin>, Option<Source>, TaskFiles, DependencyFile);

fn declaration((source, file): (Source, BuildFile)) -> Result<Declaration, LoadError> {
    let BuildFile {
        plugins,
        default_tasks,
        tasks,
        repositories,
        configurations,
        dependencies,
        constraints,
        modules,
        components,
        dependency_locking,
        attributes_schema,
        transforms,
        exclusive_content,
    } = file;
    let dependencies = DependencyFile {
        repositories,
        configurations,
        dependencies,
        constraints,
        modules,
        components,
        locking: dependency_locking,
        attributes_schema,
        transforms,
        exclusive_content,
    };
    let plugins = plugins
        .into_iter()
        .map(|id| id.get_ref().parse::<Plugin>().map_err(|_| id))
        .collect::<Result<Vec<_>, _>>();
    match plugins {
        Ok(plugins) => Ok((default_tasks, plugins, Some(source), tasks, dependencies)),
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

fn catalog(root: &FsPath) -> Result<Catalog, LoadError> {
    read::<CatalogFile>(&root.join(CATALOG_FILE))?.map_or_else(
        || Ok(Catalog::default()),
        |(_, file)| Catalog::try_from(file).map_err(LoadError::from),
    )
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
