use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process, thread,
    time::{Duration, SystemTime},
};

use raddle_model::{Network, Properties, ResolutionStrategy};

use sha1::{Digest, Sha1};
use ureq::{
    Agent, Body, Error,
    http::{Response, StatusCode, header::LOCATION},
};
use url::Url;

use super::{
    config::{
        CACHE_EXPIRY, CHECKSUM_SUFFIX, COPY_BUFFER, DOWNLOADS_STORE, FILES_STORE, LISTINGS_STORE, MAX_REDIRECTS,
        METADATA_EXTENSIONS, MISSING_MARKER, MISSING_STORE, NETWORK_TIMEOUT, NOT_FOUND, PART_SUFFIX, SNAPSHOT_SUFFIX,
        TEMPORARY_STORE,
    },
    error::{Broken, Failure, Reason},
    store::{cached, file_name, hex, is_fresh, modified, segment, within},
};

pub struct Remote {
    store: PathBuf,
    listings: PathBuf,
    missing: PathBuf,
    downloads: PathBuf,
    network: Network,
    expiry: (Duration, Duration),
    started: SystemTime,
    agent: Agent,
}

impl Remote {
    pub fn new(properties: &Properties, strategy: &ResolutionStrategy) -> Self {
        let home = properties
            .gradle_user_home()
            .map_or_else(|| env::temp_dir().join(TEMPORARY_STORE), Path::to_path_buf);
        let config = Agent::config_builder()
            .timeout_connect(Some(NETWORK_TIMEOUT))
            .timeout_recv_response(Some(NETWORK_TIMEOUT))
            .timeout_per_read(Some(NETWORK_TIMEOUT))
            .build();
        Self {
            store: home.join(FILES_STORE),
            listings: home.join(LISTINGS_STORE),
            missing: home.join(MISSING_STORE),
            downloads: home.join(DOWNLOADS_STORE),
            network: properties.network(),
            expiry: (
                strategy.cache_dynamic_versions_for.unwrap_or(CACHE_EXPIRY),
                strategy.cache_changing_modules_for.unwrap_or(CACHE_EXPIRY),
            ),
            started: SystemTime::now(),
            agent: config.into(),
        }
    }

    pub fn fetch(&self, url: &str, key: &[&str], header: Option<(&str, &str)>) -> Result<Option<PathBuf>, Failure> {
        let file = file_name(url);
        let dir = within(&self.store, key);
        if let Some(path) = cached(&dir, &segment(file)) {
            let changing = key.last().is_some_and(|version| version.ends_with(SNAPSHOT_SUFFIX));
            let checked = modified(&path).is_some_and(|modified| modified >= self.started);
            let expired = (self.network.refresh && !checked) || (changing && !is_fresh(&path, self.expiry.1));
            if self.network.offline || !expired {
                return Ok(Some(path));
            }
            return self.revalidated(url, &dir, path, header);
        }
        let marker = self.missing.join(hex(&Sha1::digest(url.as_bytes())));
        let metadata = METADATA_EXTENSIONS
            .iter()
            .any(|extension| file.rsplit_once('.').is_some_and(|(_, found)| found == *extension));
        if self.is_current(&marker, (!metadata).then_some(CACHE_EXPIRY)) {
            return Ok(None);
        }
        if self.network.offline {
            return Err(Failure::Offline);
        }
        self.download(url, &dir, true, header)?
            .map_or_else(|| self.mark_missing(url, &marker), |path| Ok(Some(path)))
    }

    pub fn text(&self, url: &str, header: Option<(&str, &str)>, changing: bool) -> Result<Option<String>, Failure> {
        let expiry = if changing { self.expiry.1 } else { self.expiry.0 };
        let dir = self.listings.join(hex(&Sha1::digest(url.as_bytes())));
        let path = dir.join(&*segment(file_name(url)));
        let read = |path: &Path| {
            fs::read(path)
                .map(|bytes| Some(String::from_utf8_lossy(&bytes).into_owned()))
                .map_err(|error| resource(url, error.to_string()))
        };
        if self.is_current(&path, Some(expiry)) {
            return read(&path);
        }
        let marker = dir.join(MISSING_MARKER);
        if self.is_current(&marker, Some(expiry)) {
            return Ok(None);
        }
        if self.network.offline {
            return Err(Failure::Offline);
        }
        match self.download(url, &dir, false, header)? {
            Some(path) => read(&path),
            None => self.mark_missing(url, &marker),
        }
    }

    fn is_current(&self, path: &Path, expiry: Option<Duration>) -> bool {
        path.is_file()
            && (self.network.offline
                || if self.network.refresh {
                    modified(path).is_some_and(|modified| modified >= self.started)
                } else {
                    expiry.is_none_or(|expiry| is_fresh(path, expiry))
                })
    }

