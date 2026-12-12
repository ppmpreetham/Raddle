use std::{
    collections::BTreeMap,
    fs, iter, mem,
    path::{Component, Path as FsPath, PathBuf},
};

use serde::Deserialize;
use toml::Spanned;

use super::{
    BuildFile, Catalog, Compatibility, Declaration, DependencyFile, LoadError, LoadErrorKind, Plugin, Source,
    StartParameter, apply,
    config::{INIT_DIR, INIT_FILE, SCRIPT_EXTENSION},
    dependencies::RepositoryFile,
    duplicate,
    plugin::{self, BaseFile, PluginRequest, applying},
    read,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InitFile {
    #[serde(default)]
    allprojects: Allprojects,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Allprojects {
    #[serde(default)]
    plugins: Vec<Spanned<PluginRequest>>,
    #[serde(default)]
    repositories: Vec<RepositoryFile>,
    #[serde(default)]
    properties: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct Init {
    plugins: Vec<(Source, Vec<Spanned<PluginRequest>>)>,
    repositories: Vec<RepositoryFile>,
    properties: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct Loaded {
    plugins: Vec<Plugin>,
    repositories: Vec<RepositoryFile>,
    properties: BTreeMap<String, String>,
}

impl Init {
    pub fn execute(current: &FsPath, start: &StartParameter) -> Result<Self, LoadError> {
        let (scripts, home) = start.init();
        let explicit: Vec<PathBuf> = scripts.iter().map(|script| resolved(current, script)).collect();
        explicit.iter().try_for_each(|script| validated(script))?;
        explicit
            .into_iter()
            .map(explicit_script)
            .chain(
                home.into_iter()
                    .flat_map(user_home)
                    .filter_map(|script| read::<InitFile>(&script).transpose()),
            )
            .try_fold(Self::default(), |init, script| {
                script.map(|script| init.executed(script))
            })
    }

    fn executed(mut self, (source, file): (Source, InitFile)) -> Self {
        let Allprojects {
            plugins,
            repositories,
            properties,
        } = file.allprojects;
        if !plugins.is_empty() {
            self.plugins.push((source, plugins));
        }
        self.repositories.extend(repositories);
        self.properties.extend(properties);
        self
    }

    pub fn loaded(self) -> Result<Loaded, LoadError> {
        let Self {
            plugins,
            repositories,
            properties,
        } = self;
        let catalog = Catalog::default();
        let plugins = plugins
            .into_iter()
            .try_fold(Vec::new(), |applied, (source, requests)| {
                requests
                    .into_iter()
                    .try_fold(applied, |applied, request| {
                        plugin::requested(request, &catalog).map(|plugin| applying(applied, plugin))
                    })
                    .map_err(|(rejected, span)| LoadError::from(rejected.into_error(source, span)))
            })?;
        Ok(Loaded {
            plugins,
            repositories,
            properties,
        })
    }
}

impl Loaded {
    pub fn plugins(&self) -> &[Plugin] {
        &self.plugins
    }

    pub fn bare(&self, name: &str) -> Result<Declaration, LoadError> {
        let BuildFile {
            tasks, configurations, ..
        } = BuildFile::default();
        let (mut tasks, configurations) =
            apply::apply((&self.plugins[..], iter::empty()), tasks, configurations).map_err(duplicate)?;
        apply::application(None, &self.plugins, (&mut tasks, name)).unwrap_or_default();
        let dependencies = DependencyFile {
            configurations,
            ..DependencyFile::default()
        };
        let base = self
            .plugins
            .contains(&Plugin::Base)
            .then(|| (BaseFile::default(), Compatibility::default()));
        Ok((
            (Vec::new(), Vec::new()),
            (self.plugins().to_vec(), base),
            None,
            tasks,
            (dependencies, None),
        ))
    }

    pub fn repositories(&self) -> &[RepositoryFile] {
        &self.repositories
    }

    pub fn take_properties(&mut self) -> BTreeMap<String, String> {
        mem::take(&mut self.properties)
    }
}

fn resolved(current: &FsPath, script: &FsPath) -> PathBuf {
    current
        .join(script)
        .components()
        .fold(PathBuf::new(), |mut normal, component| {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    normal.pop();
                }
                Component::Prefix(_) | Component::RootDir | Component::Normal(_) => normal.push(component),
            }
            normal
        })
}

fn validated(script: &FsPath) -> Result<(), LoadError> {
    if script.is_file() {
        Ok(())
    } else if script.exists() {
        Err(LoadErrorKind::InitScriptNotFile(script.to_path_buf()).into())
    } else {
        Err(LoadErrorKind::MissingInitScript(script.to_path_buf()).into())
    }
}

fn explicit_script(script: PathBuf) -> Result<(Source, InitFile), LoadError> {
    read::<InitFile>(&script)?.ok_or_else(|| LoadErrorKind::MissingInitScript(script).into())
}

fn user_home(home: &FsPath) -> impl Iterator<Item = PathBuf> {
    let script = home.join(INIT_FILE);
    let mut found: Vec<PathBuf> = fs::read_dir(home.join(INIT_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .is_some_and(|name| name.as_encoded_bytes().ends_with(SCRIPT_EXTENSION.as_bytes()))
        })
        .collect();
    found.sort_unstable();
    script.is_file().then_some(script).into_iter().chain(found)
}
