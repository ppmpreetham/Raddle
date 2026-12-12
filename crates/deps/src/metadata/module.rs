mod enforced;
mod json;

use std::{borrow::Cow, fs, path::Path};

use bumpalo::{Bump, collections::Vec as ArenaVec};
use json::{AttributeJson, Attributes, CapabilityJson, DependencyJson, ModuleFile, Text, VariantJson, VersionJson};

use super::{
    config,
    config::{
        BACKSLASH, CATEGORY_ATTRIBUTE, ENFORCED_APPENDIX, ENFORCED_PLATFORM, ENFORCED_PREFIX, FORMAT_VERSION,
        LEGACY_USAGES, LIBRARY_ELEMENTS_ATTRIBUTE, REGULAR_PLATFORM, STATUS_ATTRIBUTE, USAGE_ATTRIBUTE, WILDCARD,
    },
    descriptor::{
        Artifact, Attribute, AttributeValue, Capability, CapabilitySelector, Coordinates, Dependency, Exclude, Options,
        Pin, Target, Variant, VariantFile,
    },
    version::{Requested, Rich},
};

type Parsed<'a> = (&'a [Variant<'a>], Option<&'a str>, &'a [Attribute<'a>]);

struct Arena<'a>(&'a Bump);

impl<'a> Arena<'a> {
    fn text(&self, text: Text<'a>) -> &'a str {
        match text {
            Cow::Borrowed(text) => text,
            Cow::Owned(text) => self.0.alloc_str(&text),
        }
    }

    fn defined(&self, text: Option<Text<'a>>, name: &str, at: &str) -> Result<&'a str, String> {
        text.filter(|text| !text.is_empty())
            .map(|text| self.text(text))
            .ok_or_else(|| format!("missing '{name}' at {at}"))
    }

    fn attributes(&self, attributes: Attributes<'a>) -> &'a [Attribute<'a>] {
        let mut elements = None;
        let mut values = ArenaVec::with_capacity_in(attributes.len() + 1, self.0);
        attributes.into_iter().for_each(|(name, value)| {
            let name = self.text(name);
            let value = match value {
                AttributeJson::Flag(flag) => AttributeValue::Flag(flag),
                AttributeJson::Number(number) => AttributeValue::Number(number),
                AttributeJson::Text(text) => {
                    let text = self.text(text);
                    let legacy = (name == USAGE_ATTRIBUTE)
                        .then(|| {
                            LEGACY_USAGES
                                .iter()
                                .find_map(|(suffix, kind)| Some((text.strip_suffix(suffix)?, *kind)))
                        })
                        .flatten();
                    AttributeValue::Text(legacy.map_or(text, |(usage, kind)| {
                        elements = Some(kind);
                        usage
                    }))
                }
            };
            values.push((name, value));
        });
        if let Some(kind) = elements.filter(|_| !values.iter().any(|(name, _)| *name == LIBRARY_ELEMENTS_ATTRIBUTE)) {
            values.push((LIBRARY_ELEMENTS_ATTRIBUTE, AttributeValue::Text(kind)));
        }
        values.into_bump_slice()
    }

    fn version(&self, version: VersionJson<'a>) -> Requested<'a> {
        let VersionJson {
            requires,
            prefers,
            strictly,
            rejects,
        } = version;
        if prefers.is_empty() && strictly.is_empty() && rejects.is_empty() {
            return Requested::Required(self.text(requires));
        }
        Requested::Rich(self.0.alloc(Rich {
            required: self.text(requires),
            preferred: self.text(prefers),
            strict: self.text(strictly),
            rejected:
                ArenaVec::from_iter_in(rejects.into_iter().map(|reject| self.text(reject)), self.0).into_bump_slice(),
        }))
    }

    fn dependency(&self, dependency: DependencyJson<'a>, constraint: bool, at: &str) -> Result<Dependency<'a>, String> {
        let group = self.defined(dependency.group, "group", at)?;
        let name = self.defined(dependency.module, "module", at)?;
        let artifact = dependency
            .third_party_compatibility
            .and_then(|compatibility| compatibility.artifact_selector)
            .map(|selector| {
                self.defined(selector.name, "name", at)?;
                let kind = self.defined(selector.kind, "type", at)?;
                Ok::<_, String>(Artifact {
                    classifier: selector.classifier.map(|classifier| self.text(classifier)),
                    extension: Some(selector.extension.map_or(kind, |extension| self.text(extension))),
                })
            })
            .transpose()?;
        let named = |value: Option<Text<'a>>| value.map(|value| self.text(value)).filter(|value| *value != WILDCARD);
        let excludes = dependency.excludes.into_iter().map(|exclude| Exclude {
            group: named(exclude.group),
            module: named(exclude.module),
        });
        let mut capabilities = ArenaVec::with_capacity_in(dependency.requested_capabilities.len(), self.0);
        for capability in dependency.requested_capabilities {
            capabilities.push(CapabilitySelector::Specific {
                group: self.defined(capability.group, "group", at)?,
                name: self.defined(capability.name, "name", at)?,
            });
        }
        Ok(Dependency {
            target: Target::Module {
                module: Coordinates { group, name },
                version: self.version(dependency.version),
            },
            configuration: None,
            artifact,
            transitive: !constraint,
            constraint,
            options: Options {
                endorse: dependency.endorse_strict_versions,
                reason: dependency.reason.map(|reason| self.text(reason)),
                ..Options::default()
            },
            excludes: ArenaVec::from_iter_in(excludes, self.0).into_bump_slice(),
            attributes: self.attributes(dependency.attributes),
            capabilities: capabilities.into_bump_slice(),
        })
    }

    fn capabilities(&self, capabilities: Vec<CapabilityJson<'a>>, at: &str) -> Result<&'a [Capability<'a>], String> {
        let capabilities = capabilities
            .into_iter()
            .map(|capability| {
                Ok(Capability {
                    group: self.defined(capability.group, "group", at)?,
                    name: self.defined(capability.name, "name", at)?,
                    version: Some(self.defined(capability.version, "version", at)?),
                    appendix: "",
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(self.0.alloc_slice_copy(&capabilities))
    }

    fn variant(&self, variant: VariantJson<'a>, index: usize) -> Result<Variant<'a>, String> {
        let at = format!("variants/{index}");
        let name = self.defined(variant.name, "name", &at)?;
        let attributes = self.attributes(variant.attributes);
        let files = variant
            .files
            .into_iter()
            .map(|file| {
                let url = self.defined(file.url, "url", &at)?;
                if !is_relative_file_url(url) {
                    return Err(format!(
                        "invalid 'url' at {at}/files: '{url}' must be a relative path that uses '/' as separator"
                    ));
                }
                Ok(VariantFile {
                    name: self.defined(file.name, "name", &at)?,
                    url,
                    ivy: None,
                    optional: false,
                    fallback: None,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut dependencies = ArenaVec::new_in(self.0);
        if let Some(location) = variant.available_at {
            if !variant.dependency_constraints.is_empty() {
                return Err("A variant declared with available-at cannot declare dependency constraints".to_owned());
            }
            if !files.is_empty() {
                return Err("A variant declared with available-at cannot declare files".to_owned());
            }
            let at = format!("{at}/available-at");
            self.defined(location.url, "url", &at)?;
            dependencies.push(Dependency {
                target: Target::Module {
                    module: Coordinates {
                        group: self.defined(location.group, "group", &at)?,
                        name: self.defined(location.module, "module", &at)?,
                    },
                    version: Requested::Required(self.defined(location.version, "version", &at)?),
                },
                configuration: None,
                artifact: None,
                transitive: true,
                constraint: false,
                options: Options::default(),
                excludes: &[],
                attributes: &[],
                capabilities: &[],
            });
        }
        if variant.listed_last {
            dependencies.clear();
        }
        let listed = if dependencies.is_empty() {
            variant.dependencies
        } else {
            Vec::new()
        };
        let listed = listed
            .into_iter()
            .enumerate()
            .map(|(index, dependency)| (dependency, false, format!("{at}/dependencies/{index}")));
        let constraints = variant
            .dependency_constraints
            .into_iter()
            .enumerate()
            .map(|(index, dependency)| (dependency, true, format!("{at}/dependencyConstraints/{index}")));
        listed.chain(constraints).try_for_each(|(dependency, constraint, at)| {
            let dependency = self.dependency(dependency, constraint, &at)?;
            if !dependencies.contains(&dependency) {
                dependencies.push(dependency);
            }
            Ok::<_, String>(())
        })?;
        Ok(Variant {
            name,
            attributes,
            dependencies: dependencies.into_bump_slice(),
            files: self.0.alloc_slice_copy(&files),
            capabilities: self.capabilities(variant.capabilities, &at)?,
            ivy: None,
        })
    }
}

pub fn parse<'a>(
    arena: &'a Bump,
    path: &Path,
    module: Coordinates<'a>,
    version: &'a str,
) -> Result<Parsed<'a>, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let text = arena.alloc_str(&text);
    let file: ModuleFile<'a> = serde_json::from_str(text).map_err(|error| {
        let mut text = error.to_string();
        let position = format!(" at line {} column {}", error.line(), error.column());
        if let Some(end) = text.strip_suffix(position.as_str()).map(str::len) {
            text.truncate(end);
        }
        text
    })?;
    let builder = Arena(arena);
    let component = builder.attributes(file.component.attributes);
    let status = component.iter().find_map(|&(name, value)| match value {
        AttributeValue::Text(text) if name == STATUS_ATTRIBUTE => Some(text),
        AttributeValue::Text(_) | AttributeValue::Flag(_) | AttributeValue::Number(_) => None,
    });
    let attributes = ArenaVec::from_iter_in(
        component.iter().copied().filter(|&(name, _)| name != STATUS_ATTRIBUTE),
        arena,
    )
    .into_bump_slice();
    let format = file.format_version;
    let variants = file
        .variants
        .into_iter()
        .enumerate()
        .map(|(index, variant)| builder.variant(variant, index))
        .collect::<Result<Vec<_>, String>>()
        .map_err(|message| match format.as_ref() {
            FORMAT_VERSION => message,
            other => format!(
                "unsupported format version '{other}' specified in module metadata. This version of Gradle supports format version {FORMAT_VERSION}."
            ),
        })?;
    let mut all = ArenaVec::from_iter_in(variants.iter().copied(), arena);
    variants
        .iter()
        .filter(|variant| variant.capabilities.is_empty())
        .filter(|variant| {
            variant
                .attributes
                .iter()
                .any(|&(name, value)| name == CATEGORY_ATTRIBUTE && value == AttributeValue::Text(REGULAR_PLATFORM))
        })
        .for_each(|variant| all.push(enforced::variant(arena, variant, module, version)));
    Ok((all.into_bump_slice(), status, attributes))
}

fn is_relative_file_url(url: &str) -> bool {
    let scheme = url.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    !url.starts_with('/') && !url.contains(BACKSLASH) && !scheme
}
