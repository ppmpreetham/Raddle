use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, btree_map::Entry},
    mem,
};

use enum_map::EnumMap;
use itertools::Itertools;
use miette::SourceSpan;
use strum::IntoEnumIterator;
use typed_index_collections::TiVec;

use super::{
    Builtin, Path, ProjectId, Projects, Relation, TaskId, TaskSpec, Tasks,
    error::ReferenceError,
    file::{self, Reference, TaskFile},
    name::{Name, Task},
};

type Column<T> = TiVec<TaskId, T>;

type Declared = (ProjectId, Path, TaskSpec, EnumMap<Relation, Vec<Reference>>);

#[derive(Debug)]
pub enum Unresolved {
    Duplicate(&'static str),
    Reference {
        project: ProjectId,
        reason: ReferenceError,
        span: SourceSpan,
    },
}

pub fn tasks(
    projects: &Projects,
    files: impl Iterator<Item = (ProjectId, BTreeMap<Name<Task>, TaskFile>)>,
) -> Result<Tasks, Unresolved> {
    let (project, path, spec, references): (Column<_>, Column<_>, Column<_>, Column<_>) = files
        .map(|(project, tasks)| declare(projects, project, tasks))
        .flatten_ok()
        .process_results(|declared| declared.multiunzip())?;
    let resolver = Resolver {
        projects,
        index: project
            .iter()
            .copied()
            .zip(path.iter().map(|path| path.name().unwrap_or_default()))
            .zip(project.keys())
            .collect(),
    };
    let mut resolved = references
        .iter()
        .zip(&project)
        .map(|(references, &project)| {
            EnumMap::try_from_fn(|relation| resolver.resolve_all(project, &references[relation]))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let relations = EnumMap::from_fn(|relation| {
        resolved
            .iter_mut()
            .map(|related: &mut EnumMap<Relation, Vec<TaskId>>| mem::take(&mut related[relation]))
            .collect()
    });
    Ok(Tasks::new(path, project, spec, relations))
}

fn declare(
    projects: &Projects,
    project: ProjectId,
    tasks: BTreeMap<Name<Task>, TaskFile>,
) -> Result<Vec<Declared>, Unresolved> {
    let mut declared = tasks
        .into_iter()
        .map(|(name, task)| (Cow::Owned(name.into_string()), file::split(task)))
        .collect::<BTreeMap<_, _>>();
    let display = projects.display(project).to_string();
    let has_children = !projects.children(project).is_empty();
    Builtin::iter().try_for_each(|builtin| match declared.entry(Cow::Borrowed(builtin.name())) {
        Entry::Occupied(_) => Err(Unresolved::Duplicate(builtin.name())),
        Entry::Vacant(slot) => {
            slot.insert((
                TaskSpec::builtin_spec(builtin, &display, has_children),
                EnumMap::default(),
            ));
            Ok(())
        }
    })?;
    Ok(declared
        .into_iter()
        .map(|(name, (spec, references))| (project, projects.path(project).child(&name), spec, references))
        .collect())
}

struct Resolver<'a> {
    projects: &'a Projects,
    index: HashMap<(ProjectId, &'a str), TaskId>,
}

impl Resolver<'_> {
    fn resolve_all(&self, project: ProjectId, references: &[Reference]) -> Result<Vec<TaskId>, Unresolved> {
        let mut ids = references
            .iter()
            .map(|reference| {
                self.resolve(project, reference.get_ref())
                    .map_err(|reason| Unresolved::Reference {
                        project,
                        reason,
                        span: reference.span().into(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    }

    fn resolve(&self, project: ProjectId, text: &str) -> Result<TaskId, ReferenceError> {
        let path = Path::parse(text).ok_or(ReferenceError::Empty)?;
        let name = path.name().ok_or(ReferenceError::Root)?;
        let owner = match path.parent() {
            None => project,
            Some(parent) => {
                let parent = self.projects.path(project).absolute(parent);
                self.projects.find(&parent).ok_or(ReferenceError::Project(parent))?
            }
        };
        self.index
            .get(&(owner, name))
            .copied()
            .ok_or_else(|| ReferenceError::Task {
                name: name.to_owned(),
                project: self.projects.display(owner).to_string(),
            })
    }
}
