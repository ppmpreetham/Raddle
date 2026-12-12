use std::{
    borrow::Cow,
    ffi::OsStr,
    fmt,
    path::{Path, PathBuf},
};

use itertools::Itertools;
use raddle_model::{
    AttributeValue, Build, ConfigurationId, Coordinates, Exclude, ProjectId, Publication, VersionConstraint,
};

use super::{
    config::{
        API_VARIANTS, CATEGORY_ATTRIBUTE, COMPILE_SCOPE, LATEST, LATEST_INTEGRATION, LATEST_RELEASE,
        PLATFORM_CATEGORIES, POM_EXTENSION, RANGE_CLOSE, RANGE_OPEN, RELEASE, RUNTIME_SCOPE, STAMP_DATE_DIGITS,
        STAMP_SEPARATOR, STAMP_TIME_DIGITS, VERSION_SEPARATOR, WILDCARD,
    },
    error::Failure,
};

#[derive(Debug, Clone, Copy)]
pub struct Variant<'a> {
    pub name: &'a str,
    pub configuration: ConfigurationId,
    pub scope: &'static str,
}

pub fn variants<'a>(build: &'a Build, publication: &'a Publication) -> impl Iterator<Item = Variant<'a>> {
    let configurations = build.configurations();
    publication
        .component()
        .into_iter()
        .flat_map(move |component| component.variants(configurations, publication.project()))
        .map(move |configuration| {
            let name = configurations.get(configuration).name();
            Variant {
                name,
                configuration,
                scope: if API_VARIANTS.contains(&name) {
                    COMPILE_SCOPE
                } else {
                    RUNTIME_SCOPE
                },
            }
        })
}

#[derive(Debug)]
pub struct Artifact<'a> {
    pub file: PathBuf,
    pub extension: &'a str,
}

pub fn artifacts(build: &Build, configuration: ConfigurationId) -> impl Iterator<Item = Artifact<'_>> {
    let tasks = build.tasks();
    build
        .configurations()
        .artifacts(configuration)
        .flat_map(move |task| {
            let dir = build.projects().dir(tasks.project(task));
            tasks.spec(task).outputs().map(move |pattern| Artifact {
                file: dir.join(pattern.as_ref()),
                extension: Path::new(pattern.as_ref())
                    .extension()
                    .and_then(OsStr::to_str)
                    .unwrap_or_default(),
            })
        })
}

pub fn component_artifacts<'a>(build: &'a Build, publication: &'a Publication) -> Vec<Artifact<'a>> {
    variants(build, publication)
        .flat_map(|variant| artifacts(build, variant.configuration))
        .fold(Vec::new(), |mut unique, artifact| {
            if !unique.iter().any(|known: &Artifact<'_>| known.file == artifact.file) {
                unique.push(artifact);
            }
            unique
        })
}

pub fn packaging<'a>(artifacts: &[Artifact<'a>]) -> &'a str {
    let mut unclassified = artifacts.iter().filter(|artifact| !artifact.extension.is_empty());
    match (unclassified.next(), unclassified.next()) {
        (Some(only), None) => only.extension,
        _ => POM_EXTENSION,
    }
}

pub fn main_artifact(artifacts: &[Artifact<'_>]) -> Option<usize> {
    let packaging = packaging(artifacts);
    artifacts
        .iter()
        .position(|artifact| !artifact.extension.is_empty() && artifact.extension == packaging)
}

#[derive(Debug, Clone, Copy)]
pub enum Excludes<'a> {
    All,
    Listed(&'a [Exclude]),
}

impl<'a> Excludes<'a> {
    pub const fn of(transitive: bool, excludes: &'a [Exclude]) -> Self {
        if transitive { Self::Listed(excludes) } else { Self::All }
    }

    pub fn rules(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        let listed = match self {
            Self::All => &[][..],
            Self::Listed(excludes) => excludes,
        };
        matches!(self, Self::All)
            .then_some((WILDCARD, WILDCARD))
            .into_iter()
            .chain(listed.iter().map(|exclude| {
                (
                    exclude.group().unwrap_or(WILDCARD),
                    exclude.module().unwrap_or(WILDCARD),
                )
            }))
    }

    pub fn is_empty(&self) -> bool {
        self.rules().next().is_none()
    }
}

pub fn is_platform(attributes: &[(String, AttributeValue)]) -> bool {
    attributes.iter().any(|(name, value)| {
        name == CATEGORY_ATTRIBUTE
            && matches!(value, AttributeValue::Text(category) if PLATFORM_CATEGORIES.contains(&category.as_str()))
    })
}

pub fn requested(version: &VersionConstraint) -> Option<&str> {
    let (required, preferred, ..) = version.parts();
    Some(if required.is_empty() { preferred } else { required }).filter(|version| !version.is_empty())
}

pub fn maven_version(version: &str) -> Cow<'_, str> {
    match version {
        LATEST_INTEGRATION => Cow::Borrowed(LATEST),
        LATEST_RELEASE => Cow::Borrowed(RELEASE),
        _ => {
            let opened = version.strip_prefix(RANGE_OPEN.0);
            let inner = opened.unwrap_or(version);
            let closed = inner.strip_suffix(RANGE_CLOSE.0);
            match (opened, closed) {
                (None, None) => Cow::Borrowed(version),
                (Some(_), _) | (None, Some(_)) => Cow::Owned(format!(
                    "{}{}{}",
                    opened.map_or("", |_| RANGE_OPEN.1),
                    closed.unwrap_or(inner),
                    closed.map_or("", |_| RANGE_CLOSE.1)
                )),
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FileName<'a> {
    pub artifact: &'a str,
    pub version: &'a str,
    pub extension: &'a str,
}

impl fmt::Display for FileName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{VERSION_SEPARATOR}{}", self.artifact, self.version)?;
        if self.extension.is_empty() {
            Ok(())
        } else {
            write!(f, ".{}", self.extension)
        }
    }
}

pub fn is_timestamped(version: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    version
        .rsplit_once(VERSION_SEPARATOR)
        .and_then(|(stamped, build)| digits(build).then_some(stamped))
        .and_then(|stamped| stamped.rsplit_once(VERSION_SEPARATOR))
        .and_then(|(base, stamp)| (!base.is_empty()).then_some(stamp))
        .and_then(|stamp| stamp.split_once(STAMP_SEPARATOR))
        .is_some_and(|(date, time)| {
            date.len() == STAMP_DATE_DIGITS && time.len() == STAMP_TIME_DIGITS && digits(date) && digits(time)
        })
}

pub fn project_coordinates(build: &Build, project: ProjectId) -> Result<Coordinates<'_>, Failure> {
    let publications = build.publications();
    let declared = move || publications.of(project).map(move |id| publications.get(id));
    let mut components = declared().filter(|publication| publication.component().is_some());
    if let (Some(only), None) = (components.next(), components.next()) {
        return Ok(only.coordinates(build));
    }
    let mut coordinates = declared().map(|publication| publication.coordinates(build));
    let Some(first) = coordinates.next() else {
        return Ok(Coordinates::implicit(build, project));
    };
    if coordinates.all(|other| other == first) {
        return Ok(first);
    }
    Err(Failure::Coordinates {
        project: build.projects().display(project).to_string(),
        publications: declared()
            .format_with("", |publication, f| {
                f(&format_args!(
                    "\n  - Maven publication '{}' with coordinates {}",
                    publication.name(),
                    publication.coordinates(build)
                ))
            })
            .to_string(),
    })
}
