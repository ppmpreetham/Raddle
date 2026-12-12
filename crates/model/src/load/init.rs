use std::{
    collections::BTreeMap,
    ffi::OsStr,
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
    sources: Vec<Source>,
    plugins: Vec<Plugin>,
    properties: BTreeMap<String, String>,
}

impl Init {
    pub fn execute(current: &FsPath, start: &StartParameter) -> Result<Self, LoadError> {
        let explicit = || start.explicit_init_scripts().iter().map(|script| resolved(current, script));
        explicit().try_for_each(validated)?;
        explicit()
            .chain(start.user_home().into_iter().flat_map(user_home))
            .filter_map(|script| read::<InitFile>(&script).transpose())
            .try_fold(Self::default(), |init, script| init.executed(script?))
    }

    fn executed(self, (source, file): (Source, InitFile)) -> Result<Self, LoadError> {
        let Self {
            mut sources,
            plugins,
            mut properties,
        } = self;
        let Allprojects {
            plugins: ids,
            properties: assigned,
            ..
        } = file.allprojects;
        let plugins = match applied(plugins, ids) {
            Ok(plugins) => plugins,
            Err(id) => return Err(unknown_plugin(id, Some(source))),
        };
        sources.push(source);
        properties.extend(assigned);
        Ok(Self {
            sources,
            plugins,
            properties,
        })
    }

    pub fn plugins(&self) -> &[Plugin] {
        &self.plugins
    }

    pub fn repositories(&self) -> impl Iterator<Item = RepositoryFile> {
        self.sources.iter().flat_map(|source| {
            toml::from_str::<InitFile>(source.inner())
                .expect("init scripts are executed before the build loads")
                .allprojects
                .repositories
        })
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

fn validated(script: PathBuf) -> Result<(), LoadError> {
    if script.is_file() {
        Ok(())
    } else if script.exists() {
        Err(LoadErrorKind::InitScriptNotFile(script).into())
    } else {
        Err(LoadErrorKind::MissingInitScript(script).into())
    }
}

fn user_home(home: &FsPath) -> impl Iterator<Item = PathBuf> {
    let script = home.join(INIT_FILE);
    let mut found: Vec<PathBuf> = fs::read_dir(home.join(INIT_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension() == Some(OsStr::new(SCRIPT_EXTENSION)))
        .collect();
    found.sort_unstable();
    script.is_file().then_some(script).into_iter().chain(found)
}
