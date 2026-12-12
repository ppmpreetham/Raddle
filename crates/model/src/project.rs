use std::{
    collections::BTreeSet,
    fmt, iter,
    path::{Path as FsPath, PathBuf},
};

use raddle_rows::Rows;
use typed_index_collections::{TiSlice, TiVec};

mod project_property;
mod properties;
mod publishing;

pub use project_property::{project_properties, project_property};
pub use properties::{Network, Properties, Property, Scope, StartParameter, Writes};
pub use publishing::{Component, Coordinates, Publication, Publications, PublishingRepository, RepositoryRoot};

use super::{
    Build, ConfigurationId, Configurations, LoadError, LoadErrorKind, Path, ProjectId, PublicationId, RepositoryId,
    config,
};

#[derive(Debug)]
pub struct Projects {
    root_name: String,
    path: TiVec<ProjectId, Path>,
    dir: TiVec<ProjectId, PathBuf>,
    parent: TiVec<ProjectId, Option<ProjectId>>,
    children: Rows<ProjectId, ProjectId>,
    default_tasks: Rows<ProjectId, String>,
    rules: Rows<ProjectId, &'static str>,
    status: TiVec<ProjectId, &'static str>,
}

impl Projects {
    pub const ROOT: ProjectId = ProjectId(0);

    pub fn ids(&self) -> impl ExactSizeIterator<Item = ProjectId> {
        self.path.keys()
    }

    #[must_use]
    pub fn path(&self, id: ProjectId) -> &Path {
        &self.path[id]
    }

    #[must_use]
    pub fn name(&self, id: ProjectId) -> &str {
        name(&self.path[id], &self.root_name)
    }

    #[must_use]
    pub fn dir(&self, id: ProjectId) -> &FsPath {
        &self.dir[id]
    }

    #[must_use]
    pub fn default_tasks(&self, id: ProjectId) -> &[String] {
        self.default_tasks.get(id)
    }

    #[must_use]
    pub(crate) fn find(&self, path: &Path) -> Option<ProjectId> {
        find(&self.path, path)
    }

    #[must_use]
    pub fn rules(&self, id: ProjectId) -> &[&'static str] {
        self.rules.get(id)
    }

    pub(crate) fn status(&self, id: ProjectId) -> &'static str {
        self.status[id]
    }

    pub(crate) fn parent(&self, id: ProjectId) -> Option<ProjectId> {
        self.parent[id]
    }

    #[must_use]
    pub fn children(&self, id: ProjectId) -> &[ProjectId] {
        self.children.get(id)
    }

    #[must_use]
    pub fn is_within(&self, id: ProjectId, ancestor: ProjectId) -> bool {
        iter::successors(Some(id), |&project| self.parent[project]).any(|project| project == ancestor)
    }

    #[must_use]
    pub fn display(&self, id: ProjectId) -> impl fmt::Display {
        fmt::from_fn(move |f| match id {
            Self::ROOT => write!(f, "root project '{}'", self.root_name),
            _ => write!(f, "project '{}'", self.path[id]),
        })
    }
}

#[derive(Debug)]
pub struct Layout {
    root_name: String,
    path: TiVec<ProjectId, Path>,
    dir: TiVec<ProjectId, PathBuf>,
}

impl Layout {
    pub(crate) fn new(root: &FsPath, root_name: String, include: impl Iterator<Item = Path>) -> Self {
        let path: TiVec<ProjectId, Path> = include
            .flat_map(|path| iter::successors(Some(path), Path::parent))
            .chain([Path::ROOT])
            .map(|path| (path.depth(), path))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|(_, path)| path)
            .collect();
        let dir = path.iter().map(|path| dir(root, path)).collect();
        Self { root_name, path, dir }
    }

    pub(crate) fn checked(mut self) -> Result<Self, LoadError> {
        if self
            .path
            .iter()
            .any(|path| path.depth() == 1 && path.name() == Some(config::BUILD_SRC))
        {
            return Err(LoadErrorKind::ReservedName.into());
        }
        if let Some(missing) = self.dir.iter().skip(1).position(|dir| !dir.is_dir()) {
            let missing = ProjectId::from(missing + 1);
            let (path, dir) = (self.path.swap_remove(missing), self.dir.swap_remove(missing));
            return Err(LoadErrorKind::MissingProjectDir { path, dir }.into());
        }
        Ok(self)
    }

    pub(crate) fn dirs(&self) -> &TiSlice<ProjectId, PathBuf> {
        &self.dir
    }

    pub(crate) fn named(&self) -> impl Iterator<Item = (&PathBuf, &str)> {
        self.dir.iter().zip(self.path.iter().map(|path| name(path, &self.root_name)))
    }

    pub(crate) fn into_root_name(self) -> String {
        self.root_name
    }

    pub(crate) fn into_projects(
        self,
        default_tasks: TiVec<ProjectId, Vec<String>>,
        rules: TiVec<ProjectId, Vec<&'static str>>,
        status: TiVec<ProjectId, &'static str>,
    ) -> Projects {
        let Self { root_name, path, dir } = self;
        debug_assert!(path.len() == dir.len() && path.len() == default_tasks.len());
        debug_assert_eq!(path.first(), Some(&Path::ROOT));
        let parent: TiVec<ProjectId, Option<ProjectId>> = path
            .iter()
            .map(|child| child.parent().and_then(|parent| find(&path, &parent)))
            .collect();
        let children = Rows::grouped(
            path.len(),
            parent
                .iter_enumerated()
                .filter_map(|(child, &parent)| Some((parent?, child))),
        );
        Projects {
            root_name,
            path,
            dir,
            parent,
            children,
            default_tasks: default_tasks.into_iter().collect(),
            rules: rules.into_iter().collect(),
            status,
        }
    }
}

fn name<'a>(path: &'a Path, root_name: &'a str) -> &'a str {
    path.name().unwrap_or(root_name)
}

fn dir(root: &FsPath, path: &Path) -> PathBuf {
    path.segments()
        .fold(root.to_path_buf(), |dir, segment| dir.join(segment))
}

fn find(paths: &TiSlice<ProjectId, Path>, path: &Path) -> Option<ProjectId> {
    paths
        .binary_search_by(|probe| (probe.depth(), probe).cmp(&(path.depth(), path)))
        .ok()
}
