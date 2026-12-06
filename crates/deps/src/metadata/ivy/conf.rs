use super::config::{
    IVY_ARROW, IVY_CONF_SEPARATOR, IVY_DEFAULT_MAPPING, IVY_LIST_SEPARATOR, IVY_PRIVATE_WILDCARD, IVY_PUBLIC_WILDCARD,
    WILDCARD,
};

#[derive(Debug)]
pub struct Conf<'d> {
    pub name: &'d str,
    pub visible: bool,
    pub extends: Vec<&'d str>,
    pub transitive: bool,
}

pub type Mapping<'d> = Vec<(&'d str, &'d str)>;

#[derive(Clone, Copy)]
pub struct Context<'d> {
    pub confs: &'d [Conf<'d>],
    pub default_mapping: Option<&'d str>,
    pub default_conf_value: Option<&'d str>,
    pub mapping_override: bool,
    pub organisation: &'d str,
    pub module: &'d str,
}

impl<'d> Context<'d> {
    pub fn default_conf(&self) -> &'d str {
        self.default_conf_value
            .unwrap_or_else(|| self.default_mapping.unwrap_or(IVY_DEFAULT_MAPPING))
    }
}

pub fn add<'d>(mapping: &mut Mapping<'d>, from: &'d str, to: &'d str) {
    if !mapping.contains(&(from, to)) {
        mapping.push((from, to));
    }
}

fn condition<'d>(conf: &'d str, context: &Context<'_>) -> Option<&'d str> {
    let Some(rest) = conf.strip_prefix('[') else {
        return Some(conf);
    };
    let end = rest.find(']')?;
    let condition = &rest[..end];
    let (left, right, negated) = if let Some((left, right)) = condition.split_once("!=") {
        (left, right, true)
    } else {
        let (left, right) = condition.split_once('=')?;
        (left, right, false)
    };
    let value = match left.trim() {
        "org" | "organization" | "organisation" => context.organisation,
        "module" => context.module,
        _ => "",
    };
    ((value == right.trim()) != negated).then(|| &rest[end + 1..])
}

pub fn parse<'d>(spec: &'d str, context: &Context<'d>, mapping: &mut Mapping<'d>) {
    parse_with(spec, context, context.default_mapping.is_some(), true, mapping);
}

fn parse_with<'d>(spec: &'d str, context: &Context<'d>, guess: bool, conditions: bool, mapping: &mut Mapping<'d>) {
    let parts = spec.split(IVY_CONF_SEPARATOR).collect::<Vec<_>>();
    parse_parts(&parts, context, guess, conditions, mapping);
}

fn parse_parts<'d>(parts: &[&'d str], context: &Context<'d>, guess: bool, conditions: bool, mapping: &mut Mapping<'d>) {
    let resolve = |conf: &'d str| {
        if conditions {
            condition(conf, context)
        } else {
            Some(conf)
        }
    };
    let mut defaults = Mapping::new();
    if guess && let Some(default) = context.default_mapping {
        parse_with(default, context, false, false, &mut defaults);
    }
    for part in parts {
        let mut operands = part.split(IVY_ARROW);
        let (Some(left), right, None) = (operands.next(), operands.next(), operands.next()) else {
            continue;
        };
        for module in left.split(IVY_LIST_SEPARATOR).map(str::trim) {
            let targets = match right {
                Some(right) => right.split(IVY_LIST_SEPARATOR).map(str::trim).collect::<Vec<_>>(),
                None => defaults
                    .iter()
                    .filter(|(from, _)| *from == module)
                    .map(|&(_, target)| target.trim())
                    .collect(),
            };
            if right.is_none() && targets.is_empty() {
                add(mapping, module, module);
            }
            targets
                .into_iter()
                .filter_map(resolve)
                .for_each(|target| add(mapping, module, target));
        }
    }
    if context.mapping_override {
        parts.iter().for_each(|part| extending(part, context, guess, mapping));
    }
}

fn extending<'d>(conf: &str, context: &Context<'d>, guess: bool, mapping: &mut Mapping<'d>) {
    let extended = context
        .confs
        .iter()
        .filter(|candidate| candidate.extends.contains(&conf))
        .map(|candidate| candidate.name)
        .collect::<Vec<_>>();
    extended
        .iter()
        .for_each(|name| extending(name, context, guess, mapping));
    if !extended.is_empty() {
        parse_parts(&extended, context, guess, true, mapping);
    }
}

pub fn replace_wildcards(confs: &mut [Conf<'_>]) {
    let names = confs.iter().map(|conf| (conf.name, conf.visible)).collect::<Vec<_>>();
    confs.iter_mut().for_each(|conf| {
        let own = conf.name;
        let pick = |visible: Option<bool>| {
            names
                .iter()
                .filter(move |&&(name, public)| name != own && visible.is_none_or(|visible| visible == public))
                .map(|&(name, _)| name)
        };
        conf.extends = std::mem::take(&mut conf.extends)
            .into_iter()
            .flat_map(|parent| match parent {
                WILDCARD => pick(None).collect(),
                IVY_PUBLIC_WILDCARD => pick(Some(true)).collect(),
                IVY_PRIVATE_WILDCARD => pick(Some(false)).collect(),
                _ => vec![parent],
            })
            .collect();
    });
}

pub fn hierarchy<'d>(confs: &[Conf<'d>], name: &'d str, out: &mut Vec<&'d str>) {
    if out.contains(&name) {
        return;
    }
    out.push(name);
    if let Some(conf) = confs.iter().find(|conf| conf.name == name) {
        conf.extends.iter().for_each(|parent| hierarchy(confs, parent, out));
    }
}
