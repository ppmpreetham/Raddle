use super::{
    config::{
        BUNDLING_ATTRIBUTE, CATEGORY_ATTRIBUTE, CLASS_ELEMENTS, EMBEDDED_BUNDLING, EXTERNAL_BUNDLING, JAR_ELEMENTS,
        JAVA_API, JAVA_API_JARS, JAVA_RUNTIME, JAVA_RUNTIME_JARS, JVM_ENVIRONMENT_ATTRIBUTE, JVM_PRECEDENCE,
        JVM_VERSION_ATTRIBUTE, LIBRARY_CATEGORY, LIBRARY_ELEMENTS_ATTRIBUTE, PLUGIN_API_ATTRIBUTE, REGULAR_PLATFORM,
        SHADOWED_BUNDLING, STANDARD_JVM, USAGE_ATTRIBUTE,
    },
    descriptor::{Attribute, AttributeValue},
};
use raddle_model::{AttributeRule, AttributeSchema, Pick};

#[derive(Debug, Clone, Copy, Default)]
pub struct Schema<'s> {
    jvm: bool,
    user: Option<&'s AttributeSchema>,
}

type Value<'a> = AttributeValue<'a>;

const fn text(value: Value<'_>) -> &str {
    match value {
        AttributeValue::Text(text) => text,
        AttributeValue::Flag(_) | AttributeValue::Number(_) => "",
    }
}

fn number(value: Value<'_>) -> Option<i64> {
    match value {
        AttributeValue::Number(number) => Some(number),
        AttributeValue::Text(text) => text.parse().ok(),
        AttributeValue::Flag(_) => None,
    }
}

fn named<'a>(candidates: &[Value<'a>], name: &str) -> Option<Value<'a>> {
    candidates.iter().copied().find(|&candidate| text(candidate) == name)
}

fn is(value: Value<'_>, expected: &str) -> bool {
    match value {
        AttributeValue::Text(text) => text == expected,
        AttributeValue::Number(number) => expected.parse() == Ok(number),
        AttributeValue::Flag(flag) => expected.parse() == Ok(flag),
    }
}

fn position(order: &[String], value: Value<'_>) -> Option<usize> {
    order.iter().position(|known| is(value, known))
}

impl<'s> Schema<'s> {
    pub const fn new(jvm: bool, user: Option<&'s AttributeSchema>) -> Self {
        Self { jvm, user }
    }

