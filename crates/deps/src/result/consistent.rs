use bumpalo::Bump;
use raddle_model::{Build, ConfigurationId};

use super::{
    builder::{Resolution, Visit},
    descriptor::{Coordinates, Dependency, Options, Pin, Target},
    error::Failure,
    version::{Requested, Rich},
};

pub fn source(build: &Build, configuration: ConfigurationId) -> Result<Option<ConfigurationId>, Failure> {
    let configurations = build.configurations();
    let Some(source) = configurations.get(configuration).consistent_with() else {
        return Ok(None);
    };
    let display = |id| configurations.get(id).display(build.projects());
    if !configurations.get(source).is_resolvable() {
        return Err(Failure::Local(format!(
            "You can't use {} as a consistent resolution source for {} because it isn't a resolvable configuration.",
            display(source),
            display(configuration)
        )));
    }
    let mut chain = vec![configuration];
    let mut next = Some(source);
    while let Some(current) = next {
        if chain.contains(&current) {
            let names = chain
                .iter()
                .map(|&id| configurations.get(id).name())
                .collect::<Vec<_>>();
            return Err(Failure::Local(format!(
                "Cycle detected in consistent resolution sources: {} -> {}",
                names.join(" -> "),
                configurations.get(configuration).name()
            )));
        }
        chain.push(current);
        next = configurations.get(current).consistent_with();
    }
    Ok(Some(source))
}

pub fn constraints<'a>(
    build: &'a Build,
    arena: &'a Bump,
    (source, resolution): (ConfigurationId, &Resolution<'a>),
) -> &'a [Dependency<'a>] {
    let reason = bumpalo::format!(
        in arena,
        "version resolved in {} by consistent resolution",
        build.configurations().get(source).display(build.projects())
    )
    .into_bump_str();
    let mut seen: Vec<(Coordinates<'a>, &'a str)> = Vec::new();
    resolution.nodes().for_each(|(_, visit)| {
        if let Visit::Module { module, version, .. } | Visit::Variant { module, version, .. } = visit
            && !version.is_empty()
            && !seen.iter().any(|&(known, _)| known == module)
        {
            seen.push((module, version));
        }
    });
    arena.alloc_slice_fill_iter(seen.into_iter().map(|(module, version)| Dependency {
        target: Target::Module {
            module,
            version: Requested::Rich(arena.alloc(Rich {
                required: version,
                preferred: "",
                strict: version,
                rejected: &[],
            })),
        },
        configuration: None,
        artifact: None,
        transitive: false,
        constraint: true,
        options: Options {
            pin: Pin::Locked,
            reason: Some(reason),
            ..Options::default()
        },
        excludes: &[],
        attributes: &[],
        capabilities: &[],
    }))
}
