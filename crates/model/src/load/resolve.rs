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
    apply::{self, TaskFiles},
    error::{ReferenceError, Source},
    file::{self, Reference, UnknownProperty},
};

type Column<T> = TiVec<TaskId, T>;

type Split = (TaskSpec, EnumMap<Relation, Vec<Reference>>);

type Declared = (ProjectId, Path, TaskSpec, EnumMap<Relation, Vec<Reference>>);

pub struct Document {
    pub source: Source,
    pub tasks: TaskFiles,
}

struct Unresolved {
    reason: ReferenceError,
    span: SourceSpan,
}

pub fn tasks(projects: &Projects, documents: TiVec<ProjectId, Option<Document>>) -> Result<Tasks, LoadError> {
    let mut sources = Vec::with_capacity(documents.len());
    let mut first = 0;
    let (project, path, spec, references): (Column<_>, Column<_>, Column<_>, Column<_>) = documents
        .into_iter_enumerated()
        .map(|(id, document)| {
            let tasks = document.map_or_default(|Document { source, tasks }| {
                sources.push((id, source));
                tasks
            });
            let declared = declare(projects, id, tasks, first)?;
            first += declared.len();
            Ok::<_, LoadError>(declared)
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
    tasks: TaskFiles,
    first: usize,
) -> Result<Vec<Declared>, LoadError> {
    let tasks = apply::apply(projects.plugins(project), tasks)
        .map_err(|name| LoadError::from(LoadErrorKind::DuplicateTask(Cow::Owned(name.into_string()))))?;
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
        Entry::Occupied(_) => Err(LoadError::from(LoadErrorKind::DuplicateTask(Cow::Borrowed(
            builtin.name(),
        )))),
        Entry::Vacant(slot) => {
            slot.insert((
                TaskSpec::builtin_spec(builtin, &display, has_children),
                EnumMap::default(),
            ));
            Ok(())
        }
    })?;
    let declared = declared.into_iter().collect::<Vec<_>>();
    let rules = if projects.plugins(project).iter().any(|plugin| plugin.has_clean_rule()) {
        rules(&declared, first)
    } else {
        Vec::new()
    };
    Ok(declared
        .into_iter()
        .merge_by(rules, |(task, _), (rule, _)| task < rule)
        .map(|(name, (spec, references))| (project, projects.path(project).child(&name), spec, references))
        .collect())
}

fn rules(declared: &[(Cow<'static, str>, Split)], first: usize) -> Vec<(Cow<'static, str>, Split)> {
    let mut rules = declared
        .iter()
        .enumerate()
        .filter_map(|(target, (name, _))| {
            let rule = apply::clean_rule(name)?;
            declared
                .binary_search_by(|(name, _)| name.as_ref().cmp(&rule))
                .is_err()
                .then_some((rule, target))
        })
        .collect::<Vec<_>>();
    rules.sort_unstable();
    (0..rules.len()).for_each(|index| {
        let target = rules[index].1;
        let shift = rules.partition_point(|(rule, _)| rule.as_str() < declared[target].0.as_ref());
        rules[index].1 = first + target + shift;
    });
    rules
        .into_iter()
        .map(|(rule, target)| {
            (
                Cow::Owned(rule),
                (TaskSpec::clean_rule(TaskId::from(target)), EnumMap::default()),
            )
        })
        .collect()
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
