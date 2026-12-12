use std::{
    borrow::Cow,
    fmt::{self, Formatter},
};

use raddle_model::{Build, Coordinates, Declared, PublicationId};

use super::{
    component::{self, Excludes, Variant},
    config::{
        ARTIFACT_ID, DEFAULT_PACKAGING, DEFAULT_TYPE, GRADLE_METADATA_MARKER, GROUP_ID, IMPORT_SCOPE, MODEL_VERSION,
        POM_EXTENSION, POM_ROOT, VERSION_FIELD, XML_DECLARATION,
    },
    error::Failure,
    xml::{comment, nested, text},
};

#[derive(Debug, Hash)]
struct Entry<'a> {
    group: Cow<'a, str>,
    artifact: &'a str,
    version: Option<Cow<'a, str>>,
    kind: Option<&'a str>,
    classifier: Option<&'a str>,
    scope: Option<&'static str>,
    excludes: Excludes<'a>,
}

impl Entry<'_> {
    fn is_module(&self, coordinates: &Coordinates<'_>) -> bool {
        self.kind.is_none()
            && self.classifier.is_none()
            && (&*self.group, self.artifact) == (&*coordinates.group, coordinates.artifact)
    }

    fn same(&self, other: &Self) -> bool {
        (&self.group, self.artifact, self.kind, self.classifier)
            == (&other.group, other.artifact, other.kind, other.classifier)
    }

    fn write(&self, f: &mut Formatter<'_>, depth: usize) -> fmt::Result {
        nested(f, depth, "dependency", |f| {
            let inner = depth + 1;
            text(f, inner, GROUP_ID, &self.group)?;
            text(f, inner, ARTIFACT_ID, self.artifact)?;
            self.version
                .as_ref()
                .map_or(Ok(()), |version| text(f, inner, VERSION_FIELD, version))?;
            self.kind
                .filter(|kind| *kind != DEFAULT_TYPE)
                .map_or(Ok(()), |kind| text(f, inner, "type", kind))?;
            self.classifier
                .map_or(Ok(()), |classifier| text(f, inner, "classifier", classifier))?;
            self.scope.map_or(Ok(()), |scope| text(f, inner, "scope", scope))?;
            if self.excludes.is_empty() {
                return Ok(());
            }
            nested(f, inner, "exclusions", |f| {
                self.excludes.rules().try_for_each(|(group, module)| {
                    nested(f, inner + 1, "exclusion", |f| {
                        text(f, inner + 2, GROUP_ID, group)?;
                        text(f, inner + 2, ARTIFACT_ID, module)
                    })
                })
            })
        })
    }
}

fn insert<'a>(entries: &mut Vec<Entry<'a>>, entry: Entry<'a>) {
    if !entries.iter().any(|known| known.same(&entry)) {
        entries.push(entry);
    }
}

#[derive(Debug, Hash)]
pub struct Pom<'a> {
    coordinates: Coordinates<'a>,
    packaging: &'a str,
    marker: bool,
    management: Vec<Entry<'a>>,
    dependencies: Vec<Entry<'a>>,
}

impl<'a> Pom<'a> {
    pub fn new(build: &'a Build, id: PublicationId) -> Result<Self, Failure> {
        let publication = build.publications().get(id);
        let coordinates = publication.coordinates(build);
        let (mut dependencies, mut constraints, mut platforms) = (Vec::new(), Vec::new(), Vec::new());
        component::variants(build, publication).try_for_each(|variant| {
            build
                .configurations()
                .dependencies(variant.configuration)
                .try_for_each(|dependency| {
                    let (list, entry) = match convert(build, variant, dependency)? {
                        Converted::Dependency(entry) if entry.is_module(&coordinates) => return Ok(()),
                        Converted::Dependency(entry) => (&mut dependencies, entry),
                        Converted::Constraint(entry) => (&mut constraints, entry),
                        Converted::Platform(entry) => (&mut platforms, entry),
                        Converted::Skipped => return Ok(()),
                    };
                    insert(list, entry);
                    Ok::<_, Failure>(())
                })
        })?;
        constraints.extend(platforms);
        Ok(Self {
            packaging: component::packaging(&component::component_artifacts(build, publication)),
            coordinates,
            marker: publication.component().is_some(),
            management: constraints,
            dependencies,
        })
    }
}

