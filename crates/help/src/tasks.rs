use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fmt::{self, Write},
};

use raddle_model::{Build, ProjectId, SEPARATOR, compare_ignoring_case, compare_names, compare_paths};
use raddle_text::{capitalized, heading, subheading};

use super::config::{COMMAND, OTHER_GROUP, UNGROUPED};

#[derive(Debug, Clone, Copy)]
struct GroupKey<'a>(&'a str);

impl GroupKey<'_> {
    fn rank(self) -> u8 {
        match self.0 {
            UNGROUPED => 2,
            OTHER_GROUP => 1,
            _ => 0,
        }
    }
}

impl Ord for GroupKey<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank()
            .cmp(&other.rank())
            .then_with(|| compare_ignoring_case(self.0, other.0))
    }
}

impl PartialEq for GroupKey<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for GroupKey<'_> {}

impl PartialOrd for GroupKey<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Listed<'a> {
    name: &'a str,
    parent: Option<&'a str>,
}

impl Ord for Listed<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_names(self.name, other.name).then_with(|| match (self.parent, other.parent) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(left), Some(right)) => compare_paths(left, right),
        })
    }
}

impl PartialOrd for Listed<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

type Groups<'a> = BTreeMap<GroupKey<'a>, BTreeMap<Listed<'a>, Option<&'a str>>>;

pub fn report(out: &mut impl Write, build: &Build, project: ProjectId, all: bool) -> fmt::Result {
    let projects = build.projects();
    let defaults = projects.default_tasks(project);
    let groups = groups(build, project, all);
    write!(
        out,
        "{}",
        heading(format_args!("Tasks runnable from {}", projects.display(project)))
    )?;
    if !defaults.is_empty() {
        writeln!(out, "Default tasks: {}", defaults.join(", "))?;
    }
    groups.iter().enumerate().try_for_each(|(index, (group, tasks))| {
        if index > 0 || !defaults.is_empty() {
            out.write_char('\n')?;
        }
        match group.0 {
            UNGROUPED => write!(out, "{}", subheading("Tasks"))?,
            name => write!(out, "{}", subheading(format_args!("{} tasks", capitalized(name))))?,
        }
        tasks.iter().try_for_each(|(listed, description)| {
            if let Some(parent) = listed.parent {
                write!(out, "{parent}{SEPARATOR}")?;
            }
            out.write_str(listed.name)?;
            description.map_or(Ok(()), |description| write!(out, " - {description}"))?;
            out.write_char('\n')
        })
    })?;
    if groups.is_empty() {
        out.write_str("No tasks\n")?;
    }
    let mut rules = projects
        .plugins(project)
        .iter()
        .flat_map(|plugin| plugin.rules())
        .peekable();
    if rules.peek().is_some() {
        write!(out, "\n{}", subheading("Rules"))?;
    }
    rules.try_for_each(|rule| writeln!(out, "{rule}"))?;
    if all {
        return Ok(());
    }
    write!(
        out,
        "\nTo see all tasks and more detail, run {COMMAND} tasks --all\n\n\
         To see more detail about a task, run {COMMAND} help --task <task>\n"
    )
}

fn groups(build: &Build, project: ProjectId, all: bool) -> Groups<'_> {
    let (projects, tasks) = (build.projects(), build.tasks());
    let base = projects.path(project);
    let mut groups = Groups::new();
    tasks
        .ids()
        .filter(|&task| projects.is_within(tasks.project(task), project) && !tasks.spec(task).is_rule())
        .map(|task| (task, tasks.spec(task).group().unwrap_or(UNGROUPED)))
        .filter(|&(_, group)| all || group != UNGROUPED)
        .for_each(|(task, group)| {
            let parent = all
                .then(|| build.tasks().path(task).relative_to(base).rsplit_once(SEPARATOR))
                .flatten()
                .map(|(parent, _)| parent);
            let listed = Listed {
                name: tasks.path(task).name().unwrap_or_default(),
                parent,
            };
            groups
                .entry(GroupKey(group))
                .or_default()
                .entry(listed)
                .or_insert_with(|| tasks.spec(task).description());
        });
    if let Some(ungrouped) = groups.remove(&GroupKey(UNGROUPED)) {
        let fallback = if groups.is_empty() { UNGROUPED } else { OTHER_GROUP };
        let target = groups
            .keys()
            .copied()
            .find(|group| compare_ignoring_case(group.0, OTHER_GROUP).is_eq())
            .unwrap_or(GroupKey(fallback));
        let merged = groups.entry(target).or_default();
        ungrouped.into_iter().for_each(|(listed, description)| {
            merged.entry(listed).or_insert(description);
        });
    }
    groups
}
