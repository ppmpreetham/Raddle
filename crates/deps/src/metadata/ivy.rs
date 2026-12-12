mod conf;
mod parent;
mod read;
mod variant;

use std::{borrow::Cow, path::Path};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use roxmltree::{Document, Node};

use conf::Context;
use error::IvyError;
use parent::Merge;
use read::{Configurations, IvyDependency};
use variant::Module;

use super::{
    Broken, Failure, Repositories, config,
    config::{IVY_DESCRIPTOR, IVY_EXTENSION, IVY_INCLUDE_LOCATION, PARENT_DEPTH},
    described, descriptor,
    descriptor::Metadata,
    error, read_in, repository, version,
};

struct Level<'d> {
    root: Node<'d, 'd>,
    merge: Merge,
    included: &'d [Node<'d, 'd>],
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
    scratch: &'d Bump,
    levels: &[Level<'d>],
    configurations: &[Configurations<'d>],
    group: &'d str,
) -> Result<ArenaVec<'d, IvyDependency<'d>>, IvyError<'d>> {
    let mut all = match levels {
        [level, parents @ ..] if level.merge.dependencies && !parents.is_empty() => {
            dependencies(scratch, parents, &configurations[1..], group)?
        }
        _ => ArenaVec::new_in(scratch),
    };
    let own = configurations[0];
    let context = Context {
        arena: scratch,
        confs: own.confs,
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

fn parse<'a, 'd>(
    arena: &'a Bump,
    scratch: &'d Bump,
    (documents, included): (&'d [Document<'a>], &'d [(usize, Document<'a>)]),
    repository: usize,
    (group, version): (&'a str, &'a str),
) -> Result<&'a Metadata<'a>, IvyError<'d>> {
    let levels = documents.iter().enumerate().map(|(index, document)| {
        let root = document.root_element();
        let merge = parent::extends(root).map_or_else(Merge::default, |extends| extends.merge);
        let included = included
            .iter()
            .filter(|&&(level, _)| level == index)
            .map(|(_, document)| document.root_element());
        Level {
            root,
            merge,
            included: ArenaVec::from_iter_in(included, scratch).into_bump_slice(),
        }
    });
    let levels = ArenaVec::from_iter_in(levels, scratch).into_bump_slice();
    let root = levels[0].root;
    let info = read::element(root, "info").ok_or(IvyError::Info)?;
    let mut configurations = ArenaVec::with_capacity_in(levels.len(), scratch);
    for level in levels.iter().rev() {
        let inherited = match configurations.last() {
            Some(&Configurations { confs, .. }) if level.merge.configurations => confs,
            _ => &[],
        };
        configurations.push(read::configurations(scratch, level.root, inherited, level.included));
    }
    configurations.reverse();
    let own = configurations[0];
    let module = info.attribute("module").unwrap_or_default();
    let names = ArenaVec::from_iter_in(own.confs.iter().map(|conf| conf.name), scratch).into_bump_slice();
    let excludes = read::element(root, "dependencies")
        .into_iter()
        .flat_map(|section| read::elements(section, "exclude"))
        .map(|node| read::exclude(scratch, node));
    let module = Module {
        version,
        published: read::published(scratch, root, module, names),
        dependencies: dependencies(scratch, levels, &configurations, group)?.into_bump_slice(),
        excludes: ArenaVec::from_iter_in(excludes, scratch).into_bump_slice(),
        confs: own.confs,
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
        attributes: &[],
        snapshot: None,
        variants: ArenaVec::from_iter_in(variants, arena).into_bump_slice(),
    }))
}

pub fn read<'a>(
    repositories: &Repositories<'_>,
    arena: &'a Bump,
    (index, path): (usize, &Path),
    (group, name, version): (&str, &str, &str),
) -> Result<&'a Metadata<'a>, Failure> {
    let failed = |message: String| {
        Failure::Broken(Broken::IvyFile {
            path: path.to_path_buf(),
            message,
        })
    };
    let scratch = Bump::new();
    let text = read_in(arena, path).map_err(|error| failed(error.to_string()))?;
    let document = Document::parse(text).map_err(|error| failed(error.to_string()))?;
    let mut documents = ArenaVec::with_capacity_in(PARENT_DEPTH, &scratch);
    documents.push(document);
    let file = format_args!("{IVY_DESCRIPTOR}-{version}.{IVY_EXTENSION}");
    let mut descriptors = ArenaVec::from_iter_in(described(arena, (group, name, version), file, path), arena);
    let mut bases = ArenaVec::with_capacity_in(PARENT_DEPTH, &scratch);
    let mut base = Cow::Borrowed(path);
    while let Some(last) = documents.last()
        && documents.len() < PARENT_DEPTH
        && let Some(extends) = parent::extends(last.root_element())
    {
        let (document, parent, fetched) =
            extends
                .load(arena, repositories, &base)
                .map_err(|failure| match failure {
                    Failure::Local(message) => failed(message),
                    other => other,
                })?;
        if fetched {
            let coordinates = (extends.organisation, extends.module, extends.revision);
            let file = format_args!("{IVY_DESCRIPTOR}-{}.{IVY_EXTENSION}", extends.revision);
            descriptors.extend(described(arena, coordinates, file, &parent));
        }
        documents.push(document);
        bases.push(base);
        base = Cow::Owned(parent);
    }
    bases.push(base);
    let mut included = ArenaVec::new_in(&scratch);
    for (level, (document, base)) in documents.iter().zip(&bases).enumerate() {
        for file in read::includes(document.root_element()) {
            let file = file.ok_or_else(|| failed(IVY_INCLUDE_LOCATION.to_owned()))?;
            let path = base
                .parent()
                .map_or_else(|| Path::new(file).to_path_buf(), |dir| dir.join(file));
            let text = read_in(arena, &path).map_err(|error| failed(error.to_string()))?;
            included.push((level, Document::parse(text).map_err(|error| failed(error.to_string()))?));
        }
    }
    let coordinates = (&*arena.alloc_str(group), &*arena.alloc_str(version));
    let metadata = parse(arena, &scratch, (&documents, &included), index, coordinates)
        .map_err(|error| failed(error.to_string()))?;
    Ok(arena.alloc(Metadata {
        descriptors: descriptors.into_bump_slice(),
        attributes: &[],
        ..*metadata
    }))
}
