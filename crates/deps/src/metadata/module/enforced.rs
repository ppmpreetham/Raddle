use super::{
    ArenaVec, AttributeValue, Bump, CATEGORY_ATTRIBUTE, Capability, Coordinates, Dependency, ENFORCED_APPENDIX,
    ENFORCED_PLATFORM, ENFORCED_PREFIX, Options, Pin, Variant,
};

pub fn variant<'a>(arena: &'a Bump, variant: &Variant<'a>, module: Coordinates<'a>, version: &'a str) -> Variant<'a> {
    let attributes = ArenaVec::from_iter_in(
        variant.attributes.iter().map(|&(name, value)| match name {
            CATEGORY_ATTRIBUTE => (name, AttributeValue::Text(ENFORCED_PLATFORM)),
            _ => (name, value),
        }),
        arena,
    );
    let mut name = String::from(ENFORCED_PREFIX);
    name.extend(variant.name.chars().next().into_iter().flat_map(char::to_uppercase));
    name.push_str(&variant.name[variant.name.chars().next().map_or(0, char::len_utf8)..]);
    let forced = ArenaVec::from_iter_in(
        variant.dependencies.iter().map(|dependency| Dependency {
            options: Options {
                pin: Pin::Forced,
                ..dependency.options
            },
            ..*dependency
        }),
        arena,
    );
    Variant {
        name: arena.alloc_str(&name),
        attributes: attributes.into_bump_slice(),
        dependencies: forced.into_bump_slice(),
        capabilities: arena.alloc_slice_copy(&[Capability {
            group: module.group,
            name: module.name,
            version: Some(version),
            appendix: ENFORCED_APPENDIX,
        }]),
        ..*variant
    }
}
