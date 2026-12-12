use std::iter;

use bumpalo::{Bump, collections::Vec as ArenaVec};
use roxmltree::Node;

use super::{
    conf::{self, Conf, Context, Mapping},
    config::{IVY_DEFAULT_CONF, IVY_LIST_SEPARATOR, JAR_EXTENSION, WILDCARD},
    descriptor::{Exclude, IvyArtifact},
    error::IvyError,
};

pub type Scoped<'d, T> = (T, &'d [&'d str]);

pub struct IvyDependency<'d> {
    pub group: &'d str,
    pub name: &'d str,
    pub revision: &'d str,
    pub force: bool,
    pub changing: bool,
    pub transitive: bool,
    pub mapping: &'d [(&'d str, &'d str)],
    pub excludes: &'d [Scoped<'d, Exclude<'d>>],
    pub artifacts: &'d [Scoped<'d, IvyArtifact<'d>>],
}

pub struct Published<'d> {
    pub name: &'d str,
    pub kind: &'d str,
    pub ext: &'d str,
    pub classifier: Option<&'d str>,
    pub confs: &'d [&'d str],
}

#[derive(Clone, Copy)]
pub struct Configurations<'d> {
    pub confs: &'d [Conf<'d>],
    pub default_conf: Option<&'d str>,
    pub default_mapping: Option<&'d str>,
    pub mapping_override: bool,
}

pub fn element<'d, 'i>(node: Node<'d, 'i>, name: &str) -> Option<Node<'d, 'i>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

pub fn elements<'d, 'i>(node: Node<'d, 'i>, name: &'static str) -> impl Iterator<Item = Node<'d, 'i>> {
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

pub fn flag(node: Node<'_, '_>, name: &str, default: bool) -> bool {
    node.attribute(name)
        .map_or(default, |value| value.eq_ignore_ascii_case("true"))
}

fn list(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(IVY_LIST_SEPARATOR)
        .map(str::trim)
        .filter(|part| !part.is_empty())
}

fn classifier<'d>(node: Node<'d, '_>) -> Option<&'d str> {
    node.attributes()
        .find(|attribute| attribute.name() == "classifier")
        .map(|attribute| attribute.value())
}

fn listed<'d>(arena: &'d Bump, value: Option<&'d str>) -> &'d [&'d str] {
    value.map_or(&[][..], |value| {
        ArenaVec::from_iter_in(list(value), arena).into_bump_slice()
    })
}

pub fn configurations<'d>(
    arena: &'d Bump,
    root: Node<'d, '_>,
    inherited: &'d [Conf<'d>],
    included: &[Node<'d, '_>],
) -> Configurations<'d> {
    let section = element(root, "configurations");
    let sections = || {
        section.into_iter().chain(included.iter().filter_map(|&root| {
            if root.has_tag_name("configurations") {
                Some(root)
            } else {
                element(root, "configurations")
            }
        }))
    };
    let own = sections().flat_map(|section| {
        elements(section, "conf").filter_map(|conf| {
            Some(Conf {
                name: conf.attribute("name")?,
                visible: conf
                    .attribute("visibility")
                    .is_none_or(|visibility| visibility == "public"),
                extends: listed(arena, conf.attribute("extends")),
                transitive: flag(conf, "transitive", true),
            })
        })
    });
    let mut confs = ArenaVec::from_iter_in(inherited.iter().copied(), arena);
    own.for_each(|conf| match confs.iter_mut().find(|known| known.name == conf.name) {
        Some(known) => *known = conf,
        None => confs.push(conf),
    });
    if confs.is_empty() {
        confs.push(Conf {
            name: IVY_DEFAULT_CONF,
            visible: true,
            extends: &[],
            transitive: true,
        });
    }
    let dependencies = element(root, "dependencies");
    let attribute = |name: &str| {
        dependencies
            .and_then(|section| section.attribute(name))
            .or_else(|| sections().filter_map(|section| section.attribute(name)).next_back())
    };
    let mapping_override = |section: Node<'_, '_>| flag(section, "confmappingoverride", false);
    Configurations {
        default_conf: attribute("defaultconf"),
        default_mapping: attribute("defaultconfmapping"),
        mapping_override: dependencies.into_iter().chain(sections()).any(mapping_override),
        confs: conf::replace_wildcards(arena, confs.into_bump_slice()),
    }
}

