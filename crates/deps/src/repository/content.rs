use fixedbitset::FixedBitSet;
use raddle_model::{
    AttributeValue as DeclaredValue, Content, ContentMatch, ContentSpec, Exclusive, MavenContent, MetadataSource,
};

use super::{
    config::SNAPSHOT_SUFFIX,
    descriptor::{Attribute, AttributeValue},
    version::Selector,
};

fn matches(spec: &ContentSpec, inclusive: bool, (group, name): (&str, &str), version: Option<&str>) -> bool {
    let pattern = match (spec.kind, inclusive) {
        (ContentMatch::Regex, _) | (ContentMatch::Module, true) => spec.patterns.as_ref(),
        (ContentMatch::Simple | ContentMatch::SubGroup, _) | (ContentMatch::Module, false) => None,
    };
    if let Some(patterns) = pattern {
        return patterns.group.is_match(group)
            && patterns.module.as_ref().is_none_or(|module| module.is_match(name))
            && match version {
                None => inclusive || patterns.version.is_none(),
                Some(version) => patterns.version.as_ref().is_none_or(|wanted| wanted.is_match(version)),
            };
    }
    let subgroups = spec.kind == ContentMatch::SubGroup;
    let grouped = group
        .strip_prefix(spec.group.as_str())
        .is_some_and(|rest| rest.is_empty() || (subgroups && rest.starts_with('.')));
    grouped
        && spec.module.as_deref().is_none_or(|module| module == name)
        && match version {
            None => inclusive || spec.version.is_none(),
            Some(version) => spec
                .version
                .as_deref()
                .is_none_or(|wanted| wanted == version || Selector::parse(wanted).accepts(version)),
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

fn skips(content: &Content, (configuration, consumer): (&str, &[Attribute<'_>])) -> bool {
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
    named(&content.only_for) == Some(false) || named(&content.not_for) == Some(true) || required
}

pub struct Filters<'b> {
    skipped: FixedBitSet,
    contents: &'b [Content],
    exclusive: &'b [Exclusive],
}

impl<'b> Filters<'b> {
    pub fn new(
        (contents, exclusive): (&'b [Content], &'b [Exclusive]),
        (configuration, consumer): (&str, &[Attribute<'_>]),
    ) -> Self {
        let mut skipped = FixedBitSet::with_capacity(contents.len());
        contents
            .iter()
            .enumerate()
            .filter(|(_, content)| skips(content, (configuration, consumer)))
            .for_each(|(index, _)| skipped.insert(index));
        Self {
            skipped,
            contents,
            exclusive,
        }
    }

    pub fn sources(&self, index: usize) -> &'b [MetadataSource] {
        self.contents.get(index).map_or(&[], |content| &content.sources)
    }

    pub fn allows(&self, index: usize, module: (&str, &str), version: Option<&str>) -> bool {
        if self.skipped.contains(index) {
            return false;
        }
        let content = self.contents.get(index);
        let (own_includes, own_excludes) = content.map_or((&[][..], &[][..]), |content| {
            (content.includes.as_slice(), content.excludes.as_slice())
        });
        let mut includes = !own_includes.is_empty();
        let mut included = own_includes.iter().any(|spec| matches(spec, true, module, version));
        let mut excluded = own_excludes.iter().any(|spec| matches(spec, false, module, version));
        for exclusive in self.exclusive {
            if exclusive.repositories.contains(&index) {
                includes = true;
                included |= exclusive
                    .includes
                    .iter()
                    .any(|spec| matches(spec, true, module, version));
            } else {
                excluded |= exclusive
                    .includes
                    .iter()
                    .any(|spec| matches(spec, false, module, version));
            }
        }
        let released = match (content.map_or(MavenContent::All, |content| content.maven), version) {
            (MavenContent::ReleasesOnly, Some(version)) => !is_snapshot(version),
            (MavenContent::SnapshotsOnly, Some(version)) => is_snapshot(version),
            (MavenContent::All, _) | (_, None) => true,
        };
        (!includes || included) && !excluded && released
    }
}
