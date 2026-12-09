use std::mem;

use bumpalo::{Bump, collections::Vec as ArenaVec};

use super::{Attribute, Chain, Registration, Resolution, Step, concat};

struct Link<'s> {
    next: Option<&'s Self>,
    registration: usize,
}

struct State<'s, 'a> {
    chain: Option<&'s Link<'s>>,
    requested: &'s [Attribute<'a>],
    transforms: &'s [usize],
}

fn variant_chain<'a>(
    arena: &'a Bump,
    registrations: &[Registration<'a>],
    mut link: Option<&Link<'_>>,
    (registration, source): (usize, &'a [Attribute<'a>]),
) -> &'a [Step<'a>] {
    let mut last = Step {
        registration,
        attributes: concat(arena, source, registrations[registration].to),
    };
    let mut steps = ArenaVec::new_in(arena);
    steps.push(last);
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
) -> &'a [Chain<'a>] {
    let arena = resolution.arena();
    let scratch = Bump::new();
    let mut to_process = ArenaVec::new_in(&scratch);
    to_process.push(State {
        chain: None,
        requested,
        transforms: ArenaVec::from_iter_in(0..registrations.len(), &scratch).into_bump_slice(),
    });
    let mut next_depth = ArenaVec::new_in(&scratch);
    let mut results = ArenaVec::new_in(&scratch);
    while results.is_empty() && !to_process.is_empty() {
        for state in to_process.drain(..) {
            let producing = state
                .transforms
                .iter()
                .copied()
                .filter(|&index| resolution.is_compatible(registrations[index].to, state.requested));
            let candidates = ArenaVec::from_iter_in(producing, &scratch).into_bump_slice();
            for &candidate in candidates {
                let registration = registrations[candidate];
                for (source, &attributes) in sources.iter().enumerate() {
                    if !resolution.is_compatible(attributes, registration.from) {
                        continue;
                    }
                    let root = concat(&scratch, attributes, registration.to);
                    if resolution.is_compatible(root, state.requested) {
                        results.push(Chain {
                            source,
                            steps: variant_chain(arena, registrations, state.chain, (candidate, attributes)),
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
                        chain: Some(scratch.alloc(Link {
                            next: state.chain,
                            registration: candidate,
                        })),
                        requested: concat(&scratch, state.requested, registration.from),
                        transforms: ArenaVec::from_iter_in(remaining, &scratch).into_bump_slice(),
                    });
                }
            }
        }
        mem::swap(&mut to_process, &mut next_depth);
    }
    arena.alloc_slice_copy(&results)
}