    fn revalidated(
        &self,
        url: &str,
        dir: &Path,
        cached: PathBuf,
        header: Option<(&str, &str)>,
    ) -> Result<Option<PathBuf>, Failure> {
        let published = self
            .call(&format!("{url}{CHECKSUM_SUFFIX}"), header)
            .ok()
            .and_then(|mut response| response.body_mut().read_to_string().ok());
        let current = cached.parent().and_then(Path::file_name).and_then(|name| name.to_str());
        let unchanged = published
            .as_deref()
            .and_then(|text| text.split_whitespace().next())
            .zip(current)
            .is_some_and(|(published, current)| published.trim_start_matches('0').eq_ignore_ascii_case(current));
        if unchanged {
            File::options()
                .append(true)
                .open(&cached)
                .and_then(|file| file.set_modified(SystemTime::now()))
                .map_err(|error| resource(url, error.to_string()))?;
            return Ok(Some(cached));
        }
        self.download(url, dir, true, header)
    }

    fn mark_missing<T>(&self, url: &str, marker: &Path) -> Result<Option<T>, Failure> {
        marker
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(marker, []))
            .map_err(|error| resource(url, error.to_string()))?;
        Ok(None)
    }

    fn call(&self, url: &str, header: Option<(&str, &str)>) -> Result<Response<Body>, Error> {
        let Some((name, value)) = header else {
            return self.agent.get(url).call();
        };
        let Ok(mut current) = Url::parse(url) else {
            return self.agent.get(url).call();
        };
        let mut header = Some((name, value));
        for _ in 0..MAX_REDIRECTS {
            let request = self.agent.get(current.as_str()).config().max_redirects(0).build();
            let request = match header {
                Some((name, value)) => request.header(name, value),
                None => request,
            };
            let response = request.call()?;
            let target = response
                .status()
                .is_redirection()
                .then(|| response.headers().get(LOCATION))
                .flatten()
                .and_then(|location| location.to_str().ok());
            let next = target.map(|target| current.join(target));
            let Some(Ok(next)) = next else {
                return if response.status().is_redirection() {
                    Err(Error::StatusCode(response.status().as_u16()))
                } else {
                    Ok(response)
                };
            };
            let same_origin = next.scheme() == current.scheme()
                && next.host_str() == current.host_str()
                && next.port_or_known_default() == current.port_or_known_default();
            if !same_origin {
                header = None;
            }
            current = next;
        }
        Err(Error::TooManyRedirects)
    }

    fn download(
        &self,
        url: &str,
        dir: &Path,
        by_hash: bool,
        header: Option<(&str, &str)>,
    ) -> Result<Option<PathBuf>, Failure> {
        let mut response = match self.call(url, header) {
            Ok(response) => response,
            Err(Error::StatusCode(NOT_FOUND)) => return Ok(None),
            Err(Error::StatusCode(code)) => {
                let reason = StatusCode::from_u16(code)
                    .ok()
                    .and_then(|status| status.canonical_reason())
                    .unwrap_or_default();
                return Err(resource(
                    url,
                    format!("Could not GET '{url}'. Received status code {code} from server: {reason}"),
                ));
            }
            Err(error) => return Err(resource(url, format!("Could not GET '{url}'. {error}"))),
        };
        let file = segment(file_name(url));
        let failed = |error: &dyn std::fmt::Display| resource(url, format!("Could not GET '{url}'. {error}"));
        fs::create_dir_all(&self.downloads).map_err(|error| failed(&error))?;
        let temporary = self.downloads.join(format!(
            "{file}{PART_SUFFIX}{}{:?}",
            process::id(),
            thread::current().id()
        ));
        let copied = File::create(&temporary).and_then(|mut target| {
            let mut reader = response.body_mut().as_reader();
            let mut digest = Sha1::new();
            let mut buffer = vec![0; COPY_BUFFER];
            loop {
                let read = reader.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                digest.update(&buffer[..read]);
                target.write_all(&buffer[..read])?;
            }
            target.sync_all()?;
            Ok(digest.finalize())
        });
        let stored = copied.and_then(|digest| {
            let target = if by_hash {
                dir.join(hex(&digest))
            } else {
                dir.to_path_buf()
            };
            fs::create_dir_all(&target)?;
            let path = target.join(&*file);
            match fs::rename(&temporary, &path) {
                Err(_) if path.is_file() => {
                    fs::remove_file(&temporary).ok();
                    Ok(path)
                }
                renamed => renamed.map(|()| path),
            }
        });
        stored.map(Some).map_err(|error| {
            fs::remove_file(&temporary).ok();
            failed(&error)
        })
    }
}

fn resource(url: &str, reason: String) -> Failure {
    Failure::Broken(Broken::Resource {
        url: url.to_owned(),
        reason: Reason(reason),
    })
}
