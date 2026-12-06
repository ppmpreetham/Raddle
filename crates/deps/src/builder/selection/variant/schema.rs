use super::{
    config::{
        BUNDLING_ATTRIBUTE, CATEGORY_ATTRIBUTE, CLASS_ELEMENTS, EMBEDDED_BUNDLING, EXTERNAL_BUNDLING, JAR_ELEMENTS,
        JAVA_API, JAVA_API_JARS, JAVA_RUNTIME, JAVA_RUNTIME_JARS, JVM_ENVIRONMENT_ATTRIBUTE, JVM_PRECEDENCE,
        JVM_VERSION_ATTRIBUTE, LIBRARY_CATEGORY, LIBRARY_ELEMENTS_ATTRIBUTE, PLUGIN_API_ATTRIBUTE, REGULAR_PLATFORM,
        SHADOWED_BUNDLING, STANDARD_JVM, USAGE_ATTRIBUTE,
    },
    descriptor::{Attribute, AttributeValue},
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Schema {
    jvm: bool,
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

impl Schema {
    pub const fn new(jvm: bool) -> Self {
        Self { jvm }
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
        if !self.jvm {
            return false;
        }
        let (consumer, producer) = (text(requested), text(candidate));
        match attribute {
            USAGE_ATTRIBUTE => match consumer {
                JAVA_API => [JAVA_API_JARS, JAVA_RUNTIME_JARS, JAVA_RUNTIME].contains(&producer),
                JAVA_RUNTIME => producer == JAVA_RUNTIME_JARS,
                _ => false,
            },
            LIBRARY_ELEMENTS_ATTRIBUTE => CLASS_ELEMENTS.contains(&consumer) && producer == JAR_ELEMENTS,
            JVM_VERSION_ATTRIBUTE => number(requested)
                .zip(number(candidate))
                .is_some_and(|(requested, candidate)| requested >= candidate),
            JVM_ENVIRONMENT_ATTRIBUTE => true,
            BUNDLING_ATTRIBUTE => match consumer {
                EXTERNAL_BUNDLING => [EMBEDDED_BUNDLING, SHADOWED_BUNDLING].contains(&producer),
                EMBEDDED_BUNDLING => producer == SHADOWED_BUNDLING,
                _ => false,
            },
            _ => false,
        }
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
        if !self.jvm {
            return (Vec::new(), (0..attributes.len()).collect());
        }
        let sorted = JVM_PRECEDENCE
            .iter()
            .filter_map(|preferred| attributes.iter().position(|attribute| attribute == preferred))
            .collect::<Vec<_>>();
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
