use std::{
    borrow::Cow,
    collections::{BTreeMap, btree_map::Entry},
    mem,
};

use enum_map::EnumMap;
use itertools::Itertools;
use miette::SourceSpan;
use rustc_hash::FxHashMap;
use strum::IntoEnumIterator;
use typed_index_collections::TiVec;

use super::{
    Builtin, LoadError, LoadErrorKind, Path, ProjectId, Projects, Relation, TaskId, TaskSpec, Tasks,
    error::{ReferenceError, Source},
    file::{self, Reference, TaskFile, UnknownProperty},
    name::{Name, Task},
};

type Column<T> = TiVec<TaskId, T>;

type Declared = (ProjectId, Path, TaskSpec, EnumMap<Relation, Vec<Reference>>);

pub struct Document {
    pub source: Source,
    pub tasks: BTreeMap<Name<Task>, TaskFile>,
}

struct Unresolved {
    reason: ReferenceError,
    span: SourceSpan,
}

pub fn tasks(projects: &Projects, documents: TiVec<ProjectId, Option<Document>>) -> Result<Tasks, LoadError> {
    let mut sources = Vec::with_capacity(documents.len());
    let (project, path, spec, references): (Column<_>, Column<_>, Column<_>, Column<_>) = documents
        .into_iter_enumerated()
        .map(|(id, document)| {
            let tasks = document.map_or_default(|Document { source, tasks }| {
                sources.push((id, source));
                tasks
            });
            declare(projects, id, tasks)
        })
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
    let mut resolved: Column<EnumMap<Relation, Vec<TaskId>>> = project.iter().map(|_| EnumMap::default()).collect();
    sources.into_iter().try_for_each(|(id, src)| {
        let (start, end) = (
            project.partition_point(|&owner| owner < id),
            project.partition_point(|&owner| owner <= id),
        );
        resolved[start..end]
            .iter_mut()
            .zip(&references[start..end])
            .try_for_each(|(resolved, references)| {
                *resolved = EnumMap::try_from_fn(|relation| resolver.resolve_all(id, &references[relation]))?;
                Ok(())
            })
            .map_err(|Unresolved { reason, span }| LoadError::from(LoadErrorKind::Reference { reason, src, span }))
    })?;
    let relations = EnumMap::from_fn(|relation| {
        resolved
            .iter_mut()
            .map(|related| mem::take(&mut related[relation]))
            .collect()
    });
    Ok(Tasks::new(path, project, spec, relations))
}

fn declare(
    projects: &Projects,
    project: ProjectId,
    tasks: BTreeMap<Name<Task>, TaskFile>,
) -> Result<Vec<Declared>, LoadError> {
    let mut declared = tasks
        .into_iter()
        .map(|(name, task)| {
            let name = name.into_string();
            let split =
                file::split(task).map_err(|problem| misconfigured(projects.path(project).child(&name), problem))?;
            Ok((Cow::Owned(name), split))
        })
        .collect::<Result<BTreeMap<_, _>, LoadError>>()?;
    let display = projects.display(project).to_string();
    let has_children = !projects.children(project).is_empty();
    Builtin::iter().try_for_each(|builtin| match declared.entry(Cow::Borrowed(builtin.name())) {
        Entry::Occupied(_) => Err(LoadError::from(LoadErrorKind::DuplicateTask(builtin.name()))),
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

fn misconfigured(task: Path, problem: UnknownProperty) -> LoadError {
    let UnknownProperty { property, task_type } = problem;
    LoadErrorKind::UnknownProperty {
        task,
        property,
        task_type,
    }
    .into()
}

struct Resolver<'a> {
    projects: &'a Projects,
    index: FxHashMap<(ProjectId, &'a str), TaskId>,
}

impl Resolver<'_> {
    fn resolve_all(&self, project: ProjectId, references: &[Reference]) -> Result<Vec<TaskId>, Unresolved> {
        let mut ids = references
            .iter()
            .map(|reference| {
                self.resolve(project, reference.get_ref()).map_err(|reason| Unresolved {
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
