mod conf;
mod parent;
mod read;
mod variant;

use std::{borrow::Cow, fs, path::Path};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use roxmltree::{Document, Node};

use conf::Context;
use parent::Merge;
use read::{Configurations, IvyDependency};
use variant::Module;

use super::{
    Failure, Location, Repositories, config,
    config::{IVY_DESCRIPTOR, IVY_EXTENSION, PARENT_DEPTH},
    described, descriptor,
    descriptor::Metadata,
    repository, version,
};

struct Level<'d> {
    root: Node<'d, 'd>,
    merge: Merge,
}

fn configurations<'d>(levels: &[Level<'d>]) -> Configurations<'d> {
    let inherited = match levels {
        [level, parents @ ..] if level.merge.configurations && !parents.is_empty() => configurations(parents).confs,
        _ => Vec::new(),
    };
    read::configurations(levels[0].root, inherited)
}

fn organisation<'d>(levels: &[Level<'d>], group: &'d str) -> &'d str {
    let own = read::element(levels[0].root, "info").and_then(|info| info.attribute("organisation"));
    match (own, levels) {
        (Some(own), _) => own,
        (None, [level, parents @ ..]) if level.merge.info && !parents.is_empty() => organisation(parents, group),
        (None, _) => group,
    }
}

fn dependencies<'d>(
    levels: &[Level<'d>],
    configurations: &'d [Configurations<'d>],
    group: &'d str,
) -> Result<Vec<IvyDependency<'d>>, String> {
    let mut all = match levels {
        [level, parents @ ..] if level.merge.dependencies && !parents.is_empty() => {
            dependencies(parents, &configurations[1..], group)?
        }
        _ => Vec::new(),
    };
    let own = &configurations[0];
    let context = Context {
        confs: &own.confs,
        default_mapping: own.default_mapping,
        default_conf_value: own.default_conf,
        mapping_override: own.mapping_override,
        organisation: organisation(levels, group),
        module: read::element(levels[0].root, "info")
            .and_then(|info| info.attribute("module"))
            .unwrap_or_default(),
        revision: None,
    };
    let section = read::element(levels[0].root, "dependencies");
    for node in section
        .into_iter()
        .flat_map(|section| read::elements(section, "dependency"))
    {
        all.extend(read::dependency(node, &context)?);
    }
    Ok(all)
}

fn parse<'a>(
    arena: &'a Bump,
    texts: &[&str],
    repository: usize,
    (group, version): (&'a str, &'a str),
) -> Result<&'a Metadata<'a>, String> {
    let documents = texts
        .iter()
        .map(|text| Document::parse(text))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let levels = documents
        .iter()
        .map(|document| {
            let root = document.root_element();
            let merge = parent::extends(root).map_or_else(Merge::default, |extends| extends.merge);
            Level { root, merge }
        })
        .collect::<Vec<_>>();
    let root = levels[0].root;
    let info = read::element(root, "info").ok_or_else(|| "missing info element".to_owned())?;
    let configurations = (0..levels.len())
        .map(|index| configurations(&levels[index..]))
        .collect::<Vec<_>>();
    let module = info.attribute("module").unwrap_or_default();
    let names = configurations[0].confs.iter().map(|conf| conf.name).collect::<Vec<_>>();
    let section = read::element(root, "dependencies");
    let module = Module {
        version,
        published: read::published(root, module, &names),
        dependencies: dependencies(&levels, &configurations, group)?,
        excludes: section
            .into_iter()
            .flat_map(|section| read::elements(section, "exclude"))
            .map(read::exclude)
            .collect(),
        confs: &configurations[0].confs,
    };
    let variants = module.confs.iter().map(|conf| module.variant(arena, conf));
    Ok(arena.alloc(Metadata {
        repository,
        changing: false,
        status: arena.alloc_str(info.attribute("status").unwrap_or(config::INTEGRATION_STATUS)),
        status_scheme: &config::DEFAULT_STATUS_SCHEME,
        packaging: config::JAR_EXTENSION,
        dependencies: &[],
        capabilities: &[],
        files: None,
        maven: None,
        relocated: false,
        descriptors: &[],
        variants: ArenaVec::from_iter_in(variants, arena).into_bump_slice(),
    }))
}

pub fn read<'a>(
    repositories: &Repositories<'_>,
    arena: &'a Bump,
    (index, path): (usize, &Path),
    (group, name, version): (&str, &str, &str),
) -> Result<&'a Metadata<'a>, Failure> {
    let failed = |message: String| Failure::IvyFile {
        path: path.to_path_buf(),
        message,
    };
    let text = fs::read_to_string(path).map_err(|error| failed(error.to_string()))?;
    let mut texts = vec![&*arena.alloc_str(&text)];
    let file = format_args!("{IVY_DESCRIPTOR}-{version}.{IVY_EXTENSION}");
    let mut descriptors = ArenaVec::from_iter_in(described(arena, (group, name, version), file, path), arena);
    let mut base = Cow::Borrowed(path);
    while texts.len() < PARENT_DEPTH {
        let document = Document::parse(texts[texts.len() - 1]).map_err(|error| failed(error.to_string()))?;
        let Some(extends) = parent::extends(document.root_element()) else {
            break;
        };
        let (text, parent, fetched) = extends.load(repositories, &base).map_err(|failure| match failure {
            Failure::Local(message) => failed(message),
            other => other,
        })?;
        texts.push(arena.alloc_str(&text));
        let coordinates = (extends.organisation, extends.module, extends.revision);
        if fetched {
            let file = format_args!("{IVY_DESCRIPTOR}-{}.{IVY_EXTENSION}", extends.revision);
            descriptors.extend(described(arena, coordinates, file, &parent));
        }
        base = Cow::Owned(parent);
    }
    let metadata = parse(arena, &texts, index, (arena.alloc_str(group), arena.alloc_str(version))).map_err(failed)?;
    Ok(arena.alloc(Metadata {
        descriptors: descriptors.into_bump_slice(),
        ..*metadata
    }))
}
