use super::descriptor::{Attribute, AttributeValue};

fn find<'a>(attributes: &[Attribute<'a>], name: &str) -> Option<AttributeValue<'a>> {
    attributes
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|&(_, value)| value)
}

pub fn is_matching(candidate: &[Attribute<'_>], requested: &[Attribute<'_>]) -> bool {
    requested
        .iter()
        .all(|&(name, value)| find(candidate, name).is_none_or(|provided| provided == value))
}

pub fn matches(candidates: &[&[Attribute<'_>]], requested: &[Attribute<'_>]) -> Vec<usize> {
    let compatible = (0..candidates.len())
        .filter(|&candidate| requested.is_empty() || is_matching(candidates[candidate], requested))
        .collect::<Vec<_>>();
    if compatible.len() <= 1 {
        return compatible;
    }
    let length = |candidate: usize| {
        requested
            .iter()
            .filter(|(name, _)| find(candidates[candidate], name).is_some())
            .count()
    };
    let (longest, longest_length) = compatible.iter().fold((0, 0), |(best, best_length), &candidate| {
        let candidate_length = length(candidate);
        if candidate_length > best_length {
            (candidate, candidate_length)
        } else {
            (best, best_length)
        }
    });
    let superset = compatible.iter().filter(|&&other| other != longest).all(|&other| {
        requested
            .iter()
            .all(|(name, _)| find(candidates[other], name).is_none() || find(candidates[longest], name).is_some())
            && length(other) != longest_length
    });
    if superset {
        return vec![longest];
    }
    let mut live = vec![false; candidates.len()];
    compatible.iter().for_each(|&candidate| live[candidate] = true);
    disambiguate(candidates, requested, &compatible, &mut live);
    let remaining = (0..candidates.len())
        .filter(|&candidate| live[candidate])
        .collect::<Vec<_>>();
    if remaining.is_empty() { compatible } else { remaining }
}

fn disambiguate(candidates: &[&[Attribute<'_>]], requested: &[Attribute<'_>], compatible: &[usize], live: &mut [bool]) {
    let empty = |live: &[bool]| !live.contains(&true);
    for &(name, value) in requested {
        if empty(live) {
            return;
        }
        let (_, several, offered) = compatible
            .iter()
            .filter_map(|&candidate| find(candidates[candidate], name))
            .fold((None, false, false), |(first, several, offered), provided| {
                (
                    first.or(Some(provided)),
                    several || first.is_some_and(|first| first != provided),
                    offered || provided == value,
                )
            });
        if several && offered {
            (0..candidates.len())
                .for_each(|candidate| live[candidate] &= find(candidates[candidate], name) == Some(value));
        }
    }
    if empty(live) || live.iter().filter(|&&alive| alive).count() == 1 || requested.is_empty() {
        return;
    }
    let mut seen: Vec<&str> = Vec::new();
    for &(name, _) in candidates.iter().flat_map(|attributes| attributes.iter()) {
        if find(requested, name).is_some() || seen.contains(&name) {
            continue;
        }
        seen.push(name);
        let having = candidates
            .iter()
            .filter(|attributes| find(attributes, name).is_some())
            .count();
        if having > 0 && having != candidates.len() {
            (0..candidates.len()).for_each(|candidate| live[candidate] &= find(candidates[candidate], name).is_none());
            if empty(live) {
                return;
            }
        }
    }
}
