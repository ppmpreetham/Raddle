use std::{
    borrow::Cow,
    fs,
    io::ErrorKind,
    ops::Range,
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
mod resolve;
mod strategy;

use apply::TaskFiles;
use catalog::CatalogFile;
use dependencies::DependencyFile;
use file::{BuildFile, SettingsFile};
use plugin::{BaseFile, Convention, Plugin};
use toml::Spanned;

use super::{
    AttributeValue, Build, Builtin, CapabilityRequest, CatalogError, Configuration, ConfigurationId, Configurations,
    Credentials, Exclude, FilePattern, FileSource, IvyRepository, IvyRoot, LoadError, LoadErrorKind, Module,
    ModuleDependency, NotationError, Path, ProjectId, Projects, Properties, Property, ReferenceError, Relation,
    Repository, StartParameter, TaskId, TaskSpec, Tasks, action,
    config::{
        self, BASE_EXTENSION, BUILD_FILE, CATALOG_FILE, DEFAULT_STATUS, DESCRIPTION, GROUP, INTEGRATION_STATUS,
        JAVA_EXTENSION, SETTINGS_FILE, VERSION,
    },
    dependency::{
        self, Catalog, CatalogPlugin, CatalogVersion, Dependency, Library, Options, RichVersion, VersionConstraint,
    },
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
    let catalog = catalog(&layout.dirs()[Projects::ROOT])?;
    let Declarations {
        default_tasks,
        assigned,
        plugins,
        mut sources,
        bases,
        tasks,
        dependencies,
    } = documents(layout.dirs(), &catalog)?;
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
    let declared = resolve::declare(&projects, tasks, &plugins, bases)?;
    let jvm = plugins
        .iter()
        .map(|plugins| plugins.iter().any(|plugin| plugin.applies(Convention::JvmEcosystem)))
        .collect::<Vec<_>>();
    let (configurations, strategies) =
        configure::configurations(&projects, dependencies, &declared, catalog, &mut sources, &jvm)?;
    let properties = Properties::load(&projects, parameter, assigned)?;
    let tasks = declared.finish((&projects, &properties), &configurations, &mut sources)?;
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
    assigned: TiVec<ProjectId, Vec<Property>>,
    plugins: TiVec<ProjectId, Vec<Plugin>>,
    sources: TiVec<ProjectId, Option<Source>>,
    bases: TiVec<ProjectId, Option<BaseFile>>,
    tasks: TiVec<ProjectId, TaskFiles>,
    dependencies: TiVec<ProjectId, DependencyFile>,
}

fn documents(dirs: &TiSlice<ProjectId, PathBuf>, catalog: &Catalog) -> Result<Declarations, LoadError> {
    dirs.iter()
        .map(|dir| {
            read::<BuildFile>(&dir.join(BUILD_FILE))
                .and_then(|file| file.map(|file| declaration(file, catalog)).transpose())
        })
        .process_results(|declarations| {
            declarations.fold(Declarations::default(), |mut all, declaration| {
                let ((default_tasks, assigned), (plugins, base), source, tasks, dependencies) =
                    declaration.unwrap_or_default();
                all.bases.push(base);
                all.default_tasks.push(default_tasks);
                all.assigned.push(assigned);
                all.plugins.push(plugins);
                all.sources.push(source);
                all.tasks.push(tasks);
                all.dependencies.push(dependencies);
                all
            })
        })
}

type Declaration = (
    (Vec<String>, Vec<Property>),
    (Vec<Plugin>, Option<BaseFile>),
    Option<Source>,
    TaskFiles,
    DependencyFile,
);

fn declaration((source, file): (Source, BuildFile), catalog: &Catalog) -> Result<Declaration, LoadError> {
    let BuildFile {
        plugins,
        group,
        version,
        description,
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
        java,
        base,
    } = file;
    let plugins = plugins.into_iter().try_fold(Vec::new(), |mut applied, request| {
        let plugin = plugin::requested(request, catalog)?;
        plugin.applied().iter().for_each(|&plugin| {
            if !applied.contains(&plugin) {
                applied.push(plugin);
            }
        });
        Ok(applied)
    });
    match plugins {
        Ok(plugins) => {
            let (tasks, mut configurations) = apply::apply(&plugins, tasks, configurations)
                .map_err(|name| LoadError::from(LoadErrorKind::DuplicateTask(Cow::Owned(name.into_string()))))?;
            if let Some(java) = java {
                if !plugins.contains(&Plugin::Java) {
                    return Err(extension(JAVA_EXTENSION, java.span(), source));
                }
                if let Some(consistency) = java.into_inner().consistent_resolution {
                    consistency.apply(&mut configurations);
                }
            }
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
            let assigned = [(GROUP, group), (VERSION, version), (DESCRIPTION, description)]
                .into_iter()
                .filter_map(|(name, value)| Some((name.to_owned(), value?)))
                .collect();
            let base = match (base, plugins.contains(&Plugin::Base)) {
                (Some(base), false) => return Err(extension(BASE_EXTENSION, base.span(), source)),
                (base, true) => Some(base.map_or_else(BaseFile::default, Spanned::into_inner)),
                (None, false) => None,
            };
            Ok((
                (default_tasks, assigned),
                (plugins, base),
                Some(source),
                tasks,
                dependencies,
            ))
        }
        Err((rejected, span)) => Err(rejected.into_error(source, span).into()),
    }
}

fn extension(name: &str, span: Range<usize>, src: Source) -> LoadError {
    LoadErrorKind::UnresolvedReference {
        name: name.to_owned(),
        src,
        span: span.into(),
    }
    .into()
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
