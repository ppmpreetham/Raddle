use std::{
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

use sha1::{Digest, Sha1};
use ureq::{Agent, Error, http::StatusCode};

use super::{
    config::{FILES_STORE, LISTINGS_STORE, NOT_FOUND, PATH_SEPARATOR, TEMPORARY_STORE},
    error::{Failure, Reason},
};

pub struct Remote {
    store: PathBuf,
    listings: PathBuf,
    offline: bool,
    agent: Agent,
}

fn cached(dir: &Path, file: &str) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(file))
        .find(|path| path.is_file())
}

fn within(root: &Path, key: &[&str]) -> PathBuf {
    let mut dir = root.join(key.first().copied().unwrap_or_default());
    key.iter().skip(1).for_each(|part| dir.push(part));
    dir
}

fn hash(bytes: &[u8]) -> String {
    let digest = Sha1::digest(bytes);
    let hex = digest.iter().fold(String::with_capacity(40), |mut hex, byte| {
        write!(hex, "{byte:02x}").ok();
        hex
    });
    match hex.trim_start_matches('0') {
        "" => "0".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

impl Remote {
    pub fn new(home: Option<&Path>, offline: bool) -> Self {
        let home = home.map_or_else(|| env::temp_dir().join(TEMPORARY_STORE), Path::to_path_buf);
        Self {
            store: home.join(FILES_STORE),
            listings: home.join(LISTINGS_STORE),
            offline,
            agent: Agent::new_with_defaults(),
        }
    }

    pub fn fetch(&self, url: &str, key: &[&str]) -> Result<Option<PathBuf>, Failure> {
        let file = url.rsplit(PATH_SEPARATOR).next().unwrap_or(url);
        let dir = within(&self.store, key);
        if let Some(path) = cached(&dir, file) {
            return Ok(Some(path));
        }
        if self.offline {
            return Err(Failure::Offline { url: url.to_owned() });
        }
        let Some(bytes) = self.download(url).map_err(|reason| Failure::Resource {
            url: url.to_owned(),
            reason: Reason(reason),
        })?
        else {
            return Ok(None);
        };
        let dir = dir.join(hash(&bytes));
        let path = dir.join(file);
        fs::create_dir_all(&dir)
            .and_then(|()| fs::write(&path, &bytes))
            .map_err(|error| Failure::Resource {
                url: url.to_owned(),
                reason: Reason(error.to_string()),
            })?;
        Ok(Some(path))
    }

    pub fn text(&self, url: &str, key: &[&str]) -> Result<Option<String>, Failure> {
        let file = url.rsplit(PATH_SEPARATOR).next().unwrap_or(url);
        let dir = within(&self.listings, key);
        if self.offline {
            return cached(&dir, file)
                .and_then(|path| fs::read_to_string(path).ok())
                .map(Some)
                .ok_or_else(|| Failure::Offline { url: url.to_owned() });
        }
        let resource = |reason| Failure::Resource {
            url: url.to_owned(),
            reason: Reason(reason),
        };
        let Some(bytes) = self.download(url).map_err(resource)? else {
            return Ok(None);
        };
        let stored = dir.join(hash(&bytes));
        fs::create_dir_all(&stored)
            .and_then(|()| fs::write(stored.join(file), &bytes))
            .map_err(|error| resource(error.to_string()))?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn download(&self, url: &str) -> Result<Option<Vec<u8>>, String> {
        match self.agent.get(url).call() {
            Ok(mut response) => response
                .body_mut()
                .read_to_vec()
                .map(Some)
                .map_err(|error| format!("Could not GET '{url}'. {error}")),
            Err(Error::StatusCode(NOT_FOUND)) => Ok(None),
            Err(Error::StatusCode(code)) => {
                let reason = StatusCode::from_u16(code)
                    .ok()
                    .and_then(|status| status.canonical_reason())
                    .unwrap_or_default();
                Err(format!(
                    "Could not GET '{url}'. Received status code {code} from server: {reason}"
                ))
            }
            Err(error) => Err(format!("Could not GET '{url}'. {error}")),
        }
    }
}
