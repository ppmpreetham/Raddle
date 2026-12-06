use super::config::{
    IVY_ABSENT_REVISION, IVY_ALL_CONFS, IVY_ARROW, IVY_CONF_SEPARATOR, IVY_DEFAULT_MAPPING, IVY_LIST_SEPARATOR,
    IVY_PRIVATE_WILDCARD, IVY_PUBLIC_WILDCARD, WILDCARD,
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
    pub revision: Option<&'d str>,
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

impl Context<'_> {
    fn revision_id(&self) -> String {
        format!(
            "{}#{};{}",
            self.organisation,
            self.module,
            self.revision.unwrap_or(IVY_ABSENT_REVISION)
        )
    }

    fn invalid(&self, conf: &str) -> String {
        format!("invalid conf {conf} for dependency: {}", self.revision_id())
    }

    fn attribute(&self, name: &str) -> Option<&str> {
        match name {
            "organisation" => Some(self.organisation),
            "module" => Some(self.module),
            "revision" => self.revision,
            _ => None,
        }
    }
}

fn condition<'d>(conf: &'d str, context: &Context<'_>) -> Result<Option<&'d str>, String> {
    let Some(rest) = conf.strip_prefix('[') else {
        return Ok(Some(conf));
    };
    let (condition, mapped) = rest.split_once(']').ok_or_else(|| context.invalid(conf))?;
    let (left, right, negated) = if let Some((left, right)) = condition.split_once("!=") {
        (left, right, true)
    } else {
        let (left, right) = condition
            .split_once('=')
            .ok_or_else(|| format!("invalid conf {conf} for {}", context.revision_id()))?;
        (left, right, false)
    };
    let matched = context.attribute(left.trim()) == Some(right.trim());
    Ok((matched != negated).then_some(mapped))
}

fn dependency_configurations<'d>(mapping: &Mapping<'d>, conf: &str) -> Vec<&'d str> {
    let own = if mapping.iter().any(|(from, _)| *from == conf) {
        conf
    } else {
        IVY_ALL_CONFS
    };
    let excluded = mapping
        .iter()
        .filter(|(from, _)| from.strip_prefix('!') == Some(conf))
        .map(|&(_, to)| to)
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    [own, WILDCARD]
        .iter()
        .flat_map(|source| mapping.iter().filter(move |(from, _)| from == source))
        .map(|&(_, target)| target)
        .filter(|target| !excluded.contains(target))
        .for_each(|target| {
            if !out.contains(&target) {
                out.push(target);
            }
        });
    if out.contains(&WILDCARD) {
        return vec![WILDCARD];
    }
    out
}

pub fn parse<'d>(spec: &'d str, context: &Context<'d>, mapping: &mut Mapping<'d>) -> Result<(), String> {
    parse_with(spec, context, context.default_mapping.is_some(), true, mapping)
}

fn parse_with<'d>(
    spec: &'d str,
    context: &Context<'d>,
    guess: bool,
    conditions: bool,
    mapping: &mut Mapping<'d>,
) -> Result<(), String> {
    let parts = spec.split(IVY_CONF_SEPARATOR).collect::<Vec<_>>();
    parse_parts(&parts, context, guess, conditions, mapping)
}

fn parse_parts<'d>(
    parts: &[&'d str],
    context: &Context<'d>,
    guess: bool,
    conditions: bool,
    mapping: &mut Mapping<'d>,
) -> Result<(), String> {
    let resolve = |conf: &'d str| {
        if conditions {
            condition(conf, context)
        } else {
            Ok(Some(conf))
        }
    };
    let mut defaults = Mapping::new();
    if guess && let Some(default) = context.default_mapping {
        parse_with(default, context, false, false, &mut defaults)?;
    }
    for part in parts {
        let mut operands = part.trim_end_matches(IVY_ARROW).split(IVY_ARROW);
        let (Some(left), right, None) = (operands.next(), operands.next(), operands.next()) else {
            return Err(context.invalid(part));
        };
        for module in left.split(IVY_LIST_SEPARATOR).map(str::trim) {
            let targets = match right {
                Some(right) => right.split(IVY_LIST_SEPARATOR).map(str::trim).collect::<Vec<_>>(),
                None => dependency_configurations(&defaults, module),
            };
            if right.is_none() && targets.is_empty() {
                add(mapping, module, module);
            }
            for target in targets {
                if let Some(target) = resolve(target.trim())? {
                    add(mapping, module, target);
                }
            }
        }
    }
    if context.mapping_override {
        parts
            .iter()
            .try_for_each(|part| extending(part, context, guess, mapping))?;
    }
    Ok(())
}

fn extending<'d>(conf: &str, context: &Context<'d>, guess: bool, mapping: &mut Mapping<'d>) -> Result<(), String> {
    let extended = context
        .confs
        .iter()
        .filter(|candidate| candidate.extends.contains(&conf))
        .map(|candidate| candidate.name)
        .collect::<Vec<_>>();
    extended
        .iter()
        .try_for_each(|name| extending(name, context, guess, mapping))?;
    if extended.is_empty() {
        return Ok(());
    }
    parse_parts(&extended, context, guess, true, mapping)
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
