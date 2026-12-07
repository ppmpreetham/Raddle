use fixedbitset::FixedBitSet;

use super::{
    descriptor::{Attribute, AttributeValue},
    schema::Schema,
};

fn find<'a>(attributes: &[Attribute<'a>], name: &str) -> Option<AttributeValue<'a>> {
    attributes
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|&(_, value)| value)
}

pub fn is_matching(schema: Schema<'_>, candidate: &[Attribute<'_>], requested: &[Attribute<'_>]) -> bool {
    if requested.is_empty() || candidate.is_empty() {
        return true;
    }
    requested
        .iter()
        .all(|&(name, value)| find(candidate, name).is_none_or(|provided| schema.match_value(name, value, provided)))
}

pub fn matches(schema: Schema<'_>, candidates: &[&[Attribute<'_>]], requested: &[Attribute<'_>]) -> Vec<usize> {
    match candidates {
        [single] if is_matching(schema, single, requested) => vec![0],
        [] | [_] => Vec::new(),
        _ => Matcher::new(schema, candidates, requested).matches(),
    }
}

struct Matcher<'m, 'a> {
    schema: Schema<'m>,
    candidates: &'m [&'m [Attribute<'a>]],
    requested: &'m [Attribute<'a>],
    values: Vec<Option<AttributeValue<'a>>>,
    compatible: FixedBitSet,
    remaining: FixedBitSet,
    longest: (usize, usize),
}

