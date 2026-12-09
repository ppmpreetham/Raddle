use raddle_model::{AttributeValue as DeclaredValue, Content, ContentMatch, ContentSpec, Exclusive, MavenContent};
use regex::Regex;

use super::{
    config::SNAPSHOT_SUFFIX,
    descriptor::{Attribute, AttributeValue},
    version::Selector,
};

enum Matcher<'b> {
    Simple {
        spec: &'b ContentSpec,
        subgroups: bool,
        selector: Option<Selector<'b>>,
    },
    Pattern {
        group: Regex,
        module: Option<Regex>,
        version: Option<Regex>,
    },
}

fn anchored(pattern: &str) -> Result<Regex, regex::Error> {
    Regex::new(&format!("^(?:{pattern})$"))
}

fn matcher(spec: &ContentSpec, inclusive: bool) -> Result<Matcher<'_>, regex::Error> {
    let simple = |subgroups| Matcher::Simple {
        spec,
        subgroups,
        selector: spec.version.as_deref().map(Selector::parse),
    };
    match (spec.kind, inclusive) {
        (ContentMatch::Simple, _) | (ContentMatch::Module, false) => Ok(simple(false)),
        (ContentMatch::SubGroup, _) => Ok(simple(true)),
        (ContentMatch::Regex, _) | (ContentMatch::Module, true) => Ok(Matcher::Pattern {
            group: anchored(&spec.group)?,
            module: spec.module.as_deref().map(anchored).transpose()?,
            version: spec.version.as_deref().map(anchored).transpose()?,
        }),
    }
}

impl Matcher<'_> {
    fn matches(&self, inclusive: bool, (group, name): (&str, &str), version: Option<&str>) -> bool {
        match self {
            Self::Simple {
                spec,
                subgroups,
                selector,
            } => {
                let grouped = group
                    .strip_prefix(spec.group.as_str())
                    .is_some_and(|rest| rest.is_empty() || (*subgroups && rest.starts_with('.')));
                grouped
                    && spec.module.as_deref().is_none_or(|module| module == name)
                    && match version {
                        None => inclusive || spec.version.is_none(),
                        Some(version) => spec.version.as_deref().is_none_or(|wanted| {
                            wanted == version || selector.is_some_and(|selector| selector.accepts(version))
                        }),
                    }
            }
            Self::Pattern {
                group: pattern,
                module,
                version: versions,
            } => {
                pattern.is_match(group)
                    && module.as_ref().is_none_or(|module| module.is_match(name))
                    && match version {
                        None => inclusive || versions.is_none(),
                        Some(version) => versions.as_ref().is_none_or(|versions| versions.is_match(version)),
                    }
            }
        }
    }
}

fn is_snapshot(version: &str) -> bool {
    let timestamped = version.rsplit_once('-').is_some_and(|(rest, build)| {
        !build.is_empty()
            && build.bytes().all(|byte| byte.is_ascii_digit())
            && rest.rsplit_once('-').is_some_and(|(base, stamp)| {
                let bytes = stamp.as_bytes();
                !base.is_empty()
                    && bytes.len() == 15
                    && bytes[8] == b'.'
                    && bytes[..8].iter().chain(&bytes[9..]).all(u8::is_ascii_digit)
            })
    });
    version.ends_with(SNAPSHOT_SUFFIX) || timestamped
}

fn same(declared: &DeclaredValue, value: AttributeValue<'_>) -> bool {
    match (declared, value) {
        (DeclaredValue::Flag(left), AttributeValue::Flag(right)) => *left == right,
        (DeclaredValue::Number(left), AttributeValue::Number(right)) => *left == right,
        (DeclaredValue::Text(left), AttributeValue::Text(right)) => left == right,
        _ => false,
    }
}

pub struct Filter<'b> {
    skipped: bool,
    includes: Vec<Matcher<'b>>,
    excludes: Vec<Matcher<'b>>,
    maven: MavenContent,
}

type Compiled<'b> = (&'b [usize], Vec<Matcher<'b>>, Vec<Matcher<'b>>);

pub struct Filters<'b> {
    filters: Vec<Result<Filter<'b>, String>>,
    exclusive: Vec<Result<Compiled<'b>, String>>,
}

fn compiled(specs: &[ContentSpec], inclusive: bool) -> Result<Vec<Matcher<'_>>, String> {
    specs
        .iter()
        .map(|spec| matcher(spec, inclusive).map_err(|error| error.to_string()))
        .collect()
}

impl<'b> Filters<'b> {
    pub fn new(
        (contents, exclusive): (&'b [Content], &'b [Exclusive]),
        (configuration, consumer): (&str, &[Attribute<'_>]),
    ) -> Self {
        let filter = |content: &'b Content| {
            let named = |names: &Option<Vec<String>>| {
                names
                    .as_ref()
                    .map(|names| names.iter().any(|name| name == configuration))
            };
            let required = content.required.iter().any(|(name, values)| {
                let value = consumer
                    .iter()
                    .find(|(known, _)| known == name)
                    .map(|&(_, value)| value);
                !value.is_some_and(|value| values.iter().any(|declared| same(declared, value)))
            });
            Ok(Filter {
                skipped: named(&content.only_for) == Some(false) || named(&content.not_for) == Some(true) || required,
                includes: compiled(&content.includes, true)?,
                excludes: compiled(&content.excludes, false)?,
                maven: content.maven,
            })
        };
        Self {
            filters: contents.iter().map(filter).collect(),
            exclusive: exclusive
                .iter()
                .map(|exclusive| {
                    Ok((
                        exclusive.repositories.as_slice(),
                        compiled(&exclusive.includes, true)?,
                        compiled(&exclusive.includes, false)?,
                    ))
                })
                .collect(),
        }
    }

    pub fn allows(&self, index: usize, module: (&str, &str), version: Option<&str>) -> Result<bool, String> {
        let filter = self
            .filters
            .get(index)
            .map(Result::as_ref)
            .transpose()
            .map_err(ToOwned::to_owned)?;
        if filter.is_some_and(|filter| filter.skipped) {
            return Ok(false);
        }
        let (own_includes, own_excludes) = filter.map_or((&[][..], &[][..]), |filter| {
            (filter.includes.as_slice(), filter.excludes.as_slice())
        });
        let mut includes = !own_includes.is_empty();
        let mut included = own_includes
            .iter()
            .any(|matcher| matcher.matches(true, module, version));
        let mut excluded = own_excludes
            .iter()
            .any(|matcher| matcher.matches(false, module, version));
        for compiled in &self.exclusive {
            let (repositories, inclusive, exclusive) = compiled.as_ref().map_err(ToOwned::to_owned)?;
            if repositories.contains(&index) {
                includes = true;
                included |= inclusive.iter().any(|matcher| matcher.matches(true, module, version));
            } else {
                excluded |= exclusive.iter().any(|matcher| matcher.matches(false, module, version));
            }
        }
        let released = match (filter.map_or(MavenContent::All, |filter| filter.maven), version) {
            (MavenContent::ReleasesOnly, Some(version)) => !is_snapshot(version),
            (MavenContent::SnapshotsOnly, Some(version)) => is_snapshot(version),
            (MavenContent::All, _) | (_, None) => true,
        };
        Ok((!includes || included) && !excluded && released)
    }
}
