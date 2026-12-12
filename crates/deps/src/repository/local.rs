use std::{
    env, fs,
    path::{Path, PathBuf},
};

use raddle_model::{Build, Scope};
use roxmltree::Document;

use super::config::{
    ENV_PREFIX, GLOBAL_SETTINGS, LOCAL_REPOSITORY, LOCAL_REPOSITORY_DIR, M2_HOME, PLACEHOLDER_END, PLACEHOLDER_START,
    REPO_LOCAL, SYSTEM_REPO_LOCAL, UNPARSEABLE_SETTINGS, USER_MAVEN_DIR, USER_SETTINGS,
};

pub fn location(build: &Build) -> Result<PathBuf, String> {
    let property = |name: &str| build.properties().get(Scope::Build, name);
    if let Some(path) = property(REPO_LOCAL).or_else(|| property(SYSTEM_REPO_LOCAL)) {
        return Ok(PathBuf::from(path));
    }
    let user = env::home_dir().map(|home| home.join(USER_MAVEN_DIR));
    let personal = match &user {
        Some(dir) => local_repository(&dir.join(USER_SETTINGS))?,
        None => None,
    };
    let configured = match (personal, env::var_os(M2_HOME)) {
        (Some(path), _) => Some(path),
        (None, Some(home)) => local_repository(&PathBuf::from(home).join(GLOBAL_SETTINGS))?,
        (None, None) => None,
    };
    match configured {
        Some(path) => placeholders(path.trim(), property).map(|path| {
            let path = PathBuf::from(path);
            if path.has_root() && !path.is_absolute() {
                std::path::absolute(&path).unwrap_or(path)
            } else {
                path
            }
        }),
        None => Ok(user.unwrap_or_default().join(LOCAL_REPOSITORY_DIR)),
    }
}

fn local_repository(settings: &Path) -> Result<Option<String>, String> {
    let Ok(text) = fs::read_to_string(settings) else {
        return Ok(None);
    };
    let document = Document::parse(&text).map_err(|_| {
        let path = std::path::absolute(settings).unwrap_or_else(|_| settings.to_path_buf());
        format!("{UNPARSEABLE_SETTINGS}{}", path.display())
    })?;
    Ok(document
        .root_element()
        .children()
        .find(|node| node.has_tag_name(LOCAL_REPOSITORY))
        .map(|node| node.descendants().filter_map(|text| text.text()).collect::<String>())
        .filter(|path| !path.is_empty()))
}

fn placeholders<'p>(value: &str, property: impl Fn(&str) -> Option<&'p str>) -> Result<String, String> {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find(PLACEHOLDER_START)
        && let Some(end) = rest[start..].find(PLACEHOLDER_END).map(|end| start + end)
    {
        let name = &rest[start + PLACEHOLDER_START.len()..end];
        let replacement = match name.strip_prefix(ENV_PREFIX) {
            Some(variable) => env::var(variable).ok(),
            None => property(name).map(str::to_owned),
        };
        let Some(replacement) = replacement else {
            return Err(format!("Cannot resolve placeholder '{name}' in value '{value}'"));
        };
        out.push_str(&rest[..start]);
        out.push_str(&replacement);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{local_repository, placeholders};

    #[test]
    fn unparseable_settings_fail_like_gradle() {
        let dir = std::env::temp_dir().join("raddle-unparseable-settings");
        std::fs::create_dir_all(&dir).expect("temporary directory exists");
        let settings = dir.join("settings.xml");
        std::fs::write(&settings, "<settings>").expect("settings are written");
        assert_eq!(
            local_repository(&settings),
            Err(format!("Unable to parse local Maven settings: {}", settings.display()))
        );
        assert_eq!(local_repository(&dir.join("missing.xml")), Ok(None));
        std::fs::write(&settings, "<settings><localRepository/></settings>").expect("settings are written");
        assert_eq!(local_repository(&settings), Ok(None));
    }

    #[test]
    fn placeholders_resolve_like_gradle() {
        let property = |name: &str| (name == "repo").then_some("/m2");
        assert_eq!(placeholders("${repo}/local", property), Ok("/m2/local".to_owned()));
        assert_eq!(
            placeholders("${missing}/local", property),
            Err("Cannot resolve placeholder 'missing' in value '${missing}/local'".to_owned())
        );
        assert!(placeholders("${env.RADDLE_UNSET_VARIABLE}", property).is_err());
    }
}
