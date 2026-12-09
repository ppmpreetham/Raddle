use std::{
    borrow::Cow,
    collections::{BTreeMap, btree_map::Entry},
    mem,
};

use enum_map::EnumMap;
use itertools::{Either, Itertools};
use strum::IntoEnumIterator;
use typed_index_collections::{TiSlice, TiVec};

use super::{
    Builtin, ConfigurationId, Configurations, Convention, FileSource, LoadError, LoadErrorKind, Path, Plugin,
    ProjectId, Projects, Properties, ReferenceError, Relation, TaskId, TaskSpec, Tasks,
    apply::{self, TaskFiles},
    config::{DEFAULT_VERSION, VERSION},
    dependency,
    error::Source,
    file::{self, Invalid, Reference, Relations, Resolve, TaskFile, UnknownProperty, Unresolved},
};

type Column<T> = TiVec<TaskId, T>;

#[derive(Clone, Copy)]
enum Draft {
    File,
    Builtin(Builtin),
    Rule(TaskId),
}

type Slot = (Draft, Option<TaskFile>);

pub struct Declared {
    project: Column<ProjectId>,
    path: Column<Path>,
    drafts: Column<Draft>,
    files: Vec<TaskFile>,
}

pub fn declare(
    projects: &Projects,
    tasks: TiVec<ProjectId, TaskFiles>,
    plugins: &TiSlice<ProjectId, Vec<Plugin>>,
) -> Result<Declared, LoadError> {
    let mut first = 0;
    let mut files = Vec::new();
    let (project, path, drafts) = tasks
        .into_iter_enumerated()
        .map(|(id, tasks)| {
            let declared = declare_project(projects, id, tasks, &plugins[id], first)?;
            first += declared.len();
            Ok::<_, LoadError>(declared.into_iter().map(move |(path, slot)| (id, path, slot)))
        })
        .flatten_ok()
        .process_results(|declared| {
            declared
                .map(|(id, path, (draft, file))| {
                    files.extend(file);
                    (id, path, draft)
                })
                .multiunzip()
        })?;
    Ok(Declared {
        project,
        path,
        drafts,
        files,
    })
}

impl Declared {
    pub fn task(&self, projects: &Projects, project: ProjectId, reference: &Reference) -> Result<TaskId, Unresolved> {
        located_reference(
            reference,
            task(projects, &self.project, &self.path, project, reference.get_ref()),
        )
    }

