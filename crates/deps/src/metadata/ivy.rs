mod conf;
mod read;
mod variant;

use std::{fs, path::Path};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use roxmltree::Document;

use conf::Context;
use variant::Module;

use super::{Failure, config, descriptor, descriptor::Metadata, version};

fn parse<'a>(
    arena: &'a Bump,
    text: &str,
    repository: usize,
    (group, version): (&'a str, &'a str),
) -> Result<&'a Metadata<'a>, String> {
    let document = Document::parse(text).map_err(|error| error.to_string())?;
    let root = document.root_element();
    let info = read::element(root, "info").ok_or_else(|| "missing info element".to_owned())?;
    let organisation = info.attribute("organisation").unwrap_or(group);
    let module = info.attribute("module").unwrap_or_default();
    let configurations = read::configurations(root);
    let context = Context {
        confs: &configurations.confs,
        default_mapping: configurations.default_mapping,
        default_conf_value: configurations.default_conf,
        mapping_override: configurations.mapping_override,
        organisation,
        module,
        revision: None,
    };
    let names = configurations.confs.iter().map(|conf| conf.name).collect::<Vec<_>>();
    let section = read::element(root, "dependencies");
    let rules = |name| {
        section
            .into_iter()
            .flat_map(move |section| read::elements(section, name))
    };
    let module = Module {
        version,
        published: read::published(root, module, &names),
        dependencies: rules("dependency")
            .filter_map(|node| read::dependency(node, &context).transpose())
            .collect::<Result<_, _>>()?,
        excludes: rules("exclude").map(read::exclude).collect(),
        confs: &configurations.confs,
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
        variants: ArenaVec::from_iter_in(variants, arena).into_bump_slice(),
    }))
}

pub fn read<'a>(
    arena: &'a Bump,
    path: &Path,
    repository: usize,
    (group, version): (&str, &str),
) -> Result<&'a Metadata<'a>, Failure> {
    let failed = |message: String| Failure::IvyFile {
        path: path.to_path_buf(),
        message,
    };
    let text = fs::read_to_string(path).map_err(|error| failed(error.to_string()))?;
    parse(
        arena,
        &text,
        repository,
        (arena.alloc_str(group), arena.alloc_str(version)),
    )
    .map_err(failed)
}
