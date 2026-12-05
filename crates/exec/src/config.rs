use std::time::Duration;

pub(crate) const BUFFER: usize = 8192;
pub(crate) const STATE_DIR: &str = ".raddle";
pub(crate) const HISTORY_FILE: &str = "task-history.bin";
pub(crate) const RECYCLED: usize = 64;
pub(crate) const CACHE_KEY_VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const ARCHIVE_DATE: (u16, u8, u8) = (1980, 2, 1);
pub(crate) const ARCHIVE_FILE_MODE: u32 = 0o644;
pub(crate) const ARCHIVE_DIRECTORY_MODE: u32 = 0o755;
pub(crate) const CACHE_RETENTION: Duration = Duration::from_hours(7 * 24);
