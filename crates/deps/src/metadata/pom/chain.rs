use std::mem;

use super::{
    Coordinates, Element, Pom, PomDependency,
    config::{INTERPOLATION_DEPTH, JAR_EXTENSION, WILDCARD},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Children,
    Parent,
    Full,
}

#[derive(Debug, Default)]
struct Gav {
    group: String,
    artifact: String,
    version: String,
}

impl Gav {
    fn field(&self, name: &str, prefixes: &[&str]) -> Option<&str> {
        match prefixes.iter().find_map(|prefix| name.strip_prefix(prefix))? {
            "groupId" => Some(&self.group),
            "artifactId" => Some(&self.artifact),
            "version" => Some(&self.version),
            _ => None,
        }
    }
}

pub struct Chain<'p> {
    poms: &'p [Pom],
    parents: Vec<Gav>,
    gavs: Vec<Option<Gav>>,
}

impl<'p> Chain<'p> {
    pub fn new(poms: &'p [Pom]) -> Self {
        let mut chain = Self {
            poms,
            parents: Vec::with_capacity(poms.len()),
            gavs: poms.iter().map(|_| None).collect(),
        };
        (0..poms.len()).for_each(|level| {
            let parent = chain.gav(level, Stage::Children, true);
            chain.parents.push(parent);
        });
        (0..poms.len()).rev().for_each(|level| {
            let gav = chain.gav(level, Stage::Parent, false);
            chain.gavs[level] = Some(gav);
        });
        chain
    }

