use roxmltree::{Document, Node};

mod chain;

pub use chain::{Chain, first_wins, with_defaults};

use super::config::{self, ABSENT_PROPERTY, IMPORT_SCOPE, POM_ROOTS, TRUE};

#[derive(Debug, Default)]
struct Coordinates {
    group: Option<String>,
    artifact: Option<String>,
    version: Option<String>,
}

#[derive(Debug, Default)]
struct Element {
    coordinates: Coordinates,
    scope: Option<String>,
    kind: Option<String>,
    classifier: Option<String>,
    optional: bool,
    exclusions: Vec<(Option<String>, Option<String>)>,
}

#[derive(Debug, Default)]
struct Section {
    properties: Vec<(String, String)>,
    managed: Vec<Element>,
    dependencies: Vec<Element>,
}

#[derive(Debug, Default)]
pub struct Pom {
    coordinates: Coordinates,
    packaging: Option<String>,
    parent: Option<Coordinates>,
    relocation: Option<Coordinates>,
    own: Section,
    profiles: Section,
}

#[derive(Debug, Default)]
pub struct PomDependency {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub scope: Option<String>,
    pub kind: String,
    pub classifier: Option<String>,
    pub optional: bool,
    pub exclusions: Vec<(String, String)>,
}

impl PomDependency {
    fn key(&self) -> (&str, &str, &str, Option<&str>) {
        (&self.group, &self.artifact, &self.kind, self.classifier.as_deref())
    }

    pub fn is_import(&self) -> bool {
        self.scope.as_deref() == Some(IMPORT_SCOPE)
    }
}

impl Pom {
    pub fn parse(text: &str) -> Result<Self, String> {
        let document = Document::parse(text).map_err(|error| error.to_string())?;
        let project = document.root_element();
        if !POM_ROOTS.contains(&project.tag_name().name()) {
            return Err("project must be the root tag".to_owned());
        }
        Ok(Self {
            coordinates: coordinates(project),
            packaging: text_of(project, "packaging"),
            parent: child(project, "parent").map(coordinates),
            relocation: child(project, "distributionManagement")
                .and_then(|management| child(management, "relocation"))
                .map(coordinates),
            own: section(project),
            profiles: active_profiles(project).fold(Section::default(), |mut merged, profile| {
                let Section {
                    properties,
                    managed,
                    dependencies,
                } = section(profile);
                merged.properties.extend(properties);
                merged.managed.extend(managed);
                merged.dependencies.extend(dependencies);
                merged
            }),
        })
    }
}

fn active_profiles<'a, 'i>(project: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    let (by_default, by_absence): (Vec<_>, Vec<_>) = child(project, "profiles")
        .into_iter()
        .flat_map(|profiles| profiles.children().filter(|node| node.has_tag_name("profile")))
        .filter_map(|profile| {
            let activation = child(profile, "activation")?;
            if text_of(activation, "activeByDefault").as_deref() == Some(TRUE) {
                return Some((profile, true));
            }
            text_of(child(activation, "property")?, "name")
                .is_some_and(|name| name.starts_with(ABSENT_PROPERTY))
                .then_some((profile, false))
        })
        .partition(|&(_, default)| default);
    let active = if by_absence.is_empty() { by_default } else { by_absence };
    active.into_iter().map(|(profile, _)| profile)
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|child| child.has_tag_name(name))
}

fn text_of(node: Node<'_, '_>, name: &str) -> Option<String> {
    child(node, name).map(content)
}

fn content(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|text| text.text())
        .collect()
}

fn coordinates(node: Node<'_, '_>) -> Coordinates {
    Coordinates {
        group: text_of(node, "groupId"),
        artifact: text_of(node, "artifactId"),
        version: text_of(node, "version"),
    }
}

fn section(node: Node<'_, '_>) -> Section {
    let elements = |list: Option<Node<'_, '_>>| {
        list.into_iter()
            .flat_map(|list| list.children().filter(|node| node.has_tag_name("dependency")))
            .map(element)
            .collect()
    };
    Section {
        properties: child(node, "properties")
            .into_iter()
            .flat_map(|properties| properties.children().filter(Node::is_element))
            .map(|property| (property.tag_name().name().to_owned(), content(property)))
            .collect(),
        managed: elements(child(node, "dependencyManagement").and_then(|management| child(management, "dependencies"))),
        dependencies: elements(child(node, "dependencies")),
    }
}

fn element(node: Node<'_, '_>) -> Element {
    Element {
        coordinates: coordinates(node),
        scope: text_of(node, "scope"),
        kind: text_of(node, "type"),
        classifier: text_of(node, "classifier"),
        optional: text_of(node, "optional").is_some_and(|optional| optional.trim().eq_ignore_ascii_case(TRUE)),
        exclusions: child(node, "exclusions")
            .into_iter()
            .flat_map(|exclusions| exclusions.children().filter(|node| node.has_tag_name("exclusion")))
            .map(|exclusion| (text_of(exclusion, "groupId"), text_of(exclusion, "artifactId")))
            .filter(|(group, artifact)| group.is_some() || artifact.is_some())
            .collect(),
    }
}
