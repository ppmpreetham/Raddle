use std::{
    borrow::Cow,
    env,
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process, thread,
};

use sha1::{Digest, Sha1};
use ureq::{
    Agent, Body, Error,
    http::{Response, StatusCode, header::LOCATION},
};

use super::{
    config::{
        CACHE_EXPIRY, COPY_BUFFER, DOWNLOADS_STORE, FILES_STORE, LISTINGS_STORE, MAX_REDIRECTS, MISSING_MARKER,
        MISSING_STORE, NETWORK_TIMEOUT, NOT_FOUND, PART_SUFFIX, PATH_SEPARATOR, RESERVED_FILE_NAMES, TEMPORARY_STORE,
        UNSAFE_PATH_CHARACTERS,
    },
    error::{Failure, Reason},
};

pub struct Remote {
    store: PathBuf,
    listings: PathBuf,
    missing: PathBuf,
    downloads: PathBuf,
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

fn segment(part: &str) -> Cow<'_, str> {
    let stem = part.split('.').next().unwrap_or(part);
    let reserved = part.chars().all(|character| character == '.')
        || RESERVED_FILE_NAMES.iter().any(|name| name.eq_ignore_ascii_case(stem));
    if !reserved
        && !part.ends_with(['.', ' '])
        && !part.contains(|character: char| UNSAFE_PATH_CHARACTERS.contains(&character) || character.is_control())
    {
        return Cow::Borrowed(part);
    }
    let last = part.chars().count().saturating_sub(1);
    Cow::Owned(
        part.chars()
            .enumerate()
            .fold(String::with_capacity(part.len() + 2), |mut safe, (index, character)| {
                let trailing = index == last && matches!(character, '.' | ' ');
                if (reserved && index == 0)
                    || trailing
                    || UNSAFE_PATH_CHARACTERS.contains(&character)
                    || character.is_control()
                {
                    write!(safe, "%{:02X}", u32::from(character)).ok();
                } else {
                    safe.push(character);
                }
                safe
            }),
    )
}

fn within(root: &Path, key: &[&str]) -> PathBuf {
    key.iter().fold(root.to_path_buf(), |mut dir, part| {
        dir.push(&*segment(part));
        dir
    })
}

fn hex(digest: &[u8]) -> String {
    let hex = digest.iter().fold(String::with_capacity(40), |mut hex, byte| {
        write!(hex, "{byte:02x}").ok();
        hex
    });
    match hex.trim_start_matches('0') {
        "" => "0".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

fn file_name(url: &str) -> &str {
    url.rsplit(PATH_SEPARATOR).next().unwrap_or(url)
}

fn is_fresh(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age < CACHE_EXPIRY))
}

impl Remote {
    pub fn new(home: Option<&Path>, offline: bool) -> Self {
        let home = home.map_or_else(|| env::temp_dir().join(TEMPORARY_STORE), Path::to_path_buf);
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
            offline,
            agent: config.into(),
        }
    }

    pub fn fetch(&self, url: &str, key: &[&str], header: Option<(&str, &str)>) -> Result<Option<PathBuf>, Failure> {
        let file = file_name(url);
        let dir = within(&self.store, key);
        if let Some(path) = cached(&dir, &segment(file)) {
            return Ok(Some(path));
        }
        let marker = self.missing.join(hex(&Sha1::digest(url.as_bytes())));
        if self.is_missing(&marker) {
            return Ok(None);
        }
        if self.offline {
            return Err(Failure::Offline);
        }
        self.download(url, &dir, true, header)?
            .map_or_else(|| self.mark_missing(url, &marker), |path| Ok(Some(path)))
    }

    pub fn text(&self, url: &str, header: Option<(&str, &str)>) -> Result<Option<String>, Failure> {
        let dir = self.listings.join(hex(&Sha1::digest(url.as_bytes())));
        let path = dir.join(&*segment(file_name(url)));
        let read = |path: &Path| {
            fs::read(path)
                .map(|bytes| Some(String::from_utf8_lossy(&bytes).into_owned()))
                .map_err(|error| resource(url, error.to_string()))
        };
        if path.is_file() && (self.offline || is_fresh(&path)) {
            return read(&path);
        }
        let marker = dir.join(MISSING_MARKER);
        if self.is_missing(&marker) {
            return Ok(None);
        }
        if self.offline {
            return Err(Failure::Offline);
        }
        match self.download(url, &dir, false, header)? {
            Some(path) => read(&path),
            None => self.mark_missing(url, &marker),
        }
    }

    fn is_missing(&self, marker: &Path) -> bool {
        marker.is_file() && (self.offline || is_fresh(marker))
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
        let mut current = Cow::Borrowed(url);
        let mut header = Some((name, value));
        for _ in 0..MAX_REDIRECTS {
            let request = self.agent.get(current.as_ref()).config().max_redirects(0).build();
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
            let Some(target) = target else {
                return Ok(response);
            };
            let next = redirect_target(&current, target);
            if host(&next) != host(&current) {
                header = None;
            }
            current = Cow::Owned(next);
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
    Failure::Resource {
        url: url.to_owned(),
        reason: Reason(reason),
    }
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(PATH_SEPARATOR).next().unwrap_or(rest)
}

fn redirect_target(current: &str, target: &str) -> String {
    if target.contains("://") {
        return target.to_owned();
    }
    let scheme = current.split_once("://").map_or("", |(scheme, _)| scheme);
    if target.starts_with(PATH_SEPARATOR) {
        return format!("{scheme}://{}{target}", host(current));
    }
    let base = current.rsplit_once(PATH_SEPARATOR).map_or(current, |(base, _)| base);
    format!("{base}{PATH_SEPARATOR}{target}")
}
