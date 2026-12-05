use std::{
    borrow::Cow,
    collections::{BTreeMap, btree_map::Entry},
    mem,
};

use enum_map::EnumMap;
use itertools::Itertools;
use rustc_hash::FxHashMap;
use strum::IntoEnumIterator;
use typed_index_collections::TiVec;

use super::{
    Builtin, LoadError, LoadErrorKind, Path, ProjectId, Projects, ReferenceError, TaskId, TaskSpec, Tasks,
    apply::{self, TaskFiles},
    error::Source,
    file::{self, Invalid, Reference, Relations, TaskFile, UnknownProperty, Unresolved},
};

type Column<T> = TiVec<TaskId, T>;

pub struct Document {
    pub source: Source,
    pub tasks: TaskFiles,
}

enum Draft {
    File(TaskFile),
    Ready(TaskSpec),
}

pub fn tasks(projects: &Projects, documents: TiVec<ProjectId, Option<Document>>) -> Result<Tasks, LoadError> {
    let mut sources: TiVec<ProjectId, Option<Source>> = TiVec::with_capacity(documents.len());
    let mut first = 0;
    let (project, path, drafts): (Column<_>, Column<_>, Column<_>) = documents
        .into_iter_enumerated()
        .map(|(id, document)| {
            let (source, tasks) = document.map_or_default(|Document { source, tasks }| (Some(source), tasks));
            sources.push(source);
            let declared = declare(projects, id, tasks, first)?;
            first += declared.len();
            Ok::<_, LoadError>(declared.into_iter().map(move |(path, draft)| (id, path, draft)))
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
    let (spec, mut relations): (Column<_>, Column<Relations>) = drafts
        .into_iter_enumerated()
        .map(|(task, draft)| {
            let owner = project[task];
            match draft {
                Draft::Ready(spec) => Ok((spec, EnumMap::default())),
                Draft::File(file) => {
                    file::split(file, |reference| resolver.resolve(owner, reference)).map_err(|invalid| {
                        let source = sources[owner].take().expect("task files come from a build file");
                        located(invalid, &path[task], source)
                    })
                }
            }
        })
        .process_results(|specs| specs.unzip())?;
    let relations = EnumMap::from_fn(|relation| {
        relations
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
) -> Result<Vec<(Path, Draft)>, LoadError> {
    let mut declared = apply::apply(projects.plugins(project), tasks)
        .map_err(|name| LoadError::from(LoadErrorKind::DuplicateTask(Cow::Owned(name.into_string()))))?
        .into_iter()
        .map(|(name, task)| (Cow::Owned(name.into_string()), Draft::File(task)))
        .collect::<BTreeMap<_, _>>();
    let display = projects.display(project).to_string();
    let has_children = !projects.children(project).is_empty();
    Builtin::iter().try_for_each(|builtin| match declared.entry(Cow::Borrowed(builtin.name())) {
        Entry::Occupied(_) => Err(LoadError::from(LoadErrorKind::DuplicateTask(Cow::Borrowed(
            builtin.name(),
        )))),
        Entry::Vacant(slot) => {
            slot.insert(Draft::Ready(TaskSpec::builtin_spec(builtin, &display, has_children)));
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
        .map(|(name, draft)| (projects.path(project).child(&name), draft))
        .collect())
}

fn rules(declared: &[(Cow<'static, str>, Draft)], first: usize) -> Vec<(Cow<'static, str>, Draft)> {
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
                Draft::Ready(TaskSpec::clean_rule(TaskId::from(target))),
            )
        })
        .collect()
}

fn located(invalid: Invalid, task: &Path, src: Source) -> LoadError {
    match invalid {
        Invalid::Property(UnknownProperty { property, task_type }) => LoadErrorKind::UnknownProperty {
            task: task.to_owned(),
            property,
            task_type,
        },
        Invalid::Reference(Unresolved { reason, span }) => LoadErrorKind::Reference { reason, src, span },
    }
    .into()
}

struct Resolver<'a> {
    projects: &'a Projects,
    index: FxHashMap<(ProjectId, &'a str), TaskId>,
}

impl Resolver<'_> {
    fn resolve(&self, project: ProjectId, reference: &Reference) -> Result<TaskId, Unresolved> {
        self.task(project, reference.get_ref()).map_err(|reason| Unresolved {
            reason,
            span: reference.span().into(),
        })
    }

    fn task(&self, project: ProjectId, text: &str) -> Result<TaskId, ReferenceError> {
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
