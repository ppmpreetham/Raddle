use bumpalo::{Bump, collections::Vec as ArenaVec};

use super::{
    config::{
        BUNDLING_ATTRIBUTE, CATEGORY_ATTRIBUTE, COMPILE_SCOPES, DERIVED_ENFORCED_PLATFORM, DERIVED_PLATFORM,
        DOCS_TYPE_ATTRIBUTE, DOCUMENTATION_CATEGORY, ENFORCED_PLATFORM, EXTERNAL_BUNDLING, JAR_ELEMENTS, JAR_EXTENSION,
        JAR_PACKAGINGS, JAVA_API, JAVA_RUNTIME, LIBRARY_CATEGORY, LIBRARY_ELEMENTS_ATTRIBUTE, PLACEHOLDER_END,
        PLACEHOLDER_START, POM_EXTENSION, REGULAR_PLATFORM, RUNTIME_SCOPES, USAGE_ATTRIBUTE,
    },
    descriptor::{
        Attribute, AttributeValue, Capability, Dependency, Metadata, Options, Pin, Scoped, Variant, VariantFile,
    },
};

const fn library(usage: &'static str) -> [Attribute<'static>; 3] {
    [
        (USAGE_ATTRIBUTE, AttributeValue::Text(usage)),
        (LIBRARY_ELEMENTS_ATTRIBUTE, AttributeValue::Text(JAR_ELEMENTS)),
        (CATEGORY_ATTRIBUTE, AttributeValue::Text(LIBRARY_CATEGORY)),
    ]
}

const fn documentation(kind: &'static str) -> [Attribute<'static>; 4] {
    [
        (CATEGORY_ATTRIBUTE, AttributeValue::Text(DOCUMENTATION_CATEGORY)),
        (BUNDLING_ATTRIBUTE, AttributeValue::Text(EXTERNAL_BUNDLING)),
        (DOCS_TYPE_ATTRIBUTE, AttributeValue::Text(kind)),
        (USAGE_ATTRIBUTE, AttributeValue::Text(JAVA_RUNTIME)),
    ]
}

const fn platform(usage: &'static str, category: &'static str) -> [Attribute<'static>; 2] {
    [
        (USAGE_ATTRIBUTE, AttributeValue::Text(usage)),
        (CATEGORY_ATTRIBUTE, AttributeValue::Text(category)),
    ]
}

const COMPILE: [Attribute<'static>; 3] = library(JAVA_API);
const RUNTIME: [Attribute<'static>; 3] = library(JAVA_RUNTIME);
const SOURCES: [Attribute<'static>; 4] = documentation("sources");
const JAVADOC: [Attribute<'static>; 4] = documentation("javadoc");
const PLATFORM_COMPILE: [Attribute<'static>; 2] = platform(JAVA_API, REGULAR_PLATFORM);
const PLATFORM_RUNTIME: [Attribute<'static>; 2] = platform(JAVA_RUNTIME, REGULAR_PLATFORM);
const ENFORCED_COMPILE: [Attribute<'static>; 2] = platform(JAVA_API, ENFORCED_PLATFORM);
const ENFORCED_RUNTIME: [Attribute<'static>; 2] = platform(JAVA_RUNTIME, ENFORCED_PLATFORM);

fn file<'a>(arena: &'a Bump, (name, version): (&str, &str), classifier: Option<&str>, extension: &str) -> &'a str {
    let (separator, classifier) = classifier.map_or(("", ""), |classifier| ("-", classifier));
    bumpalo::format!(in arena, "{}-{}{}{}.{}", name, version, separator, classifier, extension).into_bump_str()
}

pub fn main_files<'a>(arena: &'a Bump, metadata: &Metadata<'a>, module: (&str, &str)) -> &'a [VariantFile<'a>] {
    if metadata.relocated {
        return &[];
    }
    let jar = file(arena, module, None, JAR_EXTENSION);
    let packaging = metadata.packaging;
    let (name, optional, fallback) = if packaging == POM_EXTENSION {
        (jar, true, None)
    } else if JAR_PACKAGINGS.contains(&packaging)
        || (packaging.starts_with(PLACEHOLDER_START) && packaging.ends_with(PLACEHOLDER_END))
    {
        (jar, false, None)
    } else {
        (file(arena, module, None, packaging), false, Some(jar))
    };
    arena.alloc_slice_copy(&[VariantFile {
        name,
        url: name,
        ivy: None,
        optional,
        fallback,
    }])
}

fn scoped<'a>(
    arena: &'a Bump,
    maven: &[Scoped<'a>],
    scopes: &[&str],
    constraint: bool,
    forced: bool,
) -> &'a [Dependency<'a>] {
    let selected = maven
        .iter()
        .filter(|(dependency, scope)| dependency.constraint == constraint && scopes.contains(scope))
        .map(|(dependency, _)| Dependency {
            options: Options {
                pin: if forced { Pin::Forced } else { dependency.options.pin },
                ..dependency.options
            },
            ..*dependency
        });
    ArenaVec::from_iter_in(selected, arena).into_bump_slice()
}

pub fn derived<'a>(
    arena: &'a Bump,
    metadata: &'a Metadata<'a>,
    (group, name, version): (&'a str, &'a str, &'a str),
) -> &'a Metadata<'a> {
    let Some(maven) = metadata.maven.filter(|_| metadata.variants.is_empty()) else {
        return metadata;
    };
    let module = (name, version);
    let files = main_files(arena, metadata, module);
    let documentation = |kind: &str| {
        let name = file(arena, module, Some(kind), JAR_EXTENSION);
        &*arena.alloc_slice_copy(&[VariantFile {
            name,
            url: name,
            ivy: None,
            optional: true,
            fallback: None,
        }])
    };
    let shadowed = |appendix: &'a str| {
        &*arena.alloc_slice_copy(&[Capability {
            group,
            name,
            version: Some(version),
            appendix,
        }])
    };
    let library =
        |name: &'a str, attributes: &'a [Attribute<'a>], scopes: &[&str], files: &'a [VariantFile<'a>]| Variant {
            name,
            attributes,
            dependencies: scoped(arena, maven, scopes, false, false),
            files,
            capabilities: &[],
            ivy: None,
        };
    let platform = |name: &'a str, attributes: &'a [Attribute<'a>], scopes: &[&str], enforced: bool| Variant {
        name,
        attributes,
        dependencies: scoped(arena, maven, scopes, true, enforced),
        files,
        capabilities: shadowed(if enforced {
            DERIVED_ENFORCED_PLATFORM
        } else {
            DERIVED_PLATFORM
        }),
        ivy: None,
    };
    let variants = [
        library("compile", &COMPILE, &COMPILE_SCOPES, files),
        library("runtime", &RUNTIME, &RUNTIME_SCOPES, files),
        library("sources", &SOURCES, &RUNTIME_SCOPES, documentation("sources")),
        library("javadoc", &JAVADOC, &RUNTIME_SCOPES, documentation("javadoc")),
        platform("platform-compile", &PLATFORM_COMPILE, &COMPILE_SCOPES, false),
        platform("platform-runtime", &PLATFORM_RUNTIME, &RUNTIME_SCOPES, false),
        platform("enforced-platform-compile", &ENFORCED_COMPILE, &COMPILE_SCOPES, true),
        platform("enforced-platform-runtime", &ENFORCED_RUNTIME, &RUNTIME_SCOPES, true),
    ];
    arena.alloc(Metadata {
        variants: arena.alloc_slice_copy(&variants),
        ..*metadata
    })
}
