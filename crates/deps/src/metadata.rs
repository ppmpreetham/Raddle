use std::{fs, path::PathBuf};

use super::{
    config::{
        JAR_EXTENSION, JAR_TYPES, KNOWN_SCOPES, MAVEN_SELECTORS, MODULE_SEPARATOR, PARENT_DEPTH, POM_EXTENSION,
        RUNTIME_SCOPES, TYPE_CLASSIFIERS,
    },
    error::Failure,
    graph::{Dependency, Metadata},
    pom::{Chain, Pom, PomDependency, first_wins, with_defaults},
    repository::{self, Repositories},
};

pub fn located(repositories: &Repositories<'_>, group: &str, name: &str, version: &str) -> Result<Metadata, Failure> {
    let mut locations = Vec::new();
    for (index, root) in repositories.roots() {
        let root = root?;
        if let Some(path) = repository::pom(root, group, name, version) {
            if path.is_file() {
                return pom(repositories, index, path, 0);
            }
            locations.push(path);
            continue;
        }
        let candidates = repository::artifacts(root, group, name, version, None, JAR_EXTENSION);
        if candidates.iter().any(|candidate| candidate.is_file()) {
            return Ok(Metadata {
                repository: index,
                packaging: JAR_EXTENSION.to_owned(),
                dependencies: Vec::new(),
            });
        }
        locations.extend(candidates);
    }
    Err(Failure::NotFound {
        notation: format!("{group}{MODULE_SEPARATOR}{name}{MODULE_SEPARATOR}{version}"),
        locations,
    })
}

fn pom(repositories: &Repositories<'_>, repository: usize, path: PathBuf, depth: usize) -> Result<Metadata, Failure> {
    if depth >= PARENT_DEPTH {
        return Err(Failure::Cycle { path });
    }
    let poms = read_chain(repositories, path)?;
    let chain = Chain::new(&poms);
    let (group, artifact, _) = chain.coordinates(0);
    if let Some((relocated_group, relocated_artifact, relocated_version)) = chain.relocation() {
        if relocated_group == group && relocated_artifact == artifact {
            let path = find_pom(repositories, &relocated_group, &relocated_artifact, &relocated_version)?;
            let relocated = pom(repositories, repository, path, depth + 1)?;
            return Ok(Metadata {
                packaging: POM_EXTENSION.to_owned(),
                ..relocated
            });
        }
        return Ok(Metadata {
            repository,
            packaging: POM_EXTENSION.to_owned(),
            dependencies: vec![Dependency {
                group: relocated_group,
                artifact: relocated_artifact,
                selector: relocated_version,
                classifier: None,
                extension: None,
                exclusions: Vec::new(),
            }],
        });
    }
    let mut managed = chain.managed(0, &mut |chain, level| imports(repositories, chain, level, 0))?;
    let dependencies = chain
        .dependencies(0)
        .into_iter()
        .map(|declared| with_defaults(declared, &mut managed))
        .filter(|declared| {
            let scope = declared
                .scope
                .as_deref()
                .filter(|scope| KNOWN_SCOPES.contains(scope))
                .unwrap_or(RUNTIME_SCOPES[0]);
            !declared.optional
                && RUNTIME_SCOPES.contains(&scope)
                && !(declared.group == group && declared.artifact == artifact)
        })
        .map(dependency)
        .collect();
    Ok(Metadata {
        repository,
        packaging: chain.packaging(),
        dependencies,
    })
}

fn read_chain(repositories: &Repositories<'_>, path: PathBuf) -> Result<Vec<Pom>, Failure> {
    let mut poms = vec![parse(path)?];
    while poms.len() < PARENT_DEPTH {
        let path = match Chain::new(&poms).parent() {
            None => break,
            Some((group, artifact, version)) => find_pom(repositories, &group, &artifact, &version)?,
        };
        poms.push(parse(path)?);
    }
    Ok(poms)
}

fn imports(
    repositories: &Repositories<'_>,
    chain: &Chain<'_>,
    level: usize,
    depth: usize,
) -> Result<Vec<PomDependency>, Failure> {
    chain.imports(level).try_fold(Vec::new(), |mut imported, bom| {
        let path = find_pom(repositories, &bom.group, &bom.artifact, &bom.version)?;
        if depth >= PARENT_DEPTH {
            return Err(Failure::Cycle { path });
        }
        let poms = read_chain(repositories, path)?;
        Chain::new(&poms)
            .managed(0, &mut |chain, level| imports(repositories, chain, level, depth + 1))?
            .into_iter()
            .for_each(|declared| first_wins(&mut imported, declared));
        Ok(imported)
    })
}

fn find_pom(repositories: &Repositories<'_>, group: &str, artifact: &str, version: &str) -> Result<PathBuf, Failure> {
    let mut candidates = repositories
        .roots()
        .filter_map(|(_, root)| {
            root.ok()
                .and_then(|root| repository::pom(root, group, artifact, version))
        })
        .collect::<Vec<_>>();
    match candidates.iter().position(|candidate| candidate.is_file()) {
        Some(found) => Ok(candidates.swap_remove(found)),
        None => Err(Failure::NotFound {
            notation: format!("{group}{MODULE_SEPARATOR}{artifact}{MODULE_SEPARATOR}{version}"),
            locations: candidates,
        }),
    }
}

fn parse(path: PathBuf) -> Result<Pom, Failure> {
    let parsed = fs::read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| Pom::parse(&text));
    parsed.map_err(|message| Failure::Pom { path, message })
}

fn dependency(declared: PomDependency) -> Dependency {
    let PomDependency {
        group,
        artifact,
        version,
        kind,
        classifier,
        exclusions,
        ..
    } = declared;
    let artifact_named = classifier.is_some() || kind != JAR_EXTENSION;
    let classifier = classifier.or_else(|| {
        TYPE_CLASSIFIERS
            .iter()
            .find(|(known, _)| *known == kind)
            .map(|(_, classifier)| (*classifier).to_owned())
    });
    let extension = if JAR_TYPES.contains(&kind.as_str()) {
        JAR_EXTENSION.to_owned()
    } else {
        kind
    };
    let selector = MAVEN_SELECTORS
        .iter()
        .find(|(maven, _)| *maven == version)
        .map_or(version, |(_, selector)| (*selector).to_owned());
    Dependency {
        group,
        artifact,
        selector,
        classifier: classifier.filter(|_| artifact_named),
        extension: artifact_named.then_some(extension),
        exclusions,
    }
}
