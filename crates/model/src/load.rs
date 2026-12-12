use std::{
    borrow::Cow,
    fs,
    io::ErrorKind,
    path::{Path as FsPath, PathBuf},
};

use itertools::Itertools;
use miette::NamedSource;
use serde::de::DeserializeOwned;
use typed_index_collections::{TiSlice, TiVec};

mod apply;
mod catalog;
mod configure;
mod dependencies;
mod file;
mod plugin;
mod publishing;
mod resolve;
mod strategy;

use apply::TaskFiles;
use catalog::CatalogFile;
use dependencies::DependencyFile;
use file::{BuildFile, SettingsFile};
use plugin::{Convention, Plugin};
use publishing::PublishingFile;

use super::{
    Action, AttributeValue, Build, Builtin, CapabilityRequest, CatalogError, Component, Configuration, ConfigurationId,
    Configurations, Credentials, Exclude, FilePattern, FileSource, IvyRepository, IvyRoot, LoadError, LoadErrorKind,
    Module, ModuleDependency, NotationError, Path, ProjectId, Projects, Properties, Publication, PublicationId,
    Publications, Publish, PublishingRepository, ReferenceError, Relation, Repository, RepositoryId, RepositoryRoot,
    StartParameter, TaskId, TaskSpec, Tasks, action, is_identifier,
    config::{self, BUILD_FILE, CATALOG_FILE, DEFAULT_STATUS, INTEGRATION_STATUS, SETTINGS_FILE},
    dependency::{self, Catalog, CatalogVersion, Dependency, Library, Options, RichVersion, VersionConstraint},
    error::{self, Source},
    name::{self, Name, Project},
    project, resolution, task,
};

pub fn load(start: &FsPath, parameter: StartParameter) -> Result<(Build, ProjectId), LoadError> {
    let start = canonical(start)?;
    let layout = layout(&start)?;
    let Some(current) = layout
        .dirs()
        .position(|dir| canonical(dir).is_ok_and(|dir| dir == start))
    else {
        return Err(LoadErrorKind::OutsideBuild {
            dir: start,
            root_name: layout.into_root_name(),
        }
        .into());
    };
    let Declarations {
        default_tasks,
        plugins,
        mut sources,
        tasks,
        dependencies,
        publishing,
    } = documents(layout.dirs())?;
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
    let projects = layout.into_projects(default_tasks, rules, status);
    let catalog = catalog(projects.dir(Projects::ROOT))?;
    let publications = publishing::publications(&projects, publishing, &plugins)?;
    let declared = resolve::declare(&projects, tasks, &plugins, &publications)?;
    let jvm = plugins
        .iter()
        .map(|plugins| plugins.iter().any(|plugin| plugin.applies(Convention::JvmEcosystem)))
        .collect::<Vec<_>>();
    let (configurations, strategies) =
        configure::configurations(&projects, dependencies, &declared, catalog, &mut sources, &jvm)?;
    let tasks = declared.finish(&projects, &configurations, &publications, &mut sources)?;
    let properties = Properties::load(&projects, parameter)?;
    Ok((
        Build {
            projects,
            tasks,
            configurations,
            strategies,
            properties,
            publications,
        },
        current,
    ))
}

fn layout(start: &FsPath) -> Result<project::Layout, LoadError> {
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
    project::Layout::new(root, name, include.into_iter().map(Into::into)).checked()
}

#[derive(Default)]
struct Declarations {
    default_tasks: TiVec<ProjectId, Vec<String>>,
    plugins: TiVec<ProjectId, Vec<Plugin>>,
    sources: TiVec<ProjectId, Option<Source>>,
    tasks: TiVec<ProjectId, TaskFiles>,
    dependencies: TiVec<ProjectId, DependencyFile>,
    publishing: TiVec<ProjectId, Option<PublishingFile>>,
}

fn documents(dirs: &TiSlice<ProjectId, PathBuf>) -> Result<Declarations, LoadError> {
    dirs.iter()
        .map(|dir| read::<BuildFile>(&dir.join(BUILD_FILE)).and_then(|file| file.map(declaration).transpose()))
        .process_results(|declarations| {
            declarations.fold(Declarations::default(), |mut all, declaration| {
                let (default_tasks, plugins, source, tasks, dependencies, publishing) = declaration.unwrap_or_default();
                all.default_tasks.push(default_tasks);
                all.plugins.push(plugins);
                all.sources.push(source);
                all.tasks.push(tasks);
                all.dependencies.push(dependencies);
                all.publishing.push(publishing);
                all
            })
        })
}

type Declaration = (
    Vec<String>,
    Vec<Plugin>,
    Option<Source>,
    TaskFiles,
    DependencyFile,
    Option<PublishingFile>,
);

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
        publishing,
    } = file;
    let plugins = plugins.into_iter().try_fold(Vec::new(), |mut applied, id| {
        let Ok(plugin) = id.get_ref().parse::<Plugin>() else {
            return Err(id);
        };
        plugin.applied().iter().for_each(|&plugin| {
            if !applied.contains(&plugin) {
                applied.push(plugin);
            }
        });
        Ok(applied)
    });
    match plugins {
        Ok(plugins) => {
            let (tasks, configurations) = apply::apply(&plugins, tasks, configurations)
                .map_err(|name| LoadError::from(LoadErrorKind::DuplicateTask(Cow::Owned(name.into_string()))))?;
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
            Ok((default_tasks, plugins, Some(source), tasks, dependencies, publishing))
        }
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
