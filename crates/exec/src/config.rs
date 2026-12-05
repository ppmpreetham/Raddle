use std::time::Duration;

pub(crate) const BUFFER: usize = 8192;
pub(crate) const STATE_DIR: &str = ".raddle";
pub(crate) const HISTORY_FILE: &str = "task-history.bin";
pub(crate) const RECYCLED: usize = 64;
pub(crate) const CACHE_KEY_VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const CACHE_RETENTION: Duration = Duration::from_hours(7 * 24);
