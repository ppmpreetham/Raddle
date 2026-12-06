use std::collections::BTreeMap;

use serde::Deserialize;

use super::{
    Plugin,
    config::CLEAN_RULE_PREFIX,
    file::TaskFile,
    name::{Name, Task},
};

pub type TaskFiles = BTreeMap<Name<Task>, TaskFile>;

#[derive(Deserialize)]
struct Fragment {
    tasks: TaskFiles,
}

const fn fragment(plugin: Plugin) -> &'static str {
    match plugin {
        Plugin::Base => include_str!("plugins/base.toml"),
        Plugin::JvmEcosystem => include_str!("plugins/jvm-ecosystem.toml"),
    }
}

fn tasks(plugin: Plugin) -> TaskFiles {
    toml::from_str::<Fragment>(fragment(plugin))
        .map(|fragment| fragment.tasks)
        .expect("built-in plugins are valid build fragments")
}

pub fn apply(plugins: &[Plugin], mut declared: TaskFiles) -> Result<TaskFiles, Name<Task>> {
    let mut applied =
        plugins
            .iter()
            .flat_map(|&plugin| tasks(plugin))
            .try_fold(TaskFiles::new(), |mut applied, (name, task)| {
                let task = match declared.remove(&name) {
                    Some(configuration) if configuration.declares_type() => return Err(name),
                    Some(configuration) => task.configure(configuration),
                    None => task,
                };
                applied.insert(name, task);
                Ok(applied)
            })?;
    applied.append(&mut declared);
    Ok(applied)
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

    use super::{Plugin, clean_rule, tasks};

    #[test]
    fn built_in_plugins_parse() {
        assert!(Plugin::iter().all(|plugin| plugin == Plugin::JvmEcosystem || !tasks(plugin).is_empty()));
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