impl<'m, 'a> Matcher<'m, 'a> {
    fn new(schema: Schema<'m>, candidates: &'m [&'m [Attribute<'a>]], requested: &'m [Attribute<'a>]) -> Self {
        let mut compatible = FixedBitSet::with_capacity(candidates.len());
        compatible.insert_range(..);
        Self {
            schema,
            candidates,
            requested,
            values: vec![None; candidates.len() * requested.len()],
            compatible,
            remaining: FixedBitSet::with_capacity(candidates.len()),
            longest: (0, 0),
        }
    }

    fn value(&self, candidate: usize, attribute: usize) -> Option<AttributeValue<'a>> {
        self.values[candidate * self.requested.len() + attribute]
    }

    fn matches(mut self) -> Vec<usize> {
        if !self.requested.is_empty() {
            (0..self.candidates.len()).for_each(|candidate| self.match_candidate(candidate));
        }
        if self.compatible.count_ones(..) <= 1 {
            return self.compatible.ones().collect();
        }
        if self.longest_is_superset() {
            return vec![self.longest.0];
        }
        self.disambiguate()
    }

    fn match_candidate(&mut self, candidate: usize) {
        let mut length = 0;
        for (attribute, &(name, requested)) in self.requested.iter().enumerate() {
            let Some(provided) = find(self.candidates[candidate], name) else {
                continue;
            };
            let provided = self.schema.coerce(name, provided);
            self.values[candidate * self.requested.len() + attribute] = Some(provided);
            if !self.schema.match_value(name, requested, provided) {
                self.compatible.set(candidate, false);
                return;
            }
            length += 1;
        }
        if length > self.longest.1 {
            self.longest = (candidate, length);
        }
    }

    fn longest_is_superset(&self) -> bool {
        let (longest, longest_length) = self.longest;
        self.compatible.ones().filter(|&other| other != longest).all(|other| {
            let mut length = 0;
            for attribute in 0..self.requested.len() {
                if self.value(other, attribute).is_none() {
                    continue;
                }
                length += 1;
                if self.value(longest, attribute).is_none() {
                    return false;
                }
            }
            length != longest_length
        })
    }

    fn disambiguate(mut self) -> Vec<usize> {
        self.remaining.union_with(&self.compatible);
        self.with_requested_values();
        match self.remaining.count_ones(..) {
            0 => return self.compatible.ones().collect(),
            1 => return self.remaining.ones().collect(),
            _ => {}
        }
        let extra = self.extra_attributes();
        if self.remaining.count_ones(..) > 1 {
            self.with_extra_attributes(&extra);
        }
        if self.remaining.count_ones(..) > 1 {
            self.with_requested_keys(&extra);
        }
        if self.remaining.is_clear() {
            self.compatible.ones().collect()
        } else {
            self.remaining.ones().collect()
        }
    }

    fn with_requested_values(&mut self) {
        let names = self.requested.iter().map(|&(name, _)| name).collect::<Vec<_>>();
        let (sorted, unsorted) = self.schema.precedence(&names);
        for attribute in sorted {
            self.disambiguate_requested(attribute);
            if self.remaining.count_ones(..) <= 1 {
                return;
            }
        }
        for attribute in unsorted {
            self.disambiguate_requested(attribute);
            if self.remaining.is_clear() {
                return;
            }
        }
    }

    fn disambiguate_requested(&mut self, attribute: usize) {
        let values = distinct(
            self.compatible
                .ones()
                .filter_map(|candidate| self.value(candidate, attribute)),
        );
        if values.len() <= 1 {
            return;
        }
        let (name, requested) = self.requested[attribute];
        let requested = self.schema.coerce(name, requested);
        let Some(matches) = self.schema.disambiguate(name, Some(requested), &values) else {
            return;
        };
        if matches.len() < values.len() {
            let dropped = self
                .remaining
                .ones()
                .filter(|&candidate| {
                    self.value(candidate, attribute)
                        .is_none_or(|value| !matches.contains(&value))
                })
                .collect::<Vec<_>>();
            dropped
                .into_iter()
                .for_each(|candidate| self.remaining.set(candidate, false));
        }
    }

    fn extra_attributes(&self) -> Vec<&'a str> {
        let mut extra: Vec<&'a str> = Vec::new();
        self.candidates
            .iter()
            .flat_map(|attributes| attributes.iter())
            .for_each(|&(name, _)| {
                if !extra.contains(&name) && find(self.requested, name).is_none() {
                    extra.push(name);
                }
            });
        extra
    }

    fn candidate_value(&self, candidate: usize, name: &str) -> Option<AttributeValue<'a>> {
        find(self.candidates[candidate], name).map(|value| self.schema.coerce(name, value))
    }

    fn with_extra_attributes(&mut self, extra: &[&'a str]) {
        let (sorted, unsorted) = self.schema.precedence(extra);
        for attribute in sorted {
            let within = self.remaining.ones().collect::<FixedBitSet>();
            self.disambiguate_extra(extra[attribute], &within);
            if self.remaining.count_ones(..) <= 1 {
                return;
            }
        }
        let within = self.remaining.ones().collect::<FixedBitSet>();
        for attribute in unsorted {
            self.disambiguate_extra(extra[attribute], &within);
            if self.remaining.is_clear() {
                return;
            }
        }
    }

    fn disambiguate_extra(&mut self, name: &str, within: &FixedBitSet) {
        let values = distinct(
            within
                .ones()
                .filter_map(|candidate| self.candidate_value(candidate, name)),
        );
        if values.is_empty() {
            return;
        }
        let Some(matches) = self.schema.disambiguate(name, None, &values) else {
            return;
        };
        let dropped = self
            .remaining
            .ones()
            .filter(|&candidate| {
                self.candidate_value(candidate, name)
                    .is_none_or(|value| !matches.contains(&value))
            })
            .collect::<Vec<_>>();
        dropped
            .into_iter()
            .for_each(|candidate| self.remaining.set(candidate, false));
    }

    fn with_requested_keys(&mut self, extra: &[&'a str]) {
        if self.requested.is_empty() {
            return;
        }
        for &name in extra {
            let mut any = FixedBitSet::with_capacity(self.candidates.len());
            (0..self.candidates.len())
                .filter(|&candidate| find(self.candidates[candidate], name).is_some())
                .for_each(|candidate| any.insert(candidate));
            let count = any.count_ones(..);
            if count > 0 && count != self.candidates.len() {
                self.remaining.difference_with(&any);
                if self.remaining.is_clear() {
                    break;
                }
            }
        }
    }
}

fn distinct<'a>(values: impl Iterator<Item = AttributeValue<'a>>) -> Vec<AttributeValue<'a>> {
    values.fold(Vec::new(), |mut distinct, value| {
        if !distinct.contains(&value) {
            distinct.push(value);
        }
        distinct
    })
}
