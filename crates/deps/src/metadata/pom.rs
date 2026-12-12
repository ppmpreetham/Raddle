use roxmltree::{Document, Node};

mod chain;

pub use chain::{Chain, first_wins, with_defaults};

use bumpalo::{Bump, collections::Vec as ArenaVec};

use super::{
    config::{
        self, ABSENT_PROPERTY, IMPORT_SCOPE, JAR_EXTENSION, JAR_TYPES, KNOWN_SCOPES, MAVEN_SELECTORS, POM_ROOTS,
        RUNTIME_SCOPES, TRUE, TYPE_CLASSIFIERS, WILDCARD,
    },
    descriptor::{Artifact, Coordinates as Module, Dependency, Exclude, Options, Scoped, Target, single},
    version::Requested,
};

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

pub fn dependency<'a>(arena: &'a Bump, declared: &PomDependency) -> Dependency<'a> {
    let PomDependency {
        group,
        artifact,
        version,
        kind,
        classifier,
        exclusions,
        ..
    } = declared;
    let artifact_named = classifier.is_some() || kind.as_str() != JAR_EXTENSION;
    let classifier = classifier.as_deref().or_else(|| {
        TYPE_CLASSIFIERS
            .iter()
            .find(|(known, _)| *known == kind)
            .map(|(_, classifier)| *classifier)
    });
    let extension = if JAR_TYPES.contains(&kind.as_str()) {
        JAR_EXTENSION
    } else {
        kind
    };
    let selector = MAVEN_SELECTORS
        .iter()
        .find(|(maven, _)| *maven == version)
        .map_or(version.as_str(), |(_, selector)| selector);
    let wildcard = |value: &str| (value != WILDCARD).then(|| &*arena.alloc_str(value));
    Dependency {
        target: Target::Module {
            module: Module {
                group: arena.alloc_str(group),
                name: arena.alloc_str(artifact),
            },
            version: Requested::Required(arena.alloc_str(selector)),
        },
        configuration: None,
        artifacts: single(
            arena,
            artifact_named.then(|| Artifact {
                name: None,
                kind: None,
                classifier: classifier.map(|classifier| &*arena.alloc_str(classifier)),
                extension: Some(arena.alloc_str(extension)),
            }),
        ),
        transitive: true,
        constraint: false,
        options: Options::default(),
        excludes: arena.alloc_slice_fill_iter(exclusions.iter().map(|(group, module)| Exclude {
            group: wildcard(group),
            module: wildcard(module),
        })),
        attributes: &[],
        capabilities: &[],
    }
}

pub fn scoped<'a>(
    arena: &'a Bump,
    managed: &mut [PomDependency],
    declared: Vec<PomDependency>,
    (group, artifact): (&str, &str),
) -> &'a [Scoped<'a>] {
    let own = |declared: &PomDependency| declared.group == group && declared.artifact == artifact;
    let constraints = managed
        .iter()
        .filter(|declared| !declared.is_import() && !own(declared))
        .map(|declared| {
            let dependency = Dependency {
                transitive: false,
                constraint: true,
                ..dependency(arena, declared)
            };
            (dependency, RUNTIME_SCOPES[0])
        })
        .collect::<Vec<_>>();
    let dependencies = declared
        .into_iter()
        .map(|declared| with_defaults(declared, managed))
        .filter(|declared| !declared.optional && !own(declared))
        .map(|declared| {
            let scope = declared
                .scope
                .as_deref()
                .and_then(|scope| KNOWN_SCOPES.iter().find(|known| **known == scope))
                .unwrap_or(&RUNTIME_SCOPES[0]);
            (dependency(arena, &declared), *scope)
        });
    ArenaVec::from_iter_in(constraints.into_iter().chain(dependencies), arena).into_bump_slice()
}
