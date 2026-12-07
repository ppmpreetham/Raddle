use std::{fs, path::PathBuf};

use bumpalo::{Bump, collections::Vec as ArenaVec};

use super::{
    Coordinates, DEFAULT_STATUS_SCHEME, Dependency, Failure, INTEGRATION_STATUS, MODULE_SEPARATOR, Metadata, Options,
    PARENT_DEPTH, POM_EXTENSION, RELEASE_STATUS, RUNTIME_SCOPES, Repositories, Requested, SNAPSHOT_MARKER,
    SNAPSHOT_SUFFIX, Target,
    pom::{self, Chain, Pom, PomDependency, first_wins},
    repository,
};

pub fn maven_status(version: &str) -> &'static str {
    if version.ends_with(SNAPSHOT_MARKER) {
        INTEGRATION_STATUS
    } else {
        RELEASE_STATUS
    }
}

pub fn pom<'a>(
    repositories: &Repositories<'_>,
    arena: &'a Bump,
    repository: usize,
    path: PathBuf,
    depth: usize,
) -> Result<&'a Metadata<'a>, Failure> {
    if depth >= PARENT_DEPTH {
        return Err(Failure::Cycle { path });
    }
    let poms = read_chain(repositories, path)?;
    let chain = Chain::new(&poms);
    let (group, artifact, version) = chain.coordinates(0);
    if let Some((relocated_group, relocated_artifact, relocated_version)) = chain.relocation() {
        if relocated_group == group && relocated_artifact == artifact {
            let path = find_pom(repositories, &relocated_group, &relocated_artifact, &relocated_version)?;
            let relocated = pom(repositories, arena, repository, path, depth + 1)?;
            return Ok(arena.alloc(Metadata {
                repository: relocated.repository,
                changing: relocated.changing,
                status: relocated.status,
                status_scheme: relocated.status_scheme,
                packaging: POM_EXTENSION,
                dependencies: relocated.dependencies,
                capabilities: relocated.capabilities,
                files: relocated.files,
                maven: relocated.maven,
                relocated: true,
                variants: relocated.variants,
            }));
        }
        let relocation = Dependency {
            target: Target::Module {
                module: Coordinates {
                    group: arena.alloc_str(&relocated_group),
                    name: arena.alloc_str(&relocated_artifact),
                },
                version: Requested::Required(arena.alloc_str(&relocated_version)),
            },
            configuration: None,
            artifact: None,
            transitive: true,
            constraint: false,
            options: Options::default(),
            excludes: &[],
            attributes: &[],
        };
        return Ok(arena.alloc(Metadata {
            repository,
            changing: false,
            status: maven_status(version),
            status_scheme: &DEFAULT_STATUS_SCHEME,
            packaging: POM_EXTENSION,
            dependencies: arena.alloc_slice_copy(&[relocation]),
            capabilities: &[],
            files: None,
            maven: Some(arena.alloc_slice_copy(&[(relocation, RUNTIME_SCOPES[0])])),
            relocated: true,
            variants: &[],
        }));
    }
    let mut managed = chain.managed(0, &mut |chain, level| imports(repositories, chain, level, 0))?;
    let maven = pom::scoped(arena, &mut managed, chain.dependencies(0), (group, artifact));
    let dependencies = maven
        .iter()
        .filter(|(dependency, scope)| !dependency.constraint && RUNTIME_SCOPES.contains(scope))
        .map(|(dependency, _)| *dependency);
    Ok(arena.alloc(Metadata {
        repository,
        changing: version.ends_with(SNAPSHOT_SUFFIX),
        status: maven_status(version),
        status_scheme: &DEFAULT_STATUS_SCHEME,
        packaging: arena.alloc_str(&chain.packaging()),
        dependencies: ArenaVec::from_iter_in(dependencies, arena).into_bump_slice(),
        capabilities: &[],
        files: None,
        maven: Some(maven),
        relocated: false,
        variants: &[],
    }))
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
    let mut locations = Vec::new();
    for (index, root) in repositories.roots() {
        let Some(location) = root
            .ok()
            .and_then(|root| repository::pom(root, group, artifact, version))
        else {
            continue;
        };
        let notation = || format!("{group}{MODULE_SEPARATOR}{artifact}{MODULE_SEPARATOR}{version}");
        let fetched = repositories.fetch(index, &location, (group, artifact, version));
        if let Some(path) = fetched.map_err(|failure| failure.offline_version(notation))? {
            return Ok(path.into_owned());
        }
        locations.push(location);
    }
    Err(Failure::NotFound {
        notation: format!("{group}{MODULE_SEPARATOR}{artifact}{MODULE_SEPARATOR}{version}"),
        locations,
    })
}

fn parse(path: PathBuf) -> Result<Pom, Failure> {
    let parsed = fs::read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| Pom::parse(&text));
    parsed.map_err(|message| Failure::Pom { path, message })
}
