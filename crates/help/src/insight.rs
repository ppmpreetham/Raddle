use std::fmt::{self, Write};

use raddle_deps::{Arena, ComponentId, EdgeId, Entry, Header, Insight, Requested, Row, Section};
use raddle_model::{Build, Builtin, Configuration, OptionError, ProjectId};
use raddle_plan::NameMatcher;
use raddle_text::forest;

use super::{
    Problem,
    config::{
        COMPILE_CLASSPATH, CONFIGURATION, CONFIGURATIONS, REPEATED_LEGEND, SCAN_HINT, SELECTED_VARIANTS,
        UNSELECTED_VARIANTS,
    },
};

pub fn report(
    out: &mut impl Write,
    build: &Build,
    project: ProjectId,
    (configuration, dependency, single_path, all_variants): (Option<&str>, Option<&str>, bool, bool),
) -> Result<(), Problem> {
    let path = build.projects().path(project);
    let task = if path.to_string().ends_with(':') {
        format!("{path}{}", Builtin::DependencyInsight.name())
    } else {
        format!("{path}:{}", Builtin::DependencyInsight.name())
    };
    let configurations = build.configurations();
    let java = build.strategies().has_jvm_ecosystem(project).then(|| {
        configurations
            .of(project)
            .map(|id| configurations.get(id))
            .find(|configuration| {
                configuration.name() == COMPILE_CLASSPATH
                    && !configuration.is_consumable()
                    && !configuration.is_declarable()
            })
    });
    let Some(name) = configuration.or_else(|| java.flatten().map(Configuration::name)) else {
        return Err(Problem::Invalid(format!(
            "Dependency insight report cannot be generated because the input configuration was not specified. \nIt can be specified from the command line, e.g: '{task} --configuration someConf --dependency someDep'"
        )));
    };
    let Some(dependency) = dependency else {
        return Err(Problem::Invalid(format!(
            "Dependency insight report cannot be generated because the dependency to show was not specified.\nIt can be specified from the command line, e.g: '{task} --dependency someDep'"
        )));
    };
    if dependency.trim_matches(|c: char| c <= ' ').is_empty() {
        return Err(Problem::Invalid(OptionError::dependency(dependency).to_string()));
    }
    let candidates = configurations.of(project).map(|id| (configurations.get(id).name(), id));
    let id = match NameMatcher::new(name).map(|matcher| matcher.find(candidates)) {
        Ok(Ok(id)) => id,
        Ok(Err(mismatch)) => {
            return Err(Problem::Invalid(mismatch.describe(CONFIGURATION, name, CONFIGURATIONS)));
        }
        Err(error) => return Err(Problem::Invalid(error.to_string())),
    };
    let arena = Arena::new();
    let resolution = raddle_deps::resolve(build, &arena, id);
    let insight = Insight::new(&resolution).showing_all_variants(all_variants);
    let entries = insight.entries(build, dependency, single_path);
    if entries.is_empty() {
        return Ok(writeln!(
            out,
            "No dependencies matching given input were found in {}",
            configurations.get(id).display(build.projects())
        )?);
    }
    let configuration = configurations.get(id).name();
    let mut repeated = false;
    entries.iter().enumerate().try_for_each(|(index, entry)| {
        if index > 0 {
            out.write_char('\n')?;
        }
        match entry {
            Entry::Header(header) => self::header(out, header, all_variants),
            Entry::Requested(requested) => {
                repeated |= self::requested(out, &insight, requested, (configuration, single_path))?;
                Ok(())
            }
        }
    })?;
    if repeated {
        writeln!(out, "\n{REPEATED_LEGEND}")?;
    }
    Ok(writeln!(out, "\n{SCAN_HINT}")?)
}

