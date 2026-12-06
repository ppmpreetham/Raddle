use std::borrow::Cow;

use strum::EnumIter;

use super::option::TaskOption;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter)]
pub enum Builtin {
    Dependencies,
    Help,
    Projects,
    Properties,
    Tasks,
}

impl Builtin {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dependencies => "dependencies",
            Self::Help => "help",
            Self::Projects => "projects",
            Self::Properties => "properties",
            Self::Tasks => "tasks",
        }
    }

    #[must_use]
    pub const fn options(self) -> &'static [TaskOption] {
        match self {
            Self::Dependencies => &[TaskOption::Configuration, TaskOption::Rerun],
            Self::Help => &[TaskOption::Task, TaskOption::Rerun],
            Self::Projects => &[TaskOption::Rerun],
            Self::Properties => &[TaskOption::Property, TaskOption::Rerun],
            Self::Tasks => &[TaskOption::All, TaskOption::Rerun],
        }
    }

    #[must_use]
    pub const fn type_name(self) -> (&'static str, &'static str) {
        match self {
            Self::Dependencies => ("DependencyReportTask", "raddle.DependencyReportTask"),
            Self::Help => ("Help", "raddle.Help"),
            Self::Projects => ("ProjectReportTask", "raddle.ProjectReportTask"),
            Self::Properties => ("PropertyReportTask", "raddle.PropertyReportTask"),
            Self::Tasks => ("TaskReportTask", "raddle.TaskReportTask"),
        }
    }

    #[must_use]
    pub fn description(self, project: &str, has_children: bool) -> Cow<'static, str> {
        match (self, has_children) {
            (Self::Dependencies, _) => Cow::Owned(format!("Displays all dependencies declared in {project}.")),
            (Self::Help, _) => Cow::Borrowed("Displays a help message."),
            (Self::Projects, _) => Cow::Owned(format!("Displays the sub-projects of {project}.")),
            (Self::Properties, _) => Cow::Owned(format!("Displays the properties of {project}.")),
            (Self::Tasks, false) => Cow::Owned(format!("Displays the tasks runnable from {project}.")),
            (Self::Tasks, true) => Cow::Owned(format!(
                "Displays the tasks runnable from {project} (some of the displayed tasks may belong to subprojects)."
            )),
        }
    }
}
