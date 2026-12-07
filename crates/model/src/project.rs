use std::{
    collections::BTreeSet,
    fmt, iter,
    path::{Path as FsPath, PathBuf},
};

use raddle_rows::Rows;
use typed_index_collections::{TiSlice, TiVec};

mod project_property;
mod properties;

pub use project_property::{project_properties, project_property};
pub use properties::{Properties, Property, StartParameter, Writes};

use super::{Build, LoadError, LoadErrorKind, Path, ProjectId, config};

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

    pub(crate) fn new(
        root_name: String,
        path: TiVec<ProjectId, Path>,
        dir: TiVec<ProjectId, PathBuf>,
        default_tasks: TiVec<ProjectId, Vec<String>>,
        rules: TiVec<ProjectId, Vec<&'static str>>,
        status: TiVec<ProjectId, &'static str>,
    ) -> Self {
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
        Self {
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

    pub fn ids(&self) -> impl ExactSizeIterator<Item = ProjectId> {
        self.path.keys()
    }

    #[must_use]
    pub fn path(&self, id: ProjectId) -> &Path {
        &self.path[id]
    }

    #[must_use]
    pub fn name(&self, id: ProjectId) -> &str {
        self.path[id].name().unwrap_or(&self.root_name)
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

pub fn ordered(paths: impl Iterator<Item = Path>) -> TiVec<ProjectId, Path> {
    paths
        .flat_map(|path| iter::successors(Some(path), Path::parent))
        .chain([Path::ROOT])
        .map(|path| (path.depth(), path))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(_, path)| path)
        .collect()
}

pub fn dir(root: &FsPath, path: &Path) -> PathBuf {
    path.segments()
        .fold(root.to_path_buf(), |dir, segment| dir.join(segment))
}

fn find(paths: &TiSlice<ProjectId, Path>, path: &Path) -> Option<ProjectId> {
    paths
        .binary_search_by(|probe| (probe.depth(), probe).cmp(&(path.depth(), path)))
        .ok()
}