    fn rules(self, attribute: &str) -> impl Iterator<Item = &'s AttributeRule> {
        self.user
            .into_iter()
            .flat_map(|user| &user.rules)
            .filter(move |rule| rule.name == attribute)
    }

    fn user_compatible(self, attribute: &str, requested: Value<'_>, candidate: Value<'_>) -> Option<bool> {
        self.rules(attribute).find_map(|rule| {
            let listed = rule.compatible.iter().any(|(consumer, producers)| {
                is(requested, consumer) && producers.iter().any(|producer| is(candidate, producer))
            });
            if listed {
                return Some(true);
            }
            let ordering = position(&rule.order, requested)?.cmp(&position(&rule.order, candidate)?);
            Some(if rule.reverse {
                ordering.is_le()
            } else {
                ordering.is_ge()
            })
        })
    }

    fn user_preferred<'a>(self, attribute: &str, candidates: &[Value<'a>]) -> Option<Vec<Value<'a>>> {
        self.rules(attribute).find_map(|rule| {
            let preferred = rule
                .prefer
                .iter()
                .find_map(|preferred| candidates.iter().copied().find(|&candidate| is(candidate, preferred)));
            if let Some(preferred) = preferred {
                return Some(vec![preferred]);
            }
            let ranked = candidates
                .iter()
                .filter_map(|&candidate| position(&rule.order, candidate).map(|rank| (rank, candidate)));
            let best = match rule.pick? {
                Pick::First => ranked.min_by_key(|&(rank, _)| rank),
                Pick::Last => ranked.max_by_key(|&(rank, _)| rank),
            }?;
            Some(
                candidates
                    .iter()
                    .copied()
                    .filter(|&candidate| candidate == best.1)
                    .collect(),
            )
        })
    }

    pub fn coerce<'a>(self, attribute: &str, value: Value<'a>) -> Value<'a> {
        match number(value) {
            Some(number) if self.jvm && attribute == JVM_VERSION_ATTRIBUTE => AttributeValue::Number(number),
            Some(_) | None => value,
        }
    }

    pub fn match_value(self, attribute: &str, requested: Value<'_>, candidate: Value<'_>) -> bool {
        let (requested, candidate) = (self.coerce(attribute, requested), self.coerce(attribute, candidate));
        if requested == candidate {
            return true;
        }
        self.jvm
            .then(|| Self::jvm_compatible(attribute, requested, candidate))
            .flatten()
            .or_else(|| self.user_compatible(attribute, requested, candidate))
            .unwrap_or(false)
    }

    fn jvm_compatible(attribute: &str, requested: Value<'_>, candidate: Value<'_>) -> Option<bool> {
        let (consumer, producer) = (text(requested), text(candidate));
        let compatible = match attribute {
            USAGE_ATTRIBUTE => match consumer {
                JAVA_API => [JAVA_API_JARS, JAVA_RUNTIME_JARS, JAVA_RUNTIME].contains(&producer),
                JAVA_RUNTIME => producer == JAVA_RUNTIME_JARS,
                _ => false,
            },
            LIBRARY_ELEMENTS_ATTRIBUTE => CLASS_ELEMENTS.contains(&consumer) && producer == JAR_ELEMENTS,
            JVM_VERSION_ATTRIBUTE => {
                return number(requested)
                    .zip(number(candidate))
                    .map(|(requested, candidate)| requested >= candidate);
            }
            JVM_ENVIRONMENT_ATTRIBUTE => true,
            BUNDLING_ATTRIBUTE => match consumer {
                EXTERNAL_BUNDLING => [EMBEDDED_BUNDLING, SHADOWED_BUNDLING].contains(&producer),
                EMBEDDED_BUNDLING => producer == SHADOWED_BUNDLING,
                _ => false,
            },
            _ => false,
        };
        compatible.then_some(true)
    }

    pub fn disambiguate<'a>(
        self,
        attribute: &str,
        requested: Option<Value<'a>>,
        candidates: &[Value<'a>],
    ) -> Option<Vec<Value<'a>>> {
        let ruled = match attribute {
            CATEGORY_ATTRIBUTE => requested
                .is_none()
                .then(|| named(candidates, LIBRARY_CATEGORY).or_else(|| named(candidates, REGULAR_PLATFORM)))
                .flatten(),
            _ => self.jvm.then(|| self.rule(attribute, requested, candidates)).flatten(),
        };
        if let Some(matched) = ruled {
            return Some(vec![matched]);
        }
        if let Some(preferred) = self.user_preferred(attribute, candidates) {
            return Some(preferred);
        }
        requested
            .filter(|requested| candidates.contains(requested))
            .map(|requested| vec![requested])
    }

    fn rule<'a>(self, attribute: &str, requested: Option<Value<'a>>, candidates: &[Value<'a>]) -> Option<Value<'a>> {
        let first = |names: &[&str]| names.iter().find_map(|name| named(candidates, name));
        let exact = requested.filter(|requested| candidates.contains(requested));
        match attribute {
            USAGE_ATTRIBUTE => match requested.map(text) {
                None | Some(JAVA_RUNTIME) => first(&[JAVA_RUNTIME_JARS, JAVA_RUNTIME]),
                Some(JAVA_API) => first(&[JAVA_API_JARS, JAVA_API, JAVA_RUNTIME_JARS, JAVA_RUNTIME]),
                Some(_) => exact,
            },
            LIBRARY_ELEMENTS_ATTRIBUTE => match requested {
                None => named(candidates, JAR_ELEMENTS),
                Some(_) => exact,
            },
            JVM_VERSION_ATTRIBUTE => candidates.iter().copied().max_by_key(|&value| number(value)),
            JVM_ENVIRONMENT_ATTRIBUTE => exact.or_else(|| named(candidates, STANDARD_JVM)),
            BUNDLING_ATTRIBUTE => exact.or_else(|| match requested.map(text) {
                None => first(&[EXTERNAL_BUNDLING, EMBEDDED_BUNDLING]),
                Some(EXTERNAL_BUNDLING) => named(candidates, EMBEDDED_BUNDLING),
                Some(_) => None,
            }),
            _ => None,
        }
    }

    pub fn precedence(self, attributes: &[&str]) -> (Vec<usize>, Vec<usize>) {
        let builtin = JVM_PRECEDENCE.iter().copied().filter(|_| self.jvm);
        let user = self
            .user
            .into_iter()
            .flat_map(|user| &user.precedence)
            .map(String::as_str);
        let mut sorted = Vec::new();
        builtin.chain(user).for_each(|preferred| {
            if let Some(index) = attributes.iter().position(|attribute| *attribute == preferred)
                && !sorted.contains(&index)
            {
                sorted.push(index);
            }
        });
        if sorted.is_empty() {
            return (Vec::new(), (0..attributes.len()).collect());
        }
        let unsorted = (0..attributes.len()).filter(|index| !sorted.contains(index)).collect();
        (sorted, unsorted)
    }

    pub fn jvm_too_new<'v>(
        self,
        candidates: impl Iterator<Item = &'v [Attribute<'v>]>,
        requested: &[Attribute<'_>],
    ) -> Option<(i64, i64)> {
        let find = |attributes: &[Attribute<'v>], name: &str| {
            attributes
                .iter()
                .find(|(known, _)| *known == name)
                .map(|&(_, value)| value)
        };
        if requested.iter().any(|(name, _)| *name == PLUGIN_API_ATTRIBUTE) {
            return None;
        }
        let wanted = requested
            .iter()
            .find(|(name, _)| *name == JVM_VERSION_ATTRIBUTE)
            .map(|&(_, value)| value)?;
        let mut minimum: Option<i64> = None;
        for attributes in candidates {
            if find(attributes, CATEGORY_ATTRIBUTE).map(text) != Some(LIBRARY_CATEGORY) {
                continue;
            }
            let provided = find(attributes, JVM_VERSION_ATTRIBUTE)?;
            if self.match_value(JVM_VERSION_ATTRIBUTE, wanted, provided) {
                return None;
            }
            minimum = number(provided).map_or(minimum, |provided| {
                Some(minimum.map_or(provided, |known| known.min(provided)))
            });
        }
        let wanted = number(wanted)?;
        minimum
            .filter(|&minimum| minimum > wanted)
            .map(|minimum| (wanted, minimum))
    }
}