    pub fn finish(
        self,
        (projects, properties): (&Projects, &Properties),
        configurations: &Configurations,
        sources: &mut TiVec<ProjectId, Option<Source>>,
    ) -> Result<Tasks, LoadError> {
        let Self {
            project,
            path,
            drafts,
            files,
        } = self;
        let mut files = files.into_iter();
        let (spec, mut relations): (Column<_>, Column<Relations>) = drafts
            .into_iter_enumerated()
            .map(|(task, draft)| {
                let owner = project[task];
                let context = Context {
                    projects,
                    properties,
                    project: &project,
                    path: &path,
                    configurations,
                    owner,
                };
                let (spec, mut relations) = match draft {
                    Draft::Builtin(builtin) => {
                        let has_children = !projects.children(owner).is_empty();
                        let spec = TaskSpec::builtin_spec(builtin, projects.display(owner), has_children);
                        (spec, EnumMap::default())
                    }
                    Draft::Rule(target) => (TaskSpec::clean_rule(target), EnumMap::default()),
                    Draft::File => {
                        let file = files.next().expect("every file draft owns a task file");
                        file::split(file, &context).map_err(|invalid| {
                            let source = sources[owner].take().expect("task files come from a build file");
                            located(invalid, &path[task], source)
                        })?
                    }
                };
                relations[Relation::DependsOn].extend(wired(&spec, configurations));
                relations.values_mut().for_each(|related| {
                    related.sort_unstable();
                    related.dedup();
                });
                Ok::<_, LoadError>((spec, relations))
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
}

fn wired(spec: &TaskSpec, configurations: &Configurations) -> impl Iterator<Item = TaskId> {
    spec.inputs().chain(spec.sources()).flat_map(|source| match source {
        FileSource::Pattern(_) => Either::Left(None.into_iter()),
        FileSource::Outputs(task) => Either::Left(Some(*task).into_iter()),
        FileSource::Configuration(configuration) => {
            Either::Right(build_dependencies(configurations, *configuration).into_iter())
        }
    })
}

struct Context<'a> {
    projects: &'a Projects,
    properties: &'a Properties,
    project: &'a TiSlice<TaskId, ProjectId>,
    path: &'a TiSlice<TaskId, Path>,
    configurations: &'a Configurations,
    owner: ProjectId,
}

impl Resolve for Context<'_> {
    fn task(&self, reference: &Reference) -> Result<TaskId, Unresolved> {
        located_reference(
            reference,
            task(self.projects, self.project, self.path, self.owner, reference.get_ref()),
        )
    }

    fn archives_name(&self) -> &str {
        self.projects.name(self.owner)
    }

    fn archive_version(&self) -> Option<&str> {
        self.properties
            .get(self.owner, VERSION)
            .filter(|&version| version != DEFAULT_VERSION)
    }

    fn configuration(&self, reference: &Reference) -> Result<ConfigurationId, Unresolved> {
        let name = reference.get_ref();
        located_reference(
            reference,
            self.configurations
                .of(self.owner)
                .find(|&id| self.configurations.get(id).name() == name)
                .ok_or_else(|| ReferenceError::Configuration(name.to_owned())),
        )
    }
}

fn located_reference<T>(reference: &Reference, found: Result<T, ReferenceError>) -> Result<T, Unresolved> {
    found.map_err(|reason| Unresolved {
        reason,
        span: reference.span().into(),
    })
}

fn task(
    projects: &Projects,
    project: &TiSlice<TaskId, ProjectId>,
    path: &TiSlice<TaskId, Path>,
    from: ProjectId,
    text: &str,
) -> Result<TaskId, ReferenceError> {
    let parsed = Path::parse(text).ok_or(ReferenceError::Empty)?;
    let name = parsed.name().ok_or(ReferenceError::Root)?;
    let owner = match parsed.parent() {
        None => from,
        Some(parent) => {
            let parent = projects.path(from).absolute(parent);
            projects.find(&parent).ok_or(ReferenceError::Project(parent))?
        }
    };
    let (start, end): (usize, usize) = (
        project.partition_point(|&id| id < owner).into(),
        project.partition_point(|&id| id <= owner).into(),
    );
    path.raw[start..end]
        .binary_search_by(|path| path.name().unwrap_or_default().cmp(name))
        .map(|index| TaskId::from(start + index))
        .map_err(|_| ReferenceError::Task {
            name: name.to_owned(),
            project: projects.display(owner).to_string(),
        })
}

fn declare_project(
    projects: &Projects,
    project: ProjectId,
    tasks: TaskFiles,
    plugins: &[Plugin],
    first: usize,
) -> Result<Vec<(Path, Slot)>, LoadError> {
    let mut declared = tasks
        .into_iter()
        .map(|(name, task)| (Cow::Owned(name.into_string()), (Draft::File, Some(task))))
        .collect::<BTreeMap<_, Slot>>();
    Builtin::iter().try_for_each(|builtin| match declared.entry(Cow::Borrowed(builtin.name())) {
        Entry::Occupied(_) => Err(LoadError::from(LoadErrorKind::DuplicateTask(Cow::Borrowed(
            builtin.name(),
        )))),
        Entry::Vacant(slot) => {
            slot.insert((Draft::Builtin(builtin), None));
            Ok(())
        }
    })?;
    let declared = declared.into_iter().collect::<Vec<_>>();
    let rules = if plugins.iter().any(|plugin| plugin.applies(Convention::CleanRule)) {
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

fn rules(declared: &[(Cow<'static, str>, Slot)], first: usize) -> Vec<(Cow<'static, str>, Slot)> {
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
        .map(|(rule, target)| (Cow::Owned(rule), (Draft::Rule(TaskId::from(target)), None)))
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

fn build_dependencies(configurations: &Configurations, id: ConfigurationId) -> Vec<TaskId> {
    let mut seen = Vec::new();
    let mut pending = vec![id];
    let mut tasks = Vec::new();
    while let Some(next) = pending.pop() {
        if seen.contains(&next) {
            continue;
        }
        seen.push(next);
        configurations.dependencies(next).for_each(|dependency| {
            if let dependency::Declared::Project(target) = dependency {
                tasks.extend(configurations.artifacts(target));
                if configurations.get(target).is_transitive() {
                    pending.push(target);
                }
            }
        });
    }
    tasks
}