pub fn published<'d>(arena: &'d Bump, root: Node<'d, '_>, module: &'d str, all: &'d [&'d str]) -> &'d [Published<'d>] {
    let Some(publications) = element(root, "publications") else {
        let default = Published {
            name: module,
            kind: JAR_EXTENSION,
            ext: JAR_EXTENSION,
            classifier: None,
            confs: all,
        };
        return ArenaVec::from_iter_in(iter::once(default), arena).into_bump_slice();
    };
    let defaults = publications.attribute("defaultconf");
    let artifacts = elements(publications, "artifact").map(|artifact| {
        let kind = artifact.attribute("type").unwrap_or(JAR_EXTENSION);
        let mut confs = ArenaVec::new_in(arena);
        match artifact.attribute("conf") {
            Some(WILDCARD) => confs.extend_from_slice(all),
            Some(listed) => confs.extend(list(listed)),
            None => {}
        }
        confs.extend(elements(artifact, "conf").filter_map(|conf| conf.attribute("name")));
        let confs = if confs.is_empty() {
            defaults.map_or(all, |defaults| listed(arena, Some(defaults)))
        } else {
            confs.into_bump_slice()
        };
        Published {
            name: artifact.attribute("name").unwrap_or(module),
            kind,
            ext: artifact.attribute("ext").unwrap_or(kind),
            classifier: classifier(artifact),
            confs,
        }
    });
    ArenaVec::from_iter_in(artifacts, arena).into_bump_slice()
}

fn scope<'d>(arena: &'d Bump, node: Node<'d, '_>) -> &'d [&'d str] {
    let named = elements(node, "conf").filter_map(|conf| conf.attribute("name"));
    let listed = node.attribute("conf").into_iter().flat_map(list);
    ArenaVec::from_iter_in(listed.chain(named), arena).into_bump_slice()
}

pub fn exclude<'d>(arena: &'d Bump, node: Node<'d, '_>) -> Scoped<'d, Exclude<'d>> {
    let named = |name: &str| node.attribute(name).filter(|value| *value != WILDCARD);
    let exclude = Exclude {
        group: named("org"),
        module: named("module"),
    };
    (exclude, scope(arena, node))
}

fn mapping<'d>(node: Node<'d, '_>, context: &Context<'d>) -> Result<&'d [(&'d str, &'d str)], IvyError<'d>> {
    let mut mapping = Mapping::new_in(context.arena);
    if let Some(confs) = node.attribute("conf").filter(|confs| !confs.is_empty()) {
        conf::parse(confs, context, &mut mapping)?;
    }
    elements(node, "conf").for_each(|conf| {
        let Some(from) = conf.attribute("name") else {
            return;
        };
        let mapped = conf.attribute("mapped").into_iter().flat_map(list);
        let nested = elements(conf, "mapped").filter_map(|mapped| mapped.attribute("name"));
        mapped
            .chain(nested)
            .for_each(|target| conf::add(&mut mapping, from, target));
    });
    if mapping.is_empty() {
        conf::parse(context.default_conf(), context, &mut mapping)?;
    }
    Ok(mapping.into_bump_slice())
}

pub fn dependency<'d>(node: Node<'d, '_>, context: &Context<'d>) -> Result<Option<IvyDependency<'d>>, IvyError<'d>> {
    let Some(name) = node.attribute("name") else {
        return Ok(None);
    };
    let arena = context.arena;
    let group = node.attribute("org").unwrap_or(context.organisation);
    let context = Context {
        organisation: group,
        module: name,
        revision: node.attribute("rev"),
        ..*context
    };
    let artifacts = elements(node, "artifact").map(|artifact| {
        let kind = artifact.attribute("type").unwrap_or(JAR_EXTENSION);
        let ivy = IvyArtifact {
            name: artifact
                .attribute("name")
                .or_else(|| artifact.attribute("artifact"))
                .unwrap_or(name),
            kind,
            ext: artifact.attribute("ext").unwrap_or(kind),
            classifier: classifier(artifact),
        };
        (ivy, scope(arena, artifact))
    });
    Ok(Some(IvyDependency {
        group,
        name,
        revision: node.attribute("rev").unwrap_or_default(),
        force: flag(node, "force", false),
        changing: flag(node, "changing", false),
        transitive: flag(node, "transitive", true),
        mapping: mapping(node, &context)?,
        excludes: ArenaVec::from_iter_in(elements(node, "exclude").map(|node| exclude(arena, node)), arena)
            .into_bump_slice(),
        artifacts: ArenaVec::from_iter_in(artifacts, arena).into_bump_slice(),
    }))
}

pub fn includes<'d>(root: Node<'d, '_>) -> impl Iterator<Item = Option<&'d str>> {
    element(root, "configurations")
        .into_iter()
        .flat_map(|section| elements(section, "include"))
        .map(|include| include.attribute("file").or_else(|| include.attribute("url")))
}