fn header(out: &mut impl Write, header: &Header, all_variants: bool) -> fmt::Result {
    out.write_str(&header.name)?;
    if let Some(description) = &header.description {
        write!(out, " ({description})")?;
    }
    if header.failed {
        out.write_str(" FAILED")?;
    }
    let has_variants = !header.variants.is_empty() || !header.unselected.is_empty();
    if all_variants && has_variants {
        write!(out, "\n{SELECTED_VARIANTS}\n")?;
    }
    header.variants.iter().try_for_each(|variant| {
        write!(out, "\n  Variant {}:\n", variant.name)?;
        table(out, &variant.rows)
    })?;
    if all_variants && has_variants {
        write!(out, "\n\n{UNSELECTED_VARIANTS}\n")?;
    }
    header.unselected.iter().try_for_each(|variant| {
        write!(out, "\n  Variant {}:\n", variant.name)?;
        table(out, &variant.rows)?;
        out.write_char('\n')
    })?;
    sections(out, &header.sections, 1)?;
    out.write_char('\n')
}

fn table(out: &mut impl Write, rows: &[Row]) -> fmt::Result {
    if rows.is_empty() {
        return Ok(());
    }
    let titles = ["Attribute Name", "Provided", "Requested"];
    let widths: [usize; 3] = std::array::from_fn(|column| {
        rows.iter()
            .map(|row| cells(row)[column].len())
            .chain([titles[column].len()])
            .max()
            .unwrap_or_default()
    });
    let line = |out: &mut dyn Write, values: [&str; 3], pad: char| -> fmt::Result {
        write!(out, "    |{pad}")?;
        values.iter().enumerate().try_for_each(|(column, value)| {
            out.write_str(value)?;
            (value.len()..widths[column]).try_for_each(|_| out.write_char(pad))?;
            if column + 1 < values.len() {
                write!(out, "{pad}|{pad}")?;
            }
            Ok::<(), fmt::Error>(())
        })?;
        write!(out, "{pad}|")
    };
    line(out, titles, ' ')?;
    out.write_char('\n')?;
    line(out, ["", "", ""], '-')?;
    rows.iter().try_for_each(|row| {
        out.write_char('\n')?;
        line(out, cells(row), ' ')
    })
}

const fn cells(row: &Row) -> [&str; 3] {
    [row.name.as_str(), row.provided.as_str(), row.requested.as_str()]
}

fn sections(out: &mut impl Write, sections: &[Section], depth: usize) -> fmt::Result {
    sections.iter().try_for_each(|section| {
        let indent = format!("{}{}", " ".repeat(3 * depth), if depth > 1 { "- " } else { "" });
        let appendix = if section.children.is_empty() { "" } else { ":" };
        let padding = format!("\n{}", " ".repeat(indent.len()));
        let description = section.description.trim().replace('\n', &padding);
        write!(out, "\n{indent}{description}{appendix}")?;
        self::sections(out, &section.children, depth + 1)
    })
}

fn requested(
    out: &mut impl Write,
    insight: &Insight<'_, '_>,
    requested: &Requested,
    (configuration, single_path): (&str, bool),
) -> Result<bool, fmt::Error> {
    out.write_str(&requested.name)?;
    if requested.failed {
        out.write_str(" FAILED")?;
    }
    out.write_char('\n')?;
    let limit = |nodes: Vec<(ComponentId, Option<EdgeId>)>| {
        let count = if single_path { nodes.len().min(1) } else { nodes.len() };
        nodes.into_iter().take(count)
    };
    let roots = requested.children.iter().map(|&component| (component, None));
    let (tree, repeated) = forest(
        limit(roots.collect()).collect::<Vec<_>>(),
        requested.actual,
        |(component, _): (ComponentId, Option<EdgeId>)| Some(component),
        |(component, _)| limit(insight.dependents(component)).collect::<Vec<_>>(),
        |out, (component, edge), repeated| {
            let leaf = insight.dependents(component).is_empty();
            if leaf {
                out.write_str(configuration)?;
            } else {
                out.write_str(&insight.name(component))?;
            }
            if let Some(description) = edge.and_then(|edge| insight.description(edge)) {
                write!(out, " {description}")?;
            }
            if repeated && !leaf {
                out.write_str(" (*)")?;
            }
            Ok(())
        },
    );
    out.write_str(&tree)?;
    Ok(repeated)
}
