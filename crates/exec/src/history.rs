use std::{collections::HashMap, fs, io::ErrorKind, path::Path};

use serde::{Deserialize, Serialize};

use super::HistoryError;

const DIR: &str = ".raddle";
const FILE: &str = "task-history.bin";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub inputs: [u8; 32],
    pub outputs: [u8; 32],
}

pub type History = HashMap<String, Record>;

pub fn load(root: &Path) -> Result<(History, bool), HistoryError> {
    let path = root.join(DIR).join(FILE);
    match fs::read(&path) {
        Ok(bytes) => {
            Ok(postcard::from_bytes(&bytes).map_or_else(|_| (History::new(), true), |history| (history, false)))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok((History::new(), false)),
        Err(source) => Err(HistoryError::Io { path, source }),
    }
}

pub fn save(root: &Path, history: &History) -> Result<(), HistoryError> {
    let dir = root.join(DIR);
    let path = dir.join(FILE);
    let bytes = postcard::to_stdvec(history)?;
    fs::create_dir_all(&dir)
        .and_then(|()| fs::write(&path, bytes))
        .map_err(|source| HistoryError::Io { path, source })
}
