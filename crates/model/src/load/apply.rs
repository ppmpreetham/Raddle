use std::{collections::BTreeMap, ops::Range};

use serde::Deserialize;
use toml::Spanned;

use super::{
    Feature, Plugin,
    config::{APPLICATION_EXTENSION, CLEAN_RULE_PREFIX},
    dependencies::ConfigurationFile,
    file::{ApplicationFile, TaskFile},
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
        Plugin::Application => include_str!("plugins/application.toml"),
        Plugin::Publishing | Plugin::MavenPublish => "",
    }
}

const fn feature(feature: Feature) -> &'static str {
    match feature {
        Feature::JavadocJar => include_str!("plugins/javadoc-jar.toml"),
        Feature::SourcesJar => include_str!("plugins/sources-jar.toml"),
    }
}

pub fn apply(
    (plugins, features): (&[Plugin], impl Iterator<Item = Feature>),
    tasks: TaskFiles,
    configurations: ConfigurationFiles,
) -> Result<(TaskFiles, ConfigurationFiles), Name<Task>> {
    let (mut applied, mut configured) = (TaskFiles::new(), ConfigurationFiles::new());
    let fragments = plugins.iter().map(|&plugin| fragment(plugin));
    fragments.chain(features.map(feature)).for_each(|text| {
        let fragment: Fragment = toml::from_str(text).expect("built-in plugins are valid build fragments");
        merge(&mut configured, fragment.configurations, ConfigurationFile::configure);
        merge(&mut applied, fragment.tasks, TaskFile::configure);
    });
    let (retyped, tasks): (TaskFiles, TaskFiles) = tasks
        .into_iter()
        .partition(|(name, task)| task.declares_type() && applied.contains_key(name));
    if let Some((name, _)) = retyped.into_iter().next() {
        return Err(name);
    }
    merge(&mut configured, configurations, ConfigurationFile::configure);
    merge(&mut applied, tasks, TaskFile::configure);
    Ok((applied, configured))
}

pub fn application(
    extension: Option<Spanned<ApplicationFile>>,
    plugins: &[Plugin],
    (tasks, project): (&mut TaskFiles, &str),
) -> Result<(), (&'static str, Range<usize>)> {
    match (extension, plugins.contains(&Plugin::Application)) {
        (Some(extension), false) => Err((APPLICATION_EXTENSION, extension.span())),
        (extension, true) => {
            extension.map_or_default(Spanned::into_inner).configure(tasks, project);
            Ok(())
        }
        (None, false) => Ok(()),
    }
}

fn merge<K: Ord, V>(into: &mut BTreeMap<K, V>, values: BTreeMap<K, V>, configure: impl Fn(V, V) -> V) {
    values.into_iter().for_each(|(name, value)| {
        let value = match into.remove(&name) {
            Some(base) => configure(base, value),
            None => value,
        };
        into.insert(name, value);
    });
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

    use super::{Feature, Fragment, Plugin, clean_rule, feature, fragment};

    #[test]
    fn built_in_plugins_parse() {
        assert!(Plugin::iter().all(|plugin| {
            toml::from_str::<Fragment>(fragment(plugin))
                .is_ok_and(|parsed| {
                    matches!(plugin, Plugin::JvmEcosystem | Plugin::Publishing | Plugin::MavenPublish)
                        || !parsed.tasks.is_empty()
                })
        }));
        assert!(
            [Feature::JavadocJar, Feature::SourcesJar]
                .into_iter()
                .all(|built| toml::from_str::<Fragment>(feature(built)).is_ok_and(|parsed| !parsed.tasks.is_empty()))
        );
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
