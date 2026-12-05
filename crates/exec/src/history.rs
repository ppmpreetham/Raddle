use std::{
    borrow::Cow,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::SystemTime,
};

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use super::{
    HistoryError,
    config::{HISTORY_FILE, STATE_DIR},
};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub inputs: [u8; 32],
    pub outputs: [u8; 32],
    pub produced: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub enum Entry {
    #[default]
    Kept,
    Forgotten,
    Stored(Record),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHash {
    pub len: u64,
    pub modified: SystemTime,
    pub hash: [u8; 32],
}

pub type Tasks<'a> = FxHashMap<Cow<'a, str>, Record>;
pub type Files = FxHashMap<PathBuf, FileHash>;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct History<'a> {
    pub tasks: Tasks<'a>,
    pub files: Files,
}

pub fn load(root: &Path) -> Result<(History<'static>, bool), HistoryError> {
    let path = location(root);
    match fs::read(&path) {
        Ok(bytes) => {
            Ok(postcard::from_bytes(&bytes).map_or_else(|_| (History::default(), true), |history| (history, false)))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok((History::default(), false)),
        Err(source) => Err(HistoryError::Io { path, source }),
    }
}

pub fn save(root: &Path, history: &History) -> Result<(), HistoryError> {
    let path = location(root);
    let bytes = postcard::to_stdvec(history)?;
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, bytes))
        .map_err(|source| HistoryError::Io { path, source })
}

fn location(root: &Path) -> PathBuf {
    root.join(STATE_DIR).join(HISTORY_FILE)
}
