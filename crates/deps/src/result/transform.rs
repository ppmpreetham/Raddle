mod ambiguous;
mod chains;
mod run;

use std::{
    env, fmt,
    path::{Path, PathBuf},
};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{AttributeValue as DeclaredValue, Transform, TransformAction};

use super::{
    builder::Resolution,
    config::{
        ARTIFACT_TYPE, HEX_DIGITS, TEMPORARY_STORE, TRANSFORM_INPUT, TRANSFORM_OUTPUT, TRANSFORMED_DIR,
        TRANSFORMS_STORE, UNZIP_TRANSFORM,
    },
    descriptor::{Attribute, AttributeValue, Coordinates},
    error::{Execution, Failure, Reason},
};

#[derive(Clone, Copy)]
pub struct Registration<'a> {
    from: &'a [Attribute<'a>],
    to: &'a [Attribute<'a>],
    transform: &'a Transform,
}

impl Registration<'_> {
    fn name(&self) -> &str {
        match &self.transform.action {
            TransformAction::Unzip => UNZIP_TRANSFORM,
            TransformAction::Command(command) => command.first().map_or_default(String::as_str),
        }
    }
}

#[derive(Clone, Copy)]
struct Step<'a> {
    registration: usize,
    attributes: &'a [Attribute<'a>],
}

#[derive(Clone, Copy)]
pub struct Chain<'a> {
    source: usize,
    steps: &'a [Step<'a>],
}

impl<'a> Chain<'a> {
    fn attributes(&self) -> &'a [Attribute<'a>] {
        self.steps.last().map_or(&[], |step| step.attributes)
    }
}

#[derive(Clone, Copy)]
pub enum Selected<'a> {
    Direct,
    Transformed(Chain<'a>),
}

pub type Pending<'a> = (usize, Chain<'a>, &'a str, (Coordinates<'a>, &'a str));

struct Attributes<'a>(&'a [Attribute<'a>]);

impl fmt::Display for Attributes<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut sorted = self.0.iter().collect::<Vec<_>>();
        sorted.sort_by_key(|(name, _)| *name);
        f.write_str("{")?;
        sorted.iter().enumerate().try_for_each(|(index, (name, value))| {
            let separator = if index == 0 { "" } else { ", " };
            write!(f, "{separator}{name}={value}")
        })?;
        f.write_str("}")
    }
}

fn concat<'s, 'v: 's>(
    arena: &'s Bump,
    fallback: &'s [Attribute<'v>],
    primary: &'s [Attribute<'v>],
) -> &'s [Attribute<'v>] {
    if primary.is_empty() {
        return fallback;
    }
    let kept = fallback
        .iter()
        .filter(|(name, _)| !primary.iter().any(|(known, _)| known == name));
    ArenaVec::from_iter_in(kept.chain(primary).copied(), arena).into_bump_slice()
}

fn declared<'a>(arena: &'a Bump, attributes: &'a [(String, DeclaredValue)]) -> &'a [Attribute<'a>] {
    let converted = attributes.iter().map(|(name, value)| {
        let value = match value {
            DeclaredValue::Flag(flag) => AttributeValue::Flag(*flag),
            DeclaredValue::Number(number) => AttributeValue::Number(*number),
            DeclaredValue::Text(text) => AttributeValue::Text(text),
        };
        (name.as_str(), value)
    });
    ArenaVec::from_iter_in(converted, arena).into_bump_slice()
}

pub fn registrations<'a>(arena: &'a Bump, transforms: &'a [Transform]) -> &'a [Registration<'a>] {
    let registered = transforms.iter().map(|transform| Registration {
        from: declared(arena, &transform.from),
        to: declared(arena, &transform.to),
        transform,
    });
    ArenaVec::from_iter_in(registered, arena).into_bump_slice()
}

pub fn typed<'a>(
    arena: &'a Bump,
    attributes: &'a [Attribute<'a>],
    mut types: impl Iterator<Item = &'a str>,
) -> &'a [Attribute<'a>] {
    if attributes.iter().any(|(name, _)| *name == ARTIFACT_TYPE) {
        return attributes;
    }
    let Some(first) = types.next() else {
        return attributes;
    };
    if !types.all(|kind| kind == first) {
        return attributes;
    }
    concat(
        arena,
        attributes,
        arena.alloc_slice_copy(&[(ARTIFACT_TYPE, AttributeValue::Text(first))]),
    )
}

pub fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

pub fn select<'a>(
    resolution: &Resolution<'a>,
    registrations: &'a [Registration<'a>],
    (component, candidate): (impl fmt::Display, impl fmt::Display),
    attributes: &'a [Attribute<'a>],
) -> Result<Selected<'a>, Failure> {
    let requested = resolution.consumer();
    if resolution.is_compatible(attributes, requested) {
        return Ok(Selected::Direct);
    }
    let found = chains::chains(resolution, registrations, &[attributes], requested);
    let chosen = match found {
        [] => None,
        &[only] => Some(only),
        many => {
            let finals = many.iter().map(Chain::attributes).collect::<Vec<_>>();
            let preferred = resolution.matching(&finals, requested);
            let mut distinct = Vec::new();
            preferred.iter().map(|&index| many[index]).for_each(|chain| {
                if !distinct.iter().any(|known| same(registrations, known, &chain)) {
                    distinct.push(chain);
                }
            });
            if distinct.len() > 1 {
                return Err(Failure::Selection(ambiguous::message(
                    registrations,
                    (&component, &candidate, attributes),
                    requested,
                    &mut distinct,
                )));
            }
            preferred.last().map(|&index| many[index])
        }
    };
    chosen.map(Selected::Transformed).ok_or_else(|| {
        Failure::Selection(resolution.no_compatible_artifact(component, (candidate, attributes), requested))
    })
}

fn same(registrations: &[Registration<'_>], left: &Chain<'_>, right: &Chain<'_>) -> bool {
    let contains = |chain: &Chain<'_>, step: &Step<'_>| {
        chain
            .steps
            .iter()
            .any(|known| registrations[known.registration].transform == registrations[step.registration].transform)
    };
    left.source == right.source
        && left.steps.iter().all(|step| contains(right, step))
        && right.steps.iter().all(|step| contains(left, step))
}

pub fn root(home: Option<&Path>) -> PathBuf {
    home.map_or_else(|| env::temp_dir().join(TEMPORARY_STORE), Path::to_path_buf)
        .join(TRANSFORMS_STORE)
}

pub fn run(
    registrations: &[Registration<'_>],
    &(_, chain, name, (module, version)): &Pending<'_>,
    path: PathBuf,
    context: (&Path, &Path),
) -> Result<Vec<PathBuf>, Failure> {
    run::run(registrations, chain, path, context).map_err(|(registration, input, reason)| Failure::Transform {
        message: format!(
            "Failed to transform {name} ({module}:{version}) to match attributes {}.",
            Attributes(chain.attributes())
        ),
        execution: Execution {
            message: format!(
                "Execution failed for {}: {}.",
                registrations[registration].name(),
                input.display()
            ),
            reason,
        },
    })
}
