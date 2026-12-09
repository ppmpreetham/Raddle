mod filter;

use raddle_model::Build;

use filter::{compare_edges, matches};

use super::{
    builder,
    builder::{ComponentId, EdgeId, Resolution},
    config,
    config::{TREE_CHILD, TREE_COLLAPSE_WIDTH, TREE_INDENT},
    descriptor,
    descriptor::Attribute,
    version,
};

pub struct Row {
    pub name: String,
    pub provided: String,
    pub requested: String,
    pub requested_only: bool,
}

pub struct Variant {
    pub name: String,
    pub rows: Vec<Row>,
}

pub struct Section {
    pub description: String,
    pub children: Vec<Self>,
}

pub struct Header {
    pub name: String,
    pub description: Option<String>,
    pub failed: bool,
    pub variants: Vec<Variant>,
    pub sections: Vec<Section>,
}

pub struct Requested {
    selector: String,
    pub name: String,
    pub actual: Option<ComponentId>,
    pub failed: bool,
    pub children: Vec<ComponentId>,
}

pub enum Entry {
    Header(Header),
    Requested(Requested),
}

pub struct Insight<'r, 'a> {
    resolution: &'r Resolution<'a>,
}

impl<'r, 'a> Insight<'r, 'a> {
    #[must_use]
    pub const fn new(resolution: &'r Resolution<'a>) -> Self {
        Self { resolution }
    }

    #[must_use]
    pub fn entries(&self, build: &Build, notation: &str, single_path: bool) -> Vec<Entry> {
        let (insight, resolution) = (self, self.resolution);
        let notation = notation.trim();
        if notation.is_empty() {
            return Vec::new();
        }
        let mut edges = resolution
            .dependency_results()
            .into_iter()
            .filter(|&edge| matches(resolution, build, edge, notation))
            .collect::<Vec<_>>();
        edges.sort_by(|&left, &right| compare_edges(resolution, build, left, right));
        let mut entries = Vec::new();
        let mut annotated: Vec<String> = Vec::new();
        for &edge in &edges {
            let actual = insight.actual(edge);
            let requested = resolution.selector_display(edge).to_string();
            if !annotated.contains(&actual) {
                let same = edges
                    .iter()
                    .copied()
                    .filter(|&other| insight.actual(other) == actual)
                    .collect::<Vec<_>>();
                entries.push(Entry::Header(insight.header(edge, &same)));
                annotated.push(actual);
                entries.push(Entry::Requested(insight.requested(edge)));
            } else if !matches!(entries.last(), Some(Entry::Requested(current)) if current.selector == requested) {
                entries.push(Entry::Requested(insight.requested(edge)));
            }
            if let Some(Entry::Requested(current)) = entries.last_mut() {
                let from = resolution.origin(edge);
                if (!single_path || current.children.is_empty()) && !current.children.contains(&from) {
                    current.children.push(from);
                }
            }
        }
        entries
    }

    fn actual(&self, edge: EdgeId) -> String {
        self.resolution.selected(edge).map_or_else(
            || self.resolution.selector_display(edge).to_string(),
            |component| self.resolution.component_display(component).to_string(),
        )
    }

    fn requested(&self, edge: EdgeId) -> Requested {
        Requested {
            selector: self.resolution.selector_display(edge).to_string(),
            name: self.resolution.label(edge).to_string(),
            actual: self.resolution.selected(edge),
            failed: self.resolution.selected(edge).is_none(),
            children: Vec::new(),
        }
    }

    fn header(&self, edge: EdgeId, same: &[EdgeId]) -> Header {
        let resolution = self.resolution;
        let reasons = resolution
            .selected(edge)
            .map_or_default(|component| resolution.selection_reasons(component));
        let custom = reasons.iter().any(|(_, description)| description.is_some());
        let items = reasons
            .iter()
            .filter(|(cause, description)| !cause.is_expected() || description.is_some())
            .map(|(cause, description)| Section {
                description: description.as_ref().map_or_else(
                    || cause.pretty().to_owned(),
                    |text| format!("{}: {text}", cause.pretty()),
                ),
                children: Vec::new(),
            })
            .collect::<Vec<_>>();
        let mut sections = Vec::new();
        let description = if custom || items.len() > 1 {
            sections.push(Section {
                description: "Selection reasons".to_owned(),
                children: items,
            });
            None
        } else {
            items.first().map(|item| item.description.to_lowercase())
        };
        let failures = same.iter().filter_map(|&other| resolution.failure_message(other)).fold(
            Vec::<Section>::new(),
            |mut failures, failure| {
                let section = failure_section(failure);
                if !failures.iter().any(|known| known.description == section.description) {
                    failures.push(section);
                }
                failures
            },
        );
        if !failures.is_empty() {
            sections.push(Section {
                description: "Failures".to_owned(),
                children: failures,
            });
        }
        Header {
            name: self.actual(edge),
            description,
            failed: resolution.selected(edge).is_none(),
            variants: resolution
                .selected(edge)
                .map_or_default(|component| self.variants(component, resolution.edge_attributes(edge))),
            sections,
        }
    }

