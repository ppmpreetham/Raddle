use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::File,
    io::ErrorKind,
    path::{Path as FsPath, PathBuf},
};

use itertools::{Either, Itertools};
use typed_index_collections::TiVec;

use super::{
    LoadError, LoadErrorKind, ProjectId, Projects,
    config::{ENVIRONMENT_PREFIX, PROPERTIES_FILE, SYSTEM_PREFIX, VERIFICATION_PROPERTY},
};

type Layer = BTreeMap<String, String>;

pub type Property = (String, String);

#[derive(Debug, Default)]
struct Overrides {
    environment: Layer,
    system: Layer,
    system_project: Layer,
    project: Layer,
}

#[derive(Debug, Default)]
pub struct StartParameter<'a> {
    user_home: Option<&'a FsPath>,
    init_scripts: Vec<PathBuf>,
    network: Network,
    locks: Locks,
    overrides: Overrides,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Network {
    pub offline: bool,
    pub refresh: bool,
}

#[derive(Debug, Default)]
pub struct Locks {
    write: bool,
    update: Vec<String>,
    verification: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Writes<'p> {
    pub locks: bool,
    pub updates: &'p [String],
    pub verification: &'p [String],
}

impl<'a> StartParameter<'a> {
    pub fn new(
        user_home: Option<&'a FsPath>,
        environment: impl IntoIterator<Item = (OsString, OsString)>,
        system: Vec<Property>,
        project: Vec<Property>,
    ) -> Self {
        let (system_project, system): (Layer, Layer) = system.into_iter().partition_map(|(mut name, value)| {
            if name.starts_with(SYSTEM_PREFIX) {
                name.drain(..SYSTEM_PREFIX.len());
                Either::Left((name, value))
            } else {
                Either::Right((name, value))
            }
        });
        let overrides = Overrides {
            environment: named(
                environment
                    .into_iter()
                    .filter_map(|(name, value)| {
                        let mut name = name
                            .into_string()
                            .ok()
                            .filter(|name| name.starts_with(ENVIRONMENT_PREFIX))?;
                        name.drain(..ENVIRONMENT_PREFIX.len());
                        Some((
                            name,
                            value
                                .into_string()
                                .unwrap_or_else(|value| value.to_string_lossy().into_owned()),
                        ))
                    })
                    .collect(),
            ),
            system: named(system),
            system_project: named(system_project),
            project: named(project.into_iter().collect()),
        };
        Self {
            user_home,
            init_scripts: Vec::new(),
            network: Network::default(),
            locks: Locks::default(),
            overrides,
        }
    }

    #[must_use]
    pub fn init_scripts(mut self, scripts: Vec<PathBuf>) -> Self {
        self.init_scripts = scripts;
        self
    }

    pub(crate) fn init(&self) -> (&[PathBuf], Option<&'a FsPath>) {
        (&self.init_scripts, self.user_home)
    }

    #[must_use]
    pub fn locks(mut self, write: bool, update: Vec<String>) -> Self {
        self.locks = Locks {
            write: write || !update.is_empty(),
            update,
            verification: std::mem::take(&mut self.locks.verification),
        };
        self
    }

    #[must_use]
    pub fn write_verification(mut self, kinds: Vec<String>) -> Self {
        self.locks.verification = kinds;
        self
    }

    #[must_use]
    pub const fn offline(mut self, offline: bool, refresh: bool) -> Self {
        self.network = Network { offline, refresh };
        self
    }

    #[must_use]
    pub fn verification(mut self, mode: Option<String>) -> Self {
        if let Some(mode) = mode {
            self.overrides.system.insert(VERIFICATION_PROPERTY.to_owned(), mode);
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Project(ProjectId),
    Gradle(ProjectId),
    Build,
}

#[derive(Debug)]
pub struct Properties {
    overrides: Overrides,
    gradle_user_home: Option<PathBuf>,
    network: Network,
    locks: Locks,
    init: Layer,
    user_home: Layer,
    projects: TiVec<ProjectId, Layer>,
    assigned: TiVec<ProjectId, Layer>,
}

impl Properties {
    pub(crate) fn load(
        projects: &Projects,
        start: StartParameter,
        (assigned, init): (TiVec<ProjectId, Vec<Property>>, Layer),
    ) -> Result<Self, LoadError> {
        let user_home = start.user_home.map(read).transpose()?.unwrap_or_default();
        let projects = projects
            .ids()
            .map(|project| read(projects.dir(project)))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            overrides: start.overrides,
            gradle_user_home: start.user_home.map(FsPath::to_path_buf),
            network: start.network,
            locks: start.locks,
            init,
            user_home,
            projects,
            assigned: assigned.into_iter().map(|pairs| pairs.into_iter().collect()).collect(),
        })
    }

    #[must_use]
    pub fn gradle_user_home(&self) -> Option<&FsPath> {
        self.gradle_user_home.as_deref()
    }

    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[must_use]
    pub fn writes(&self) -> Writes<'_> {
        Writes {
            locks: self.locks.write,
            updates: &self.locks.update,
            verification: &self.locks.verification,
        }
    }

    #[must_use]
    pub fn get(&self, scope: Scope, name: &str) -> Option<&str> {
        match scope {
            Scope::Project(project) => find(self.project_layers(project), name),
            Scope::Gradle(project) => find(self.gradle_layers(project), name),
            Scope::Build => find(
                [&self.overrides.system, &self.user_home, &self.projects[Projects::ROOT]].into_iter(),
                name,
            ),
        }
    }

    pub fn entries(&self, project: ProjectId) -> impl Iterator<Item = (&str, &str)> {
        self.project_layers(project)
            .enumerate()
            .map(|(rank, layer)| {
                layer
                    .iter()
                    .map(move |(name, value)| (name.as_str(), rank, value.as_str()))
            })
            .kmerge_by(|left, right| (left.0, left.1) < (right.0, right.1))
            .dedup_by(|left, right| left.0 == right.0)
            .map(|(name, _, value)| (name, value))
    }

    fn project_layers(&self, project: ProjectId) -> impl Iterator<Item = &Layer> {
        [&self.assigned[project], &self.init]
            .into_iter()
            .chain(self.gradle_layers(project))
    }

    fn gradle_layers(&self, project: ProjectId) -> impl Iterator<Item = &Layer> {
        [
            &self.overrides.project,
            &self.overrides.system_project,
            &self.overrides.environment,
            &self.user_home,
            &self.projects[project],
            &self.projects[Projects::ROOT],
        ]
        .into_iter()
    }
}

fn find<'a>(mut layers: impl Iterator<Item = &'a Layer>, name: &str) -> Option<&'a str> {
    layers.find_map(|layer| layer.get(name)).map(String::as_str)
}

fn named(mut layer: Layer) -> Layer {
    layer.remove("");
    layer
}

fn read(dir: &FsPath) -> Result<Layer, LoadError> {
    let path = dir.join(PROPERTIES_FILE);
    match File::open(&path) {
        Ok(file) => java_properties::read(file)
            .map(|properties| named(properties.into_iter().collect()))
            .map_err(|source| LoadErrorKind::Properties { path, source }.into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Layer::new()),
        Err(source) => Err(LoadErrorKind::Read { path, source }.into()),
    }
}
