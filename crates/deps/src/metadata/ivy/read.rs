use roxmltree::Node;

use super::{
    conf::{self, Conf, Context, Mapping},
    config::{IVY_DEFAULT_CONF, IVY_LIST_SEPARATOR, JAR_EXTENSION, WILDCARD},
    descriptor::Exclude,
};

pub type Scoped<'d, T> = (T, Vec<&'d str>);

pub struct IvyDependency<'d> {
    pub group: &'d str,
    pub name: &'d str,
    pub revision: &'d str,
    pub force: bool,
    pub changing: bool,
    pub transitive: bool,
    pub mapping: Mapping<'d>,
    pub excludes: Vec<Scoped<'d, Exclude<'d>>>,
    pub artifacts: Vec<Scoped<'d, (Option<&'d str>, &'d str)>>,
}

pub struct Published<'d> {
    pub name: &'d str,
    pub kind: &'d str,
    pub ext: &'d str,
    pub classifier: Option<&'d str>,
    pub confs: Vec<&'d str>,
}

pub struct Configurations<'d> {
    pub confs: Vec<Conf<'d>>,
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

pub fn configurations<'d>(root: Node<'d, '_>, mut confs: Vec<Conf<'d>>) -> Configurations<'d> {
    let section = element(root, "configurations");
    let own = section.into_iter().flat_map(|section| {
        elements(section, "conf").filter_map(|conf| {
            Some(Conf {
                name: conf.attribute("name")?,
                visible: conf
                    .attribute("visibility")
                    .is_none_or(|visibility| visibility == "public"),
                extends: conf
                    .attribute("extends")
                    .map_or_else(Vec::new, |extends| list(extends).collect()),
                transitive: flag(conf, "transitive", true),
            })
        })
    });
    own.for_each(|conf| match confs.iter_mut().find(|known| known.name == conf.name) {
        Some(known) => *known = conf,
        None => confs.push(conf),
    });
    if confs.is_empty() {
        confs.push(Conf {
            name: IVY_DEFAULT_CONF,
            visible: true,
            extends: Vec::new(),
            transitive: true,
        });
    }
    conf::replace_wildcards(&mut confs);
    let dependencies = element(root, "dependencies");
    let attribute = |name: &str| {
        dependencies
            .and_then(|section| section.attribute(name))
            .or_else(|| section.and_then(|section| section.attribute(name)))
    };
    let mapping_override =
        |section: Option<Node<'_, '_>>| section.is_some_and(|section| flag(section, "confmappingoverride", false));
    Configurations {
        default_conf: attribute("defaultconf"),
        default_mapping: attribute("defaultconfmapping"),
        mapping_override: mapping_override(dependencies) || mapping_override(section),
        confs,
    }
}

pub fn published<'d>(root: Node<'d, '_>, module: &'d str, all: &[&'d str]) -> Vec<Published<'d>> {
    let Some(publications) = element(root, "publications") else {
        return vec![Published {
            name: module,
            kind: JAR_EXTENSION,
            ext: JAR_EXTENSION,
            classifier: None,
            confs: all.to_vec(),
        }];
    };
    let defaults = publications.attribute("defaultconf");
    elements(publications, "artifact")
        .map(|artifact| {
            let kind = artifact.attribute("type").unwrap_or(JAR_EXTENSION);
            let mut confs = artifact.attribute("conf").map_or_else(Vec::new, |confs| {
                if confs == WILDCARD {
                    all.to_vec()
                } else {
                    list(confs).collect()
                }
            });
            confs.extend(elements(artifact, "conf").filter_map(|conf| conf.attribute("name")));
            if confs.is_empty() {
                confs = defaults.map_or_else(|| all.to_vec(), |defaults| list(defaults).collect());
            }
            Published {
                name: artifact.attribute("name").unwrap_or(module),
                kind,
                ext: artifact.attribute("ext").unwrap_or(kind),
                classifier: classifier(artifact),
                confs,
            }
        })
        .collect()
}

fn scope<'d>(node: Node<'d, '_>) -> Vec<&'d str> {
    let mut confs = node
        .attribute("conf")
        .map_or_else(Vec::new, |confs| list(confs).collect());
    confs.extend(elements(node, "conf").filter_map(|conf| conf.attribute("name")));
    confs
}

pub fn exclude<'d>(node: Node<'d, '_>) -> Scoped<'d, Exclude<'d>> {
    let named = |name: &str| node.attribute(name).filter(|value| *value != WILDCARD);
    let exclude = Exclude {
        group: named("org"),
        module: named("module"),
    };
    (exclude, scope(node))
}

fn mapping<'d>(node: Node<'d, '_>, context: &Context<'d>) -> Result<Mapping<'d>, String> {
    let mut mapping = Mapping::new();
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
    Ok(mapping)
}

pub fn dependency<'d>(node: Node<'d, '_>, context: &Context<'d>) -> Result<Option<IvyDependency<'d>>, String> {
    let Some(name) = node.attribute("name") else {
        return Ok(None);
    };
    let group = node.attribute("org").unwrap_or(context.organisation);
    let context = Context {
        organisation: group,
        module: name,
        revision: node.attribute("rev"),
        ..*context
    };
    Ok(Some(IvyDependency {
        group,
        name,
        revision: node.attribute("rev").unwrap_or_default(),
        force: flag(node, "force", false),
        changing: flag(node, "changing", false),
        transitive: flag(node, "transitive", true),
        mapping: mapping(node, &context)?,
        excludes: elements(node, "exclude").map(exclude).collect(),
        artifacts: elements(node, "artifact")
            .map(|artifact| {
                let kind = artifact.attribute("type").unwrap_or(JAR_EXTENSION);
                let ext = artifact.attribute("ext").unwrap_or(kind);
                ((classifier(artifact), ext), scope(artifact))
            })
            .collect(),
    }))
}
