use fixedbitset::FixedBitSet;
use itertools::Itertools;
use raddle_model::{Build, OptionError, Path, ProjectId, Projects, SEPARATOR, TaskId};

use super::{
    config::{CONFIGURATION, CONFIGURATIONS},
    error::{PlanError, Purpose},
    graph::implies_subprojects,
    matcher::{Mismatch, NameMatcher},
};

#[derive(Debug, Clone, Copy)]
pub struct Request<'r> {
    text: &'r str,
    purpose: Purpose,
}

impl<'r> Request<'r> {
    pub const fn new(text: &'r str, purpose: Purpose) -> Self {
        Self { text, purpose }
    }

    fn cannot_locate(self, detail: &str) -> PlanError {
        PlanError::Selection(format!(
            "Cannot locate {} that match '{}' as {detail}",
            self.purpose, self.text
        ))
    }
}

pub struct Selector<'a> {
    build: &'a Build,
    current: ProjectId,
}

impl<'a> Selector<'a> {
    pub const fn new(build: &'a Build, current: ProjectId) -> Self {
        Self { build, current }
    }

    pub fn configuration(&self, project: ProjectId, name: &str) -> Result<(), OptionError> {
        let configurations = self.build.configurations();
        let candidates = configurations.of(project).map(|id| (configurations.get(id).name(), id));
        match NameMatcher::new(name).map(|matcher| matcher.find(candidates)) {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(mismatch)) => Err(OptionError::Invalid(mismatch.describe(
                CONFIGURATION,
                name,
                CONFIGURATIONS,
            ))),
            Err(error) => Err(OptionError::Invalid(error.to_string())),
        }
    }

    pub fn select(&self, request: Request) -> Result<Vec<TaskId>, PlanError> {
        let path = parse(request)?;
        let name = path.name().unwrap_or_default();
        let Some(parent) = path.parent() else {
            return self.tasks(Scope::Subprojects(self.current), name, request);
        };
        let start = if path.is_absolute() {
            Projects::ROOT
        } else {
            self.current
        };
        let project = parent
            .segments()
            .try_fold(start, |project, segment| self.child(project, segment, request))?;
        self.tasks(Scope::Project(project), name, request)
    }

    fn child(&self, project: ProjectId, name: &str, request: Request) -> Result<ProjectId, PlanError> {
        let projects = self.build.projects();
        let children = || {
            projects
                .children(project)
                .iter()
                .map(|&child| (projects.path(child).name().unwrap_or_default(), child))
        };
        if let Some((_, child)) = children().find(|(child, _)| *child == name) {
            return Ok(child);
        }
        matcher(name)?.find(children()).map_err(|mismatch| {
            request.cannot_locate(&mismatch.describe("project", name, &projects.display(project).to_string()))
        })
    }

    fn tasks(&self, scope: Scope, name: &str, request: Request) -> Result<Vec<TaskId>, PlanError> {
        let tasks = self.build.tasks();
        let in_scope = || {
            tasks
                .ids()
                .filter(|&task| scope.contains(self.build.projects(), tasks.project(task)))
        };
        let named = |name: &str| {
            let owner = scope.project();
            let implied = in_scope()
                .find(|&task| tasks.path(task).name() == Some(name) && tasks.project(task) == owner)
                .filter(|&task| implies_subprojects(tasks.spec(task)));
            implied.map_or_else(
                || {
                    in_scope()
                        .filter(|&task| tasks.path(task).name() == Some(name))
                        .collect()
                },
                |task| vec![task],
            )
        };
        let exact = named(name);
        if !exact.is_empty() {
            return Ok(exact);
        }
        matcher(name)?
            .find(
                in_scope()
                    .filter(|&task| !tasks.spec(task).is_rule())
                    .filter_map(|task| tasks.path(task).name())
                    .map(|task| (task, task)),
            )
            .map(named)
            .map_err(|mismatch| self.task_mismatch(&mismatch, scope, name, request))
    }

    fn task_mismatch(&self, mismatch: &Mismatch, scope: Scope, name: &str, request: Request) -> PlanError {
        let projects = self.build.projects();
        let container = match scope {
            Scope::Subprojects(project) if !projects.children(project).is_empty() => {
                format!("{} and its subprojects", projects.display(project))
            }
            Scope::Subprojects(project) | Scope::Project(project) => projects.display(project).to_string(),
        };
        if request.text == name {
            PlanError::Selection(mismatch.describe("Task", name, &container))
        } else {
            request.cannot_locate(&mismatch.describe("task", name, &container))
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Scope {
    Project(ProjectId),
    Subprojects(ProjectId),
}

impl Scope {
    const fn project(self) -> ProjectId {
        match self {
            Self::Project(project) | Self::Subprojects(project) => project,
        }
    }

    fn contains(self, projects: &Projects, project: ProjectId) -> bool {
        match self {
            Self::Project(owner) => project == owner,
            Self::Subprojects(ancestor) => projects.is_within(project, ancestor),
        }
    }
}

fn matcher(name: &str) -> Result<NameMatcher<'_>, PlanError> {
    NameMatcher::new(name).map_err(|_| PlanError::Pattern(name.to_owned()))
}

fn parse(request: Request) -> Result<Path, PlanError> {
    let Request { text, purpose } = request;
    let is_blank = |text: &str| text.trim().is_empty();
    let mut segments = text.split(SEPARATOR);
    let first = segments.next().unwrap_or_default();
    if is_blank(text) {
        Err(PlanError::EmptyPath { purpose })
    } else if text.chars().all(|c| c == SEPARATOR || c.is_whitespace()) {
        Err(PlanError::MissingTaskName {
            purpose,
            request: text.to_owned(),
        })
    } else if (!first.is_empty() && is_blank(first)) || segments.any(is_blank) {
        let separator = SEPARATOR.to_string();
        let absolute = if text.trim_start().starts_with(SEPARATOR) {
            separator.as_str()
        } else {
            ""
        };
        let normalized = text
            .split(SEPARATOR)
            .filter(|segment| !is_blank(segment))
            .join(&separator);
        Err(PlanError::EmptySegment {
            purpose,
            request: text.to_owned(),
            normalized: format!("{absolute}{normalized}"),
        })
    } else {
        Path::parse(text).ok_or(PlanError::EmptyPath { purpose })
    }
}

pub fn select_all<'r>(
    selector: &Selector,
    requests: impl IntoIterator<Item = &'r str>,
    purpose: Purpose,
) -> Result<FixedBitSet, PlanError> {
    requests.into_iter().try_fold(FixedBitSet::new(), |mut selected, text| {
        selector
            .select(Request::new(text, purpose))?
            .into_iter()
            .for_each(|task| {
                selected.grow(usize::from(task) + 1);
                selected.insert(task.into());
            });
        Ok(selected)
    })
}
