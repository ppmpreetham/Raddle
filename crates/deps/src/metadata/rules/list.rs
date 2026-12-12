use bumpalo::{Bump, collections::Vec as ArenaVec};
use raddle_model::{DependencyRules, Modification, ModulePattern, RuleDependency, VariantRule, VersionConstraint};

use super::{
    descriptor::declared_attribute as attribute,
    descriptor::{Dependency, Options, Target},
    parts::merged,
    version::{Requested, Rich},
};

#[derive(Debug, Clone, Copy)]
pub struct Actions {
    pub dependencies: bool,
    pub constraints: bool,
}

fn matches(pattern: &ModulePattern, group: &str, name: &str) -> bool {
    pattern.group.as_deref().is_none_or(|known| known == group)
        && pattern.name.as_deref().is_none_or(|known| known == name)
}

const fn is_empty(rules: &DependencyRules) -> bool {
    rules.remove.is_empty() && rules.modify.is_empty() && rules.add.is_empty()
}

impl Actions {
    pub fn of<'r>(rules: impl Iterator<Item = &'r VariantRule>) -> Self {
        rules.fold(
            Self {
                dependencies: false,
                constraints: false,
            },
            |actions, rule| Self {
                dependencies: actions.dependencies || !is_empty(&rule.dependencies),
                constraints: actions.constraints || !is_empty(&rule.constraints),
            },
        )
    }

    const fn any(self) -> bool {
        self.dependencies || self.constraints
    }
}

fn rerequested<'a>(arena: &'a Bump, requested: Requested<'a>, modification: &'a Modification) -> Requested<'a> {
    let Some(rich) = &modification.version else {
        return requested;
    };
    let view = requested.view();
    let (required, preferred, strict, rejected) =
        VersionConstraint::reconfigured(rich, (view.required, view.preferred, view.strict, view.rejected));
    let rejected = ArenaVec::from_iter_in(rejected, arena).into_bump_slice();
    Requested::Rich(arena.alloc(Rich {
        required,
        preferred,
        strict,
        rejected,
    }))
}

fn modified<'a>(arena: &'a Bump, mut dependency: Dependency<'a>, modification: &'a Modification) -> Dependency<'a> {
    if let Target::Module { module, version } = &mut dependency.target
        && matches(&modification.pattern, module.group, module.name)
    {
        *version = rerequested(arena, *version, modification);
        dependency.attributes = merged(
            arena,
            dependency.attributes,
            modification.attributes.iter().map(attribute),
        );
        dependency.options.endorse = modification.endorse.unwrap_or(dependency.options.endorse);
    }
    dependency
}

fn added<'a>(arena: &'a Bump, rule: &'a RuleDependency, constraint: bool) -> Dependency<'a> {
    Dependency {
        target: Target::Module {
            module: (&rule.module).into(),
            version: Requested::Declared(&rule.version),
        },
        configuration: None,
        artifacts: &[],
        transitive: !constraint,
        constraint,
        options: Options {
            endorse: rule.endorse,
            ..Options::default()
        },
        excludes: &[],
        attributes: arena.alloc_slice_fill_iter(rule.attributes.iter().map(attribute)),
        capabilities: &[],
    }
}

fn apply<'a>(arena: &'a Bump, list: &mut ArenaVec<'a, Dependency<'a>>, rules: &'a DependencyRules, constraint: bool) {
    let removed = |dependency: &Dependency<'_>| match dependency.target {
        Target::Module { module, .. } => rules
            .remove
            .iter()
            .any(|pattern| matches(pattern, module.group, module.name)),
        Target::Project(_) => false,
    };
    list.retain(|dependency| !removed(dependency));
    for modification in &rules.modify {
        list.iter_mut()
            .for_each(|dependency| *dependency = modified(arena, *dependency, modification));
    }
    list.extend(rules.add.iter().map(|rule| added(arena, rule, constraint)));
}

pub fn dependencies<'a>(
    arena: &'a Bump,
    existing: &'a [Dependency<'a>],
    rules: &(impl Iterator<Item = &'a VariantRule> + Clone),
    actions: Actions,
) -> &'a [Dependency<'a>] {
    if !actions.any() {
        return existing;
    }
    let mut all = ArenaVec::new_in(arena);
    for (constraint, enabled) in [(false, actions.dependencies), (true, actions.constraints)] {
        let mut list = ArenaVec::from_iter_in(
            existing
                .iter()
                .filter(|dependency| dependency.constraint == constraint)
                .copied(),
            arena,
        );
        if enabled {
            rules.clone().for_each(|rule| {
                let rules = if constraint {
                    &rule.constraints
                } else {
                    &rule.dependencies
                };
                apply(arena, &mut list, rules, constraint);
            });
        }
        all.extend(list);
    }
    all.into_bump_slice()
}
