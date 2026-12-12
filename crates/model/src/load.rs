use std::{
    borrow::Cow,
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
mod init;
mod plugin;
mod resolve;
mod strategy;

use apply::TaskFiles;
use catalog::CatalogFile;
use dependencies::DependencyFile;
use file::{BuildFile, PublishingFile, SettingsFile};
use init::{Init, Loaded};
use plugin::{BaseFile, Convention, Feature, Plugin, extension};
use toml::Spanned;

use super::{
    Action, AttributeValue, Build, Builtin, CapabilityRequest, CatalogError, Command, Compatibility, Compile, Component,
    Configuration, ConfigurationId, Configurations, Credentials, Exclude, FilePattern, FileSource, IvyRepository,
    IvyRoot, JavaVersion, Javadoc, Launch, LoadError, LoadErrorKind, Module, ModuleDependency, NotationError, Path,
    ProjectId, Projects, Properties, Property, Publication, PublicationId, Publications, Publish, PublishingRepository,
    ReferenceError, Relation, Repository, RepositoryId, RepositoryRoot, Scope, StartParameter, StartScripts, TaskId,
    TaskSpec, Tasks,
    config::{
        self, BASE_EXTENSION, BUILD_FILE, CATALOG_FILE, DESCRIPTION, GROUP, JAVA_EXTENSION, PUBLISHING_EXTENSION,
        SETTINGS_FILE, VERSION,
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
    let init = Init::execute(&start, &parameter)?;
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
    let init = init.loaded()?;
    let catalog = catalog(&layout.dirs()[Projects::ROOT])?;
    let Declarations {
        default_tasks,
        assigned,
        plugins,
        mut sources,
        bases,
        tasks,
        dependencies,
        publishing,
    } = documents(&layout, &catalog, &init)?;
    let rules = plugins
        .iter()
        .map(|plugins| plugins.iter().flat_map(|plugin| plugin.rules()).copied().collect())
        .collect();
    let status = plugins.iter().map(|plugins| plugin::status(plugins)).collect();
    let projects = layout.into_projects(default_tasks, rules, status);
    let declared = resolve::declare(&projects, tasks, (&plugins, publishing), bases)?;
    let jvm = plugins
        .iter()
        .map(|plugins| plugins.iter().any(|plugin| plugin.applies(Convention::JvmEcosystem)))
        .collect::<Vec<_>>();
    let (configurations, strategies) = configure::configurations(
        &projects,
        dependencies,
        init.repositories(),
        &declared,
        catalog,
        &mut sources,
        &jvm,
    )?;
    let properties = Properties::load(&projects, parameter, (assigned, init.into_properties()))?;
    let (tasks, publications) = declared.finish((&projects, &properties), &configurations, &mut sources)?;
    Ok((
        Build {
            projects,
            toolchain: task::toolchain(&tasks),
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
    assigned: TiVec<ProjectId, Vec<Property>>,
    plugins: TiVec<ProjectId, Vec<Plugin>>,
    sources: TiVec<ProjectId, Option<Source>>,
    bases: TiVec<ProjectId, Option<(BaseFile, Compatibility)>>,
    tasks: TiVec<ProjectId, TaskFiles>,
    dependencies: TiVec<ProjectId, DependencyFile>,
    publishing: TiVec<ProjectId, Option<PublishingFile>>,
}

fn documents(layout: &project::Layout, catalog: &Catalog, init: &Loaded) -> Result<Declarations, LoadError> {
    layout
        .named()
        .map(|(dir, name)| {
            read::<BuildFile>(&dir.join(BUILD_FILE))
                .and_then(|file| file.map_or_else(|| init.bare(name), |file| declaration(file, (catalog, name), init)))
        })
        .process_results(|declarations| {
            declarations.fold(Declarations::default(), |mut all, declaration| {
                let ((default_tasks, assigned), (plugins, base), source, tasks, (dependencies, published)) = declaration;
                all.bases.push(base);
                all.default_tasks.push(default_tasks);
                all.assigned.push(assigned);
                all.plugins.push(plugins);
                all.sources.push(source);
                all.tasks.push(tasks);
                all.dependencies.push(dependencies);
                all.publishing.push(published);
                all
            })
        })
}

type Declaration = (
    (Vec<String>, Vec<Property>),
    (Vec<Plugin>, Option<(BaseFile, Compatibility)>),
    Option<Source>,
    TaskFiles,
    (DependencyFile, Option<PublishingFile>),
);

fn duplicate(name: Name<name::Task>) -> LoadError {
    LoadErrorKind::DuplicateTask(Cow::Owned(name.into_string())).into()
}

fn declaration(
    (source, file): (Source, BuildFile),
    (catalog, name): (&Catalog, &str),
    init: &Loaded,
) -> Result<Declaration, LoadError> {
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
        application,
        publishing,
    } = file;
    let plugins = plugins
        .into_iter()
        .try_fold(init.plugins().to_vec(), |applied, request| {
            plugin::requested(request, catalog).map(|plugin| plugin::applying(applied, plugin))
        });
    match plugins {
        Ok(plugins) => {
            if let Some(java) = java.as_ref().filter(|_| !plugins.contains(&Plugin::Java)) {
                return Err(extension(JAVA_EXTENSION, java.span(), source));
            }
            if let Some(publishing) = publishing.as_ref().filter(|_| !plugins.contains(&Plugin::Publishing)) {
                return Err(extension(PUBLISHING_EXTENSION, publishing.span(), source));
            }
            let java = java.map_or_default(Spanned::into_inner);
            let features = (&plugins[..], java.features());
            let (mut tasks, mut configurations) = apply::apply(features, tasks, configurations).map_err(duplicate)?;
            if let Err((missing, span)) = apply::application(application, &plugins, (&mut tasks, name)) {
                return Err(extension(missing, span, source));
            }
            if let Some(consistency) = java.consistent_resolution {
                consistency.apply(&mut configurations);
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
                (base, true) => Some((base.map_or_default(Spanned::into_inner), java.compatibility())),
                (None, false) => None,
            };
            Ok((
                (default_tasks, assigned),
                (plugins, base),
                Some(source),
                tasks,
                (dependencies, publishing.map(Spanned::into_inner)),
            ))
        }
        Err((rejected, span)) => Err(rejected.into_error(source, span).into()),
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
