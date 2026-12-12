use regex::Regex;

use super::{
    AttributeValue, Content, ContentMatch, ContentSpec, Deserialize, Exclusive, IndexMap, MavenContent, MetadataSource,
    Patterns, Spanned,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleTable {
    group: String,
    module: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionTable {
    group: String,
    module: String,
    version: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct SpecsTable {
    #[serde(default)]
    group: Vec<String>,
    #[serde(default)]
    group_and_subgroups: Vec<String>,
    #[serde(default)]
    group_by_regex: Vec<String>,
    #[serde(default)]
    module: Vec<ModuleTable>,
    #[serde(default)]
    module_by_regex: Vec<ModuleTable>,
    #[serde(default)]
    version: Vec<VersionTable>,
    #[serde(default)]
    version_by_regex: Vec<VersionTable>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "SpecsTable")]
struct Specs<const INCLUSIVE: bool>(Vec<ContentSpec>);

fn anchored(pattern: &str) -> Result<Regex, regex::Error> {
    Regex::new(&format!("^(?:{pattern})$"))
}

fn compiled(mut spec: ContentSpec, inclusive: bool) -> Result<ContentSpec, regex::Error> {
    if spec.kind == ContentMatch::Regex || (inclusive && spec.kind == ContentMatch::Module) {
        spec.patterns = Some(Patterns {
            group: anchored(&spec.group)?,
            module: spec.module.as_deref().map(anchored).transpose()?,
            version: spec.version.as_deref().map(anchored).transpose()?,
        });
    }
    Ok(spec)
}

impl<const INCLUSIVE: bool> TryFrom<SpecsTable> for Specs<INCLUSIVE> {
    type Error = regex::Error;

    fn try_from(table: SpecsTable) -> Result<Self, regex::Error> {
        table
            .into_specs()
            .map(|spec| compiled(spec, INCLUSIVE))
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

impl SpecsTable {
    fn into_specs(self) -> impl Iterator<Item = ContentSpec> {
        let group = |kind| {
            move |group| ContentSpec {
                kind,
                group,
                module: None,
                version: None,
                patterns: None,
            }
        };
        let module = |kind| {
            move |table: ModuleTable| ContentSpec {
                kind,
                group: table.group,
                module: Some(table.module),
                version: None,
                patterns: None,
            }
        };
        let version = |kind| {
            move |table: VersionTable| ContentSpec {
                kind,
                group: table.group,
                module: Some(table.module),
                version: Some(table.version),
                patterns: None,
            }
        };
        self.group
            .into_iter()
            .map(group(ContentMatch::Simple))
            .chain(self.group_and_subgroups.into_iter().map(group(ContentMatch::SubGroup)))
            .chain(self.group_by_regex.into_iter().map(group(ContentMatch::Regex)))
            .chain(self.module.into_iter().map(module(ContentMatch::Module)))
            .chain(self.module_by_regex.into_iter().map(module(ContentMatch::Regex)))
            .chain(self.version.into_iter().map(version(ContentMatch::Simple)))
            .chain(self.version_by_regex.into_iter().map(version(ContentMatch::Regex)))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ContentFile {
    #[serde(default)]
    include: Specs<true>,
    #[serde(default)]
    exclude: Specs<false>,
    only_for_configurations: Option<Vec<String>>,
    not_for_configurations: Option<Vec<String>>,
    #[serde(default)]
    only_for_attribute: IndexMap<String, Vec<AttributeValue>>,
}

impl ContentFile {
    pub fn content(&self, (maven, sources): (MavenContent, Vec<MetadataSource>)) -> Content {
        Content {
            includes: self.include.0.as_slice().to_vec(),
            excludes: self.exclude.0.as_slice().to_vec(),
            only_for: self.only_for_configurations.as_deref().map(<[String]>::to_vec),
            not_for: self.not_for_configurations.as_deref().map(<[String]>::to_vec),
            required: self
                .only_for_attribute
                .iter()
                .map(|(name, values)| (name.as_str().to_owned(), values.as_slice().to_vec()))
                .collect(),
            maven,
            sources,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExclusiveFile {
    pub repositories: Vec<Spanned<String>>,
    filter: Specs<true>,
}

impl ExclusiveFile {
    pub fn resolved(self, names: &[String]) -> Result<Exclusive, Spanned<String>> {
        let repositories = self
            .repositories
            .into_iter()
            .map(|name| names.iter().position(|known| known == name.get_ref()).ok_or(name))
            .collect::<Result<_, _>>()?;
        Ok(Exclusive {
            repositories,
            includes: self.filter.0,
        })
    }
}