    fn gav(&self, level: usize, stage: Stage, parent_first: bool) -> Gav {
        let pom = &self.poms[level];
        let parent = pom.parent.as_ref();
        let field = |own: &'p Option<String>, inherited: fn(&'p Coordinates) -> &'p Option<String>| {
            let inherited = parent.and_then(|parent| inherited(parent).as_deref());
            let text = if parent_first {
                inherited.or(own.as_deref())
            } else {
                own.as_deref().or(inherited)
            };
            text.map_or_default(|text| self.text(level, text, stage))
        };
        Gav {
            group: field(&pom.coordinates.group, |parent| &parent.group),
            artifact: field(&pom.coordinates.artifact, |parent| &parent.artifact),
            version: field(&pom.coordinates.version, |parent| &parent.version),
        }
    }

    fn property(&self, level: usize, name: &str, stage: Stage) -> Option<&str> {
        let pom = &self.poms[level];
        let find = |properties: &'p [(String, String)]| {
            properties
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        let later = stage > Stage::Children;
        let own_gav = self.gavs[level]
            .as_ref()
            .filter(|_| stage == Stage::Full)
            .and_then(|gav| gav.field(name, &["project.", "pom.", ""]));
        own_gav
            .or_else(|| later.then(|| find(&pom.profiles.properties)).flatten())
            .or_else(|| {
                self.poms[..level]
                    .iter()
                    .rev()
                    .find_map(|child| find(&child.own.properties))
            })
            .or_else(|| {
                self.parents
                    .get(level)
                    .filter(|_| later)
                    .and_then(|parent| parent.field(name, &["parent.", "project.parent."]))
            })
            .or_else(|| later.then(|| find(&pom.own.properties)).flatten())
            .or_else(|| {
                (later && level + 1 < self.poms.len())
                    .then(|| self.property(level + 1, name, Stage::Full))
                    .flatten()
            })
    }

    fn text(&self, level: usize, text: &str, stage: Stage) -> String {
        if !text.contains("${") {
            return text.trim().to_owned();
        }
        self.substitute(level, text, stage, INTERPOLATION_DEPTH)
            .trim()
            .to_owned()
    }

    fn substitute(&self, level: usize, text: &str, stage: Stage, depth: usize) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("${")
            && let Some(end) = rest[start..].find('}').map(|end| start + end)
        {
            out.push_str(&rest[..start]);
            match self.property(level, &rest[start + 2..end], stage).filter(|_| depth > 0) {
                Some(value) => out.push_str(&self.substitute(level, value, stage, depth - 1)),
                None => out.push_str(&rest[start..=end]),
            }
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        out
    }

    fn declared(&self, level: usize, element: &Element) -> PomDependency {
        let text = |value: &Option<String>| value.as_deref().map(|value| self.text(level, value, Stage::Full));
        let excluded = |value: &Option<String>| text(value).unwrap_or_else(|| WILDCARD.to_owned());
        PomDependency {
            group: text(&element.coordinates.group).unwrap_or_default(),
            artifact: text(&element.coordinates.artifact).unwrap_or_default(),
            version: text(&element.coordinates.version).unwrap_or_default(),
            scope: text(&element.scope),
            kind: text(&element.kind).unwrap_or_else(|| JAR_EXTENSION.to_owned()),
            classifier: text(&element.classifier).filter(|classifier| !classifier.is_empty()),
            optional: element.optional,
            exclusions: element
                .exclusions
                .iter()
                .map(|(group, artifact)| (excluded(group), excluded(artifact)))
                .collect(),
        }
    }

    #[must_use]
    pub fn coordinates(&self, level: usize) -> (&str, &str, &str) {
        self.gavs[level]
            .as_ref()
            .map_or(("", "", ""), |gav| (&gav.group, &gav.artifact, &gav.version))
    }

    pub fn parent(&self) -> Option<(String, String, String)> {
        let level = self.poms.len().checked_sub(1)?;
        self.poms[level].parent.as_ref()?;
        let Gav {
            group,
            artifact,
            version,
        } = self.gav(level, Stage::Parent, true);
        ((group.as_str(), artifact.as_str(), version.as_str()) != self.coordinates(level))
            .then_some((group, artifact, version))
    }

    pub fn relocation(&self) -> Option<(String, String, String)> {
        let relocation = self.poms.first()?.relocation.as_ref()?;
        let (group, artifact, version) = self.coordinates(0);
        let text = |value: &Option<String>, default: &str| {
            value
                .as_deref()
                .map_or_else(|| default.to_owned(), |value| self.text(0, value, Stage::Full))
        };
        Some((
            text(&relocation.group, group),
            text(&relocation.artifact, artifact),
            text(&relocation.version, version),
        ))
    }

    pub fn packaging(&self) -> String {
        self.poms.first().and_then(|pom| pom.packaging.as_deref()).map_or_else(
            || JAR_EXTENSION.to_owned(),
            |packaging| self.text(0, packaging, Stage::Full),
        )
    }

    pub fn imports(&self, level: usize) -> impl Iterator<Item = PomDependency> {
        self.own_managed(level).filter(PomDependency::is_import)
    }

    fn own_managed(&self, level: usize) -> impl Iterator<Item = PomDependency> {
        let pom = &self.poms[level];
        pom.own
            .managed
            .iter()
            .chain(&pom.profiles.managed)
            .map(move |element| self.declared(level, element))
    }

    pub fn managed<E>(
        &self,
        level: usize,
        imported: &mut impl FnMut(&Self, usize) -> Result<Vec<PomDependency>, E>,
    ) -> Result<Vec<PomDependency>, E> {
        let mut managed = if level + 1 < self.poms.len() {
            self.managed(level + 1, imported)?
        } else {
            Vec::new()
        };
        imported(self, level)?
            .into_iter()
            .chain(self.own_managed(level))
            .for_each(|declared| put(&mut managed, declared));
        Ok(managed)
    }

    pub fn dependencies(&self, level: usize) -> Vec<PomDependency> {
        let pom = &self.poms[level];
        let mut dependencies = Vec::new();
        pom.own
            .dependencies
            .iter()
            .for_each(|element| put(&mut dependencies, self.declared(level, element)));
        if level + 1 < self.poms.len() {
            self.dependencies(level + 1).into_iter().for_each(|inherited| {
                if !dependencies
                    .iter()
                    .any(|known: &PomDependency| known.key() == inherited.key())
                {
                    dependencies.push(inherited);
                }
            });
        }
        pom.profiles
            .dependencies
            .iter()
            .for_each(|element| put(&mut dependencies, self.declared(level, element)));
        dependencies
    }
}

pub fn first_wins(list: &mut Vec<PomDependency>, declared: PomDependency) {
    if !list.iter().any(|known| known.key() == declared.key()) {
        list.push(declared);
    }
}

fn put(list: &mut Vec<PomDependency>, declared: PomDependency) {
    match list.iter_mut().find(|known| known.key() == declared.key()) {
        Some(known) => *known = declared,
        None => list.push(declared),
    }
}

pub fn with_defaults(mut dependency: PomDependency, managed: &mut [PomDependency]) -> PomDependency {
    if let Some(defaults) = managed.iter_mut().find(|managed| managed.key() == dependency.key()) {
        if dependency.version.is_empty() {
            dependency.version = mem::take(&mut defaults.version);
        }
        if dependency.scope.as_deref().is_none_or(str::is_empty) {
            dependency.scope = defaults.scope.take();
        }
        if dependency.exclusions.is_empty() {
            dependency.exclusions = mem::take(&mut defaults.exclusions);
        }
    }
    dependency
}
