use super::{
    AttributeValue, Content, ContentMatch, ContentSpec, Deserialize, Exclusive, IndexMap, MavenContent, Spanned,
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
struct Specs {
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

impl Specs {
    fn into_specs(self) -> Vec<ContentSpec> {
        let group = |kind| {
            move |group| ContentSpec {
                kind,
                group,
                module: None,
                version: None,
            }
        };
        let module = |kind| {
            move |table: ModuleTable| ContentSpec {
                kind,
                group: table.group,
                module: Some(table.module),
                version: None,
            }
        };
        let version = |kind| {
            move |table: VersionTable| ContentSpec {
                kind,
                group: table.group,
                module: Some(table.module),
                version: Some(table.version),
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
            .collect()
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ContentFile {
    #[serde(default)]
    include: Specs,
    #[serde(default)]
    exclude: Specs,
    only_for_configurations: Option<Vec<String>>,
    not_for_configurations: Option<Vec<String>>,
    #[serde(default)]
    only_for_attribute: IndexMap<String, Vec<AttributeValue>>,
}

impl ContentFile {
    pub fn into_content(self, maven: MavenContent) -> Content {
        Content {
            includes: self.include.into_specs(),
            excludes: self.exclude.into_specs(),
            only_for: self.only_for_configurations,
            not_for: self.not_for_configurations,
            required: self.only_for_attribute.into_iter().collect(),
            maven,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExclusiveFile {
    pub repositories: Vec<Spanned<String>>,
    filter: Specs,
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
            includes: self.filter.into_specs(),
        })
    }
}
