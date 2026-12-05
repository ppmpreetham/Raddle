use std::fmt::{self, Write};

use raddle_model::{Build, TaskId, TaskSpec};
use raddle_plan::TaskHelp;
use smallvec::SmallVec;

const INDENT: &str = "     ";
const TYPE_SEPARATOR: &str = "----------------------";

pub fn help(out: &mut impl Write, build: &Build, help: &TaskHelp) -> fmt::Result {
    let tasks = build.tasks();
    let full_type = |task: &TaskId| tasks.spec(*task).type_name().1;
    let mut sorted = help.tasks().iter().copied().collect::<SmallVec<[TaskId; 8]>>();
    sorted.sort_by_key(full_type);
    let multiple = sorted
        .chunk_by(|left, right| full_type(left) == full_type(right))
        .nth(1)
        .is_some();
    writeln!(out, "Detailed task information for {}", help.path())?;
    sorted
        .chunk_by(|left, right| full_type(left) == full_type(right))
        .try_for_each(|group| {
            let plural = if group.len() > 1 { "s" } else { "" };
            write!(out, "\n{INDENT}Path{plural}\n")?;
            group
                .iter()
                .try_for_each(|&task| writeln!(out, "{INDENT}{}", build.tasks().path(task)))?;
            group.first().map_or(Ok(()), |&task| {
                let (short, full) = tasks.spec(task).type_name();
                write!(out, "\n{INDENT}Type\n{INDENT}{short} ({full})\n")?;
                options(out, tasks.spec(task))
            })?;
            attribute(out, build, group, "Description", TaskSpec::description)?;
            attribute(out, build, group, "Group", TaskSpec::group)?;
            if multiple {
                write!(out, "\n{TYPE_SEPARATOR}\n")
            } else {
                Ok(())
            }
        })
}

fn options(out: &mut impl Write, spec: &TaskSpec) -> fmt::Result {
    let options = spec.options();
    if !options.is_empty() {
        out.write_str("\nOptions\n")?;
    }
    options.iter().enumerate().try_for_each(|(index, option)| {
        let gap = if index > 0 { "\n" } else { "" };
        writeln!(out, "{gap}{INDENT}--{}{INDENT}{}", option.name(), option.description())
    })
}

fn attribute(
    out: &mut impl Write,
    build: &Build,
    group: &[TaskId],
    header: &str,
    value: impl Fn(&TaskSpec) -> Option<&str>,
) -> fmt::Result {
    let tasks = build.tasks();
    let shown = |task: TaskId| value(tasks.spec(task)).unwrap_or("-");
    let mut values = group.iter().map(|&task| value(tasks.spec(task)));
    let first = values.next();
    if values.all(|value| Some(value) == first) {
        return group.first().map_or(Ok(()), |&task| {
            write!(out, "\n{INDENT}{header}\n{INDENT}{}\n", shown(task))
        });
    }
    write!(out, "\n{INDENT}{header}s\n")?;
    group
        .iter()
        .try_for_each(|&task| writeln!(out, "{INDENT}({}) {}", build.tasks().path(task), shown(task)))
}
