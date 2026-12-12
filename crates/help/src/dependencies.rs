use std::fmt::{self, Write};

use raddle_deps::{Arena, EdgeId, ROOT};
use raddle_model::{Build, Configuration, ConfigurationId, ProjectId};
use raddle_plan::NameMatcher;
use raddle_text::{capitalized, forest, heading};

use super::{
    Problem,
    config::{CONFIGURATION, CONFIGURATIONS, CONSTRAINT_LEGEND, REPEATED_LEGEND, SCAN_HINT, UNRESOLVABLE_LEGEND},
};

#[derive(Default)]
struct Legend {
    constraints: bool,
    repeated: bool,
    unresolvable: bool,
}

pub fn report(
    out: &mut impl Write,
    build: &Build,
    project: ProjectId,
    configuration: Option<&str>,
) -> Result<(), Problem> {
    let configurations = build.configurations();
    write!(out, "{}", heading(capitalized(build.projects().display(project))))?;
    let selected = match configuration {
        None => configurations
            .of(project)
            .filter(|&id| configurations.hierarchy(id).any(Configuration::is_declarable))
            .collect::<Vec<_>>(),
        Some(name) => {
            let candidates = configurations.of(project).map(|id| (configurations.get(id).name(), id));
            match NameMatcher::new(name).map(|matcher| matcher.find(candidates)) {
                Ok(Ok(id)) => vec![id],
                Ok(Err(mismatch)) => {
                    return Err(Problem::Invalid(mismatch.describe(CONFIGURATION, name, CONFIGURATIONS)));
                }
                Err(error) => return Err(Problem::Invalid(error.to_string())),
            }
        }
    };
    if selected.is_empty() {
        return Ok(writeln!(out, "No configurations\n\n{SCAN_HINT}")?);
    }
    let mut legend = Legend::default();
    selected.iter().enumerate().try_for_each(|(index, &id)| {
        if index > 0 {
            out.write_char('\n')?;
        }
        section(out, build, id, &mut legend)
    })?;
    if legend.constraints {
        write!(
            out,
            "
{CONSTRAINT_LEGEND}"
        )?;
    }
    if legend.repeated {
        writeln!(out, "\n{REPEATED_LEGEND}")?;
    }
    if legend.unresolvable {
        writeln!(out, "\n{UNRESOLVABLE_LEGEND}")?;
    }
    Ok(writeln!(out, "\n{SCAN_HINT}")?)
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
    let root = resolution.edges(ROOT).collect::<Vec<_>>();
    if root.is_empty() {
        return writeln!(out, "No dependencies");
    }
    let (tree, repeated) = forest(
        root,
        [ROOT],
        |edge: EdgeId| resolution.target(edge).filter(|_| !resolution.is_constraint(edge)),
        |edge| {
            resolution
                .target(edge)
                .filter(|_| !resolution.is_constraint(edge))
                .map_or_else(Vec::new, |node| resolution.edges(node).collect())
        },
        |out, edge, repeated| {
            write!(out, "{}", resolution.label(edge))?;
            match resolution.target(edge) {
                None => out.write_str(" FAILED"),
                Some(_) if resolution.is_constraint(edge) => out.write_str(" (c)"),
                Some(node) if repeated && resolution.edges(node).next().is_some() => out.write_str(" (*)"),
                Some(_) => Ok(()),
            }
        },
    );
    legend.repeated |= repeated;
    legend.constraints |= resolution.has_constraints();
    out.write_str(&tree)
}
