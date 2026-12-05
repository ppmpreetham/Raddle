use std::{
    collections::BTreeSet,
    fmt, iter,
    path::{MAIN_SEPARATOR, Path as FsPath, PathBuf},
};

use derive_more::{From, Into};
use raddle_rows::Rows;
use typed_index_collections::{TiSlice, TiVec};

use super::{
    Path,
    config::{BUILD_FILE, GROUP_SEPARATOR},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into)]
pub struct ProjectId(usize);

#[derive(Debug)]
pub struct Projects {
    root_name: String,
    path: TiVec<ProjectId, Path>,
    dir: TiVec<ProjectId, PathBuf>,
    parent: TiVec<ProjectId, Option<ProjectId>>,
    children: Rows<ProjectId, ProjectId>,
    default_tasks: Rows<ProjectId, String>,
}

impl Projects {
    pub const ROOT: ProjectId = ProjectId(0);

    pub(crate) fn new(
        root_name: String,
        path: TiVec<ProjectId, Path>,
        dir: TiVec<ProjectId, PathBuf>,
        default_tasks: TiVec<ProjectId, Vec<String>>,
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
    pub fn parent(&self, id: ProjectId) -> Option<ProjectId> {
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

    pub fn within(&self, id: ProjectId) -> impl Iterator<Item = ProjectId> {
        self.ids().filter(move |&project| self.is_within(project, id))
    }

    #[must_use]
    pub fn build_file(&self, id: ProjectId) -> impl fmt::Display {
        fmt::from_fn(move |f| write!(f, "{}{MAIN_SEPARATOR}{BUILD_FILE}", self.dir[id].display()))
    }

    #[must_use]
    pub fn default_group(&self, id: ProjectId) -> impl fmt::Display {
        fmt::from_fn(move |f| {
            let Some(parent) = self.parent[id] else {
                return Ok(());
            };
            f.write_str(&self.root_name)?;
            self.path[parent]
                .segments()
                .try_for_each(|segment| write!(f, "{GROUP_SEPARATOR}{segment}"))
        })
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