enum Converted<'a> {
    Dependency(Entry<'a>),
    Constraint(Entry<'a>),
    Platform(Entry<'a>),
    Skipped,
}

fn convert<'a>(build: &'a Build, variant: Variant<'a>, dependency: Declared<'a>) -> Result<Converted<'a>, Failure> {
    let entry = |group, artifact, version, (kind, classifier), scope, excludes| Entry {
        group,
        artifact,
        version,
        kind,
        classifier,
        scope,
        excludes,
    };
    Ok(match dependency {
        Declared::Module {
            module,
            version,
            attributes,
            ..
        } if component::is_platform(attributes) => Converted::Platform(entry(
            Cow::Borrowed(module.group()),
            module.name(),
            component::requested(version).map(component::maven_version),
            (Some(POM_EXTENSION), None),
            Some(IMPORT_SCOPE),
            Excludes::Listed(&[]),
        )),
        Declared::Module {
            module,
            version,
            artifact,
            transitive,
            excludes,
            ..
        } => Converted::Dependency(entry(
            Cow::Borrowed(module.group()),
            module.name(),
            component::requested(version).map(component::maven_version),
            artifact.map_or((None, None), |(classifier, extension)| {
                (Some(extension.unwrap_or(DEFAULT_TYPE)), classifier)
            }),
            Some(variant.scope),
            Excludes::of(transitive, excludes),
        )),
        Declared::Project(project, ..) | Declared::ProjectConstraint(project, _) => {
            let Coordinates {
                group,
                artifact,
                version,
            } = component::project_coordinates(build, project)?;
            let constraint = matches!(dependency, Declared::ProjectConstraint(..));
            let entry = entry(
                group,
                artifact,
                Some(Cow::Borrowed(version)),
                (None, None),
                (!constraint).then_some(variant.scope),
                Excludes::Listed(&[]),
            );
            if constraint {
                Converted::Constraint(entry)
            } else {
                Converted::Dependency(entry)
            }
        }
        Declared::Constraint { module, version, .. } => {
            component::requested(version).map_or(Converted::Skipped, |requested| {
                Converted::Constraint(entry(
                    Cow::Borrowed(module.group()),
                    module.name(),
                    Some(component::maven_version(requested)),
                    (None, None),
                    None,
                    Excludes::Listed(&[]),
                ))
            })
        }
        Declared::Files(_) => Converted::Skipped,
    })
}

impl fmt::Display for Pom<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{XML_DECLARATION}\n{POM_ROOT}")?;
        if self.marker {
            GRADLE_METADATA_MARKER
                .iter()
                .try_for_each(|line| comment(f, 1, line))?;
        }
        text(f, 1, "modelVersion", MODEL_VERSION)?;
        text(f, 1, GROUP_ID, &self.coordinates.group)?;
        text(f, 1, ARTIFACT_ID, self.coordinates.artifact)?;
        text(f, 1, VERSION_FIELD, self.coordinates.version)?;
        if self.packaging != DEFAULT_PACKAGING {
            text(f, 1, "packaging", self.packaging)?;
        }
        if !self.management.is_empty() {
            nested(f, 1, "dependencyManagement", |f| entries(f, 2, &self.management))?;
        }
        if !self.dependencies.is_empty() {
            entries(f, 1, &self.dependencies)?;
        }
        f.write_str("\n</project>\n")
    }
}

fn entries(f: &mut Formatter<'_>, depth: usize, entries: &[Entry<'_>]) -> fmt::Result {
    nested(f, depth, "dependencies", |f| {
        entries.iter().try_for_each(|entry| entry.write(f, depth + 1))
    })
}
