use std::collections::BTreeMap;

use serde::Deserialize;

use super::{
    Plugin,
    config::CLEAN_RULE_PREFIX,
    dependencies::ConfigurationFile,
    file::TaskFile,
    name::{Configuration, Name, Task},
};

pub type TaskFiles = BTreeMap<Name<Task>, TaskFile>;

pub type ConfigurationFiles = BTreeMap<Name<Configuration>, ConfigurationFile>;

#[derive(Deserialize)]
struct Fragment {
    #[serde(default)]
    tasks: TaskFiles,
    #[serde(default)]
    configurations: ConfigurationFiles,
}

const fn fragment(plugin: Plugin) -> &'static str {
    match plugin {
        Plugin::Base => include_str!("plugins/base.toml"),
        Plugin::JvmEcosystem => include_str!("plugins/jvm-ecosystem.toml"),
        Plugin::Java => include_str!("plugins/java.toml"),
    }
}

fn parsed(plugin: Plugin) -> Fragment {
    toml::from_str(fragment(plugin)).expect("built-in plugins are valid build fragments")
}

pub fn apply(plugins: &[Plugin], declared: TaskFiles) -> Result<TaskFiles, Name<Task>> {
    merged(
        plugins.iter().flat_map(|&plugin| parsed(plugin).tasks),
        declared,
        TaskFile::declares_type,
        TaskFile::configure,
    )
}

pub fn configurations(plugins: &[Plugin], declared: ConfigurationFiles) -> ConfigurationFiles {
    let applied = plugins.iter().flat_map(|&plugin| parsed(plugin).configurations);
    merged(applied, declared, |_| false, ConfigurationFile::configure).unwrap_or_default()
}

fn merged<K: Ord, V>(
    applied: impl Iterator<Item = (K, V)>,
    declared: BTreeMap<K, V>,
    replaces: impl Fn(&V) -> bool,
    configure: impl Fn(V, V) -> V,
) -> Result<BTreeMap<K, V>, K> {
    let mut merged = BTreeMap::new();
    applied.for_each(|(name, value)| {
        let value = match merged.remove(&name) {
            Some(base) => configure(base, value),
            None => value,
        };
        merged.insert(name, value);
    });
    declared.into_iter().try_for_each(|(name, value)| {
        let value = match merged.remove(&name) {
            Some(_) if replaces(&value) => return Err(name),
            Some(base) => configure(base, value),
            None => value,
        };
        merged.insert(name, value);
        Ok(())
    })?;
    Ok(merged)
}

pub fn clean_rule(target: &str) -> Option<String> {
    let mut chars = target.chars();
    let first = chars.next()?;
    let mut upper = first.to_uppercase();
    let capital = upper
        .next()
        .filter(|capital| upper.next().is_none() && !capital.is_lowercase())?;
    capital
        .to_lowercase()
        .eq([first])
        .then(|| format!("{CLEAN_RULE_PREFIX}{capital}{}", chars.as_str()))
}

#[cfg(test)]
mod tests {
    use strum::IntoEnumIterator;

    use super::{Plugin, clean_rule, parsed};

    #[test]
    fn built_in_plugins_parse() {
        assert!(Plugin::iter().all(|plugin| plugin == Plugin::JvmEcosystem || !parsed(plugin).tasks.is_empty()));
    }

    #[test]
    fn clean_rule_names_follow_gradle() {
        assert_eq!(
            ["jar", "Jar", "compileJava", "1x", ""].map(clean_rule),
            [
                Some("cleanJar".to_owned()),
                None,
                Some("cleanCompileJava".to_owned()),
                Some("clean1x".to_owned()),
                None
            ]
        );
    }
}
