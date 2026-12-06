use std::fmt::{self, Write};

use raddle_deps::{Arena, EdgeId, ROOT};
use raddle_model::{Build, ConfigurationId, ProjectId};
use raddle_plan::NameMatcher;
use raddle_text::{capitalized, forest, heading};

use super::config::{CONFIGURATION, CONFIGURATIONS, REPEATED_LEGEND, UNRESOLVABLE_LEGEND};

#[derive(Default)]
struct Legend {
    repeated: bool,
    unresolvable: bool,
}

pub fn report(out: &mut impl Write, build: &Build, project: ProjectId, configuration: Option<&str>) -> fmt::Result {
    let configurations = build.configurations();
    write!(out, "{}", heading(capitalized(build.projects().display(project))))?;
    let selected = match configuration {
        None => configurations.of(project).collect::<Vec<_>>(),
        Some(name) => {
            let candidates = configurations.of(project).map(|id| (configurations.get(id).name(), id));
            match NameMatcher::new(name).map(|matcher| matcher.find(candidates)) {
                Ok(Ok(id)) => vec![id],
                Ok(Err(mismatch)) => {
                    return writeln!(out, "{}", mismatch.describe(CONFIGURATION, name, CONFIGURATIONS));
                }
                Err(error) => return writeln!(out, "{error}"),
            }
        }
    };
    if selected.is_empty() {
        return writeln!(out, "No configurations");
    }
    let mut legend = Legend::default();
    selected.iter().enumerate().try_for_each(|(index, &id)| {
        if index > 0 {
            out.write_char('\n')?;
        }
        section(out, build, id, &mut legend)
    })?;
    if legend.repeated {
        writeln!(out, "\n{REPEATED_LEGEND}")?;
    }
    if legend.unresolvable {
        writeln!(out, "\n{UNRESOLVABLE_LEGEND}")?;
    }
    Ok(())
}

fn section(out: &mut impl Write, build: &Build, id: ConfigurationId, legend: &mut Legend) -> fmt::Result {
    let configuration = build.configurations().get(id);
    out.write_str(configuration.name())?;
    if let Some(description) = configuration
        .description()
        .filter(|description| !description.is_empty())
    {
        write!(out, " - {description}")?;
    }
    if !configuration.is_resolvable() {
        writeln!(out, " (n)")?;
        let declared = raddle_deps::declared(build, id).collect::<Vec<_>>();
        if declared.is_empty() {
            return writeln!(out, "No dependencies");
        }
        legend.unresolvable = true;
        let (tree, _) = forest(
            0..declared.len(),
            [],
            |_| None::<usize>,
            |_| 0..0,
            |out, index, _| write!(out, "{} (n)", declared[index]),
        );
        return out.write_str(&tree);
    }
    out.write_char('\n')?;
    let arena = Arena::new();
    let resolution = raddle_deps::resolve(build, &arena, id);
    let root = resolution.edges(ROOT);
    if root.is_empty() {
        return writeln!(out, "No dependencies");
    }
    let (tree, repeated) = forest(
        root.iter().copied(),
        [ROOT],
        |edge: EdgeId| resolution.target(edge),
        |edge| {
            resolution
                .target(edge)
                .map_or(&[][..], |node| resolution.edges(node))
                .iter()
                .copied()
        },
        |out, edge, repeated| {
            write!(out, "{}", resolution.label(edge))?;
            match resolution.target(edge) {
                None => out.write_str(" FAILED"),
                Some(node) if repeated && !resolution.edges(node).is_empty() => out.write_str(" (*)"),
                Some(_) => Ok(()),
            }
        },
    );
    legend.repeated |= repeated;
    out.write_str(&tree)
}
