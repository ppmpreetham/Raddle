use std::iter;

use bumpalo::{Bump, collections::Vec as ArenaVec};
use itertools::Either;

use super::{
    config::{
        IVY_ABSENT_REVISION, IVY_ALL_CONFS, IVY_ARROW, IVY_CONF_SEPARATOR, IVY_DEFAULT_MAPPING, IVY_LIST_SEPARATOR,
        IVY_PRIVATE_WILDCARD, IVY_PUBLIC_WILDCARD, WILDCARD,
    },
    error::IvyError,
};

#[derive(Debug, Clone, Copy)]
pub struct Conf<'d> {
    pub name: &'d str,
    pub visible: bool,
    pub extends: &'d [&'d str],
    pub transitive: bool,
}

pub type Mapping<'d> = ArenaVec<'d, (&'d str, &'d str)>;

#[derive(Clone, Copy)]
pub struct Context<'d> {
    pub arena: &'d Bump,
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

    fn invalid(&self, conf: &'d str, dependency: bool) -> IvyError<'d> {
        let revision = (
            self.organisation,
            self.module,
            self.revision.unwrap_or(IVY_ABSENT_REVISION),
        );
        if dependency {
            IvyError::Dependency { conf, revision }
        } else {
            IvyError::Conf { conf, revision }
        }
    }

    fn attribute(&self, name: &str) -> Option<&'d str> {
        match name {
            "organisation" => Some(self.organisation),
            "module" => Some(self.module),
            "revision" => self.revision,
            _ => None,
        }
    }
}

pub fn add<'d>(mapping: &mut Mapping<'d>, from: &'d str, to: &'d str) {
    if !mapping.contains(&(from, to)) {
        mapping.push((from, to));
    }
}

fn condition<'d>(conf: &'d str, context: &Context<'d>) -> Result<Option<&'d str>, IvyError<'d>> {
    let Some(rest) = conf.strip_prefix('[') else {
        return Ok(Some(conf));
    };
    let (condition, mapped) = rest.split_once(']').ok_or_else(|| context.invalid(conf, true))?;
    let (left, right, negated) = if let Some((left, right)) = condition.split_once("!=") {
        (left, right, true)
    } else {
        let (left, right) = condition.split_once('=').ok_or_else(|| context.invalid(conf, false))?;
        (left, right, false)
    };
    let matched = context.attribute(left.trim()) == Some(right.trim());
    Ok((matched != negated).then_some(mapped))
}

fn dependency_configurations<'d>(mapping: &[(&'d str, &'d str)], conf: &str) -> impl Iterator<Item = &'d str> + Clone {
    let own = if mapping.iter().any(|(from, _)| *from == conf) {
        conf
    } else {
        IVY_ALL_CONFS
    };
    let candidates = move || {
        [own, WILDCARD]
            .into_iter()
            .flat_map(move |source| mapping.iter().filter(move |(from, _)| *from == source))
            .map(|&(_, target)| target)
            .filter(move |target| {
                !mapping
                    .iter()
                    .any(|(from, excluded)| from.strip_prefix('!') == Some(conf) && excluded == target)
            })
    };
    if candidates().any(|target| target == WILDCARD) {
        return Either::Left(iter::once(WILDCARD));
    }
    Either::Right(
        candidates()
            .enumerate()
            .filter(move |&(index, target)| !candidates().take(index).any(|known| known == target))
            .map(|(_, target)| target),
    )
}

pub fn parse<'d>(spec: &'d str, context: &Context<'d>, mapping: &mut Mapping<'d>) -> Result<(), IvyError<'d>> {
    parse_with(spec, context, context.default_mapping.is_some(), true, mapping)
}

fn parse_with<'d>(
    spec: &'d str,
    context: &Context<'d>,
    guess: bool,
    conditions: bool,
    mapping: &mut Mapping<'d>,
) -> Result<(), IvyError<'d>> {
    parse_parts(spec.split(IVY_CONF_SEPARATOR), context, guess, conditions, mapping)
}

fn parse_parts<'d>(
    parts: impl Iterator<Item = &'d str> + Clone,
    context: &Context<'d>,
    guess: bool,
    conditions: bool,
    mapping: &mut Mapping<'d>,
) -> Result<(), IvyError<'d>> {
    let resolve = |conf: &'d str| {
        if conditions {
            condition(conf, context)
        } else {
            Ok(Some(conf))
        }
    };
    let mut defaults = Mapping::new_in(context.arena);
    if guess && let Some(default) = context.default_mapping {
        parse_with(default, context, false, false, &mut defaults)?;
    }
    for part in parts.clone() {
        let mut operands = part.trim_end_matches(IVY_ARROW).split(IVY_ARROW);
        let (Some(left), right, None) = (operands.next(), operands.next(), operands.next()) else {
            return Err(context.invalid(part, true));
        };
        for module in left.split(IVY_LIST_SEPARATOR).map(str::trim) {
            let mut targets = match right {
                Some(right) => Either::Left(right.split(IVY_LIST_SEPARATOR).map(str::trim)),
                None => Either::Right(dependency_configurations(&defaults, module)),
            }
            .peekable();
            if right.is_none() && targets.peek().is_none() {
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
        for part in parts {
            extending(part, context, guess, mapping)?;
        }
    }
    Ok(())
}

fn extending<'d>(
    conf: &str,
    context: &Context<'d>,
    guess: bool,
    mapping: &mut Mapping<'d>,
) -> Result<(), IvyError<'d>> {
    let extended = context
        .confs
        .iter()
        .filter(move |candidate| candidate.extends.contains(&conf))
        .map(|candidate| candidate.name);
    if extended.clone().next().is_none() {
        return Ok(());
    }
    for name in extended.clone() {
        extending(name, context, guess, mapping)?;
    }
    parse_parts(extended, context, guess, true, mapping)
}

pub fn replace_wildcards<'d>(arena: &'d Bump, confs: &'d [Conf<'d>]) -> &'d [Conf<'d>] {
    let expanded = |conf: &Conf<'d>| {
        let own = conf.name;
        let pick = move |visible: Option<bool>| {
            confs
                .iter()
                .filter(move |other| other.name != own && visible.is_none_or(|visible| visible == other.visible))
                .map(|other| other.name)
        };
        let extends = conf.extends.iter().flat_map(move |&parent| match parent {
            WILDCARD => Either::Left(Either::Left(pick(None))),
            IVY_PUBLIC_WILDCARD => Either::Left(Either::Right(pick(Some(true)))),
            IVY_PRIVATE_WILDCARD => Either::Right(Either::Left(pick(Some(false)))),
            _ => Either::Right(Either::Right(iter::once(parent))),
        });
        Conf {
            extends: ArenaVec::from_iter_in(extends, arena).into_bump_slice(),
            ..*conf
        }
    };
    ArenaVec::from_iter_in(confs.iter().map(expanded), arena).into_bump_slice()
}

pub fn hierarchy<'a>(arena: &'a Bump, confs: &[Conf<'_>], name: &str, out: &mut ArenaVec<'a, &'a str>) {
    if out.contains(&name) {
        return;
    }
    out.push(arena.alloc_str(name));
    if let Some(conf) = confs.iter().find(|conf| conf.name == name) {
        conf.extends
            .iter()
            .for_each(|parent| hierarchy(arena, confs, parent, out));
    }
}
