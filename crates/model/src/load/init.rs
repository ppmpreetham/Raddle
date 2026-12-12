use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path as FsPath, PathBuf},
};

use serde::Deserialize;
use toml::Spanned;

use super::{
    LoadError, LoadErrorKind, Plugin, Source, StartParameter, applied,
    config::{INIT_DIR, INIT_FILE, SCRIPT_EXTENSION},
    dependencies::RepositoryFile,
    read, unknown_plugin,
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
    plugins: Vec<Spanned<String>>,
    #[serde(default)]
    repositories: Vec<RepositoryFile>,
    #[serde(default)]
    properties: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct Init {
    plugins: Vec<(Source, Vec<Spanned<String>>)>,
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
        let explicit: Vec<PathBuf> = start
            .explicit_init_scripts()
            .iter()
            .map(|script| resolved(current, script))
            .collect();
        explicit.iter().try_for_each(|script| validated(script))?;
        explicit
            .into_iter()
            .map(explicit_script)
            .chain(
                start
                    .user_home()
                    .into_iter()
                    .flat_map(user_home)
                    .filter_map(|script| read::<InitFile>(&script).transpose()),
            )
            .try_fold(Self::default(), |init, script| script.map(|script| init.executed(script)))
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
        let plugins = plugins.into_iter().try_fold(Vec::new(), |plugins, (source, ids)| {
            applied(plugins, ids).map_err(|id| unknown_plugin(id, source))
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

    pub fn repositories(&self) -> &[RepositoryFile] {
        &self.repositories
    }

    pub fn into_properties(self) -> BTreeMap<String, String> {
        self.properties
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
