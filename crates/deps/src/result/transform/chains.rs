use std::mem;

use bumpalo::{Bump, collections::Vec as ArenaVec};

use super::{Attribute, Chain, Registration, Resolution, Step, concat};

struct Link<'a> {
    next: Option<&'a Self>,
    registration: usize,
}

struct State<'a> {
    chain: Option<&'a Link<'a>>,
    requested: &'a [Attribute<'a>],
    transforms: &'a [usize],
}

fn variant_chain<'a>(
    arena: &'a Bump,
    registrations: &[Registration<'a>],
    mut link: Option<&'a Link<'a>>,
    root: Step<'a>,
) -> &'a [Step<'a>] {
    let mut steps = ArenaVec::new_in(arena);
    steps.push(root);
    let mut last = root;
    while let Some(node) = link {
        last = Step {
            registration: node.registration,
            attributes: concat(arena, last.attributes, registrations[node.registration].to),
        };
        steps.push(last);
        link = node.next;
    }
    steps.into_bump_slice()
}

pub fn chains<'a>(
    resolution: &Resolution<'a>,
    registrations: &[Registration<'a>],
    sources: &[&'a [Attribute<'a>]],
    requested: &'a [Attribute<'a>],
) -> Vec<Chain<'a>> {
    let arena = resolution.arena();
    let mut to_process = vec![State {
        chain: None,
        requested,
        transforms: ArenaVec::from_iter_in(0..registrations.len(), arena).into_bump_slice(),
    }];
    let mut next_depth = Vec::new();
    let mut results = Vec::new();
    while results.is_empty() && !to_process.is_empty() {
        for state in to_process.drain(..) {
            let producing = state
                .transforms
                .iter()
                .copied()
                .filter(|&index| resolution.is_compatible(registrations[index].to, state.requested));
            let candidates = ArenaVec::from_iter_in(producing, arena).into_bump_slice();
            for &candidate in candidates {
                let registration = registrations[candidate];
                for (source, &attributes) in sources.iter().enumerate() {
                    if !resolution.is_compatible(attributes, registration.from) {
                        continue;
                    }
                    let root = concat(arena, attributes, registration.to);
                    if resolution.is_compatible(root, state.requested) {
                        let root = Step {
                            registration: candidate,
                            attributes: root,
                        };
                        results.push(Chain {
                            source,
                            steps: variant_chain(arena, registrations, state.chain, root),
                        });
                    }
                }
            }
            if !results.is_empty() {
                continue;
            }
            for &candidate in candidates {
                let registration = registrations[candidate];
                let overlaps = state
                    .requested
                    .iter()
                    .any(|(name, _)| registration.to.iter().any(|(known, _)| known == name));
                if overlaps {
                    let remaining = state.transforms.iter().copied().filter(|&index| index != candidate);
                    next_depth.push(State {
                        chain: Some(arena.alloc(Link {
                            next: state.chain,
                            registration: candidate,
                        })),
                        requested: concat(arena, state.requested, registration.from),
                        transforms: ArenaVec::from_iter_in(remaining, arena).into_bump_slice(),
                    });
                }
            }
        }
        mem::swap(&mut to_process, &mut next_depth);
    }
    results
}
