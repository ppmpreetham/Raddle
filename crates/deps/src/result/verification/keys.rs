use std::path::{Path, PathBuf};

use roxmltree::Node;

use super::{
    HKP_PORT, HKP_SCHEME, KEY_LOOKUP, KEY_SERVERS, KEYRING_FILES, MINIMUM_FINGERPRINT, Problem, Trusted,
    VerificationError, children, flag,
    signature::{self, Keyring, Rules},
    trusted,
};

pub struct Keys<'d> {
    verify: bool,
    servers: Option<Vec<&'d str>>,
    trusted: Vec<(Trusted<'d>, &'d str)>,
    ignored: Vec<&'d str>,
    keyring: Keyring,
}

fn keyring(root: &Path, format: Option<&str>) -> PathBuf {
    let dir = root.join("gradle");
    let [binary, armored] = KEYRING_FILES;
    match format.map(str::trim) {
        Some(format) if format.eq_ignore_ascii_case("armored") => dir.join(armored),
        Some(format) if format.eq_ignore_ascii_case("binary") => dir.join(binary),
        _ if dir.join(binary).is_file() => dir.join(binary),
        _ => dir.join(armored),
    }
}

fn url(server: &str, id: &str) -> String {
    let (scheme, rest) = server.split_once("://").unwrap_or(("https", server));
    let host = rest.split('/').next().unwrap_or(rest);
    if server.starts_with(HKP_SCHEME) {
        let host = host.split(':').next().unwrap_or(host);
        return format!("http://{host}:{HKP_PORT}{KEY_LOOKUP}{id}");
    }
    format!("{scheme}://{host}{KEY_LOOKUP}{id}")
}

impl<'d> Keys<'d> {
    pub fn new(configuration: Option<Node<'d, 'd>>, root: &Path) -> Result<Self, VerificationError> {
        let section = |name| configuration.into_iter().flat_map(move |node| children(node, name));
        let mut keys = Vec::new();
        for key in section("trusted-keys").flat_map(|keys| children(keys, "trusted-key")) {
            let id = key.attribute("id").ok_or(VerificationError::Missing("id"))?;
            let declared = |node: Node<'_, '_>| {
                ["group", "name", "version", "file"]
                    .iter()
                    .any(|name| node.attribute(*name).is_some())
            };
            for entry in std::iter::once(key)
                .chain(children(key, "trusting"))
                .filter(|node| declared(*node))
            {
                if id.len() < MINIMUM_FINGERPRINT {
                    return Err(VerificationError::ShortKey(id.to_owned()));
                }
                keys.push((trusted(entry)?, id));
            }
        }
        let servers = section("key-servers").next();
        let enabled = servers
            .and_then(|node| node.attribute("enabled"))
            .is_none_or(|enabled| enabled.eq_ignore_ascii_case("true"));
        let format = section("keyring-format").next().and_then(|node| node.text());
        Ok(Self {
            verify: flag(configuration, "verify-signatures", false),
            servers: enabled.then(|| {
                servers
                    .into_iter()
                    .flat_map(|node| children(node, "key-server"))
                    .filter_map(|server| server.attribute("uri"))
                    .collect()
            }),
            trusted: keys,
            ignored: section("ignored-keys")
                .flat_map(|keys| children(keys, "ignored-key"))
                .filter_map(|key| key.attribute("id"))
                .collect(),
            keyring: Keyring::load(Some(&keyring(root, format))),
        })
    }

    pub const fn verifies(&self) -> bool {
        self.verify
    }

    pub const fn servers_disabled(&self) -> bool {
        self.servers.is_none()
    }

    pub fn check(
        &mut self,
        (coordinates, file): ((&str, &str, &str), &str),
        artifact: Option<Node<'_, '_>>,
        paths: (&Path, &Path),
        download: &mut impl FnMut(&str, &str) -> Option<PathBuf>,
    ) -> Option<Problem> {
        let declared = |name| artifact.into_iter().flat_map(move |node| children(node, name));
        let trusted = |id: &str| {
            declared("pgp")
                .filter_map(|key| key.attribute("value"))
                .any(|key| key.eq_ignore_ascii_case(id))
                || self
                    .trusted
                    .iter()
                    .any(|(rule, key)| key.eq_ignore_ascii_case(id) && rule.matches(coordinates, file))
        };
        let ignored = |id: &str| {
            declared("ignored-keys")
                .flat_map(|keys| children(keys, "ignored-key"))
                .filter_map(|key| key.attribute("id"))
                .chain(self.ignored.iter().copied())
                .any(|key| key.eq_ignore_ascii_case(id))
        };
        let rules = Rules {
            trusted: &trusted,
            ignored: &ignored,
        };
        let servers = self.servers.as_deref();
        let mut lookup = |id: &str| {
            let servers = servers?;
            let defaults = KEY_SERVERS.as_slice();
            let listed = if servers.is_empty() { defaults } else { servers };
            listed.iter().find_map(|server| download(&url(server, id), id))
        };
        signature::verify(paths, &mut self.keyring, &mut lookup, &rules)
    }
}