    fn variants(&self, component: ComponentId, dependency: &[Attribute<'_>]) -> Vec<Variant> {
        let resolution = self.resolution;
        let consumer = resolution.consumer();
        let requested = consumer
            .iter()
            .filter(|(name, _)| !dependency.iter().any(|(known, _)| known == name))
            .chain(dependency)
            .copied()
            .collect::<Vec<_>>();
        resolution
            .selected_variants(component)
            .map(|node| {
                let provided = resolution.variant_attributes(node);
                let mut only = Vec::new();
                let mut both = Vec::new();
                provided.iter().for_each(
                    |&(name, value)| match requested.iter().find(|(known, _)| *known == name) {
                        Some(&(_, wanted)) => both.push(Row {
                            name: name.to_owned(),
                            provided: value.to_string(),
                            requested: wanted.to_string(),
                            requested_only: false,
                        }),
                        None => only.push(Row {
                            name: name.to_owned(),
                            provided: value.to_string(),
                            requested: String::new(),
                            requested_only: false,
                        }),
                    },
                );
                let mut wanted = requested
                    .iter()
                    .filter(|(name, _)| !provided.iter().any(|(known, _)| known == name))
                    .map(|&(name, value)| Row {
                        name: name.to_owned(),
                        provided: String::new(),
                        requested: value.to_string(),
                        requested_only: true,
                    })
                    .collect::<Vec<_>>();
                [&mut only, &mut both, &mut wanted]
                    .into_iter()
                    .for_each(|rows| rows.sort_by(|left, right| left.name.cmp(&right.name)));
                only.append(&mut both);
                only.append(&mut wanted);
                Variant {
                    name: resolution.variant_name(node).to_owned(),
                    rows: only,
                }
            })
            .collect()
    }

    #[must_use]
    pub fn name(&self, component: ComponentId) -> String {
        self.resolution.component_display(component).to_string()
    }

    #[must_use]
    pub fn dependents(&self, component: ComponentId) -> Vec<(ComponentId, Option<EdgeId>)> {
        let resolution = self.resolution;
        resolution.incoming(component).fold(
            Vec::new(),
            |mut dependents: Vec<(ComponentId, Option<EdgeId>)>, edge| {
                let from = resolution.origin(edge);
                if !dependents.iter().any(|&(known, _)| known == from) {
                    dependents.push((from, Some(edge)));
                }
                dependents
            },
        )
    }

    #[must_use]
    pub fn description(&self, edge: EdgeId) -> Option<String> {
        let resolution = self.resolution;
        let requested = resolution.selector_display(edge).to_string();
        (resolution.label(edge).to_string() != requested).then(|| format!("(requested {requested})"))
    }
}

fn failure_section(failure: &(dyn std::error::Error + 'static)) -> Section {
    let mut chain = vec![failure.to_string()];
    let mut cause = failure.source();
    while let Some(next) = cause {
        chain.push(next.to_string());
        cause = next.source();
    }
    let mut text = String::new();
    let mut prefix = String::new();
    for (index, value) in chain.iter().enumerate() {
        let Some(parent) = index.checked_sub(1).map(|parent| chain[parent].as_str()) else {
            text.push_str(value);
            continue;
        };
        let leaf = index + 1 == chain.len();
        let collapse =
            !parent.is_empty() && !parent.ends_with('.') && leaf && parent.len() + value.len() < TREE_COLLAPSE_WIDTH;
        if collapse {
            text.push_str(if parent.ends_with(':') { " " } else { ": " });
            text.push_str(&value.replace('\n', &format!("\n{prefix}")));
            continue;
        }
        if !parent.ends_with(':') && !parent.ends_with('.') && !parent.is_empty() {
            text.push(':');
        }
        let line = format!("{prefix}{TREE_CHILD}");
        prefix.push_str(TREE_INDENT);
        text.push('\n');
        text.push_str(&line);
        text.push_str(&value.replace('\n', &format!("\n{prefix}")));
    }
    Section {
        description: text,
        children: Vec::new(),
    }
}
