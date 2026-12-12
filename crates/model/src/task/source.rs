use glob::{Pattern, PatternError};
use serde::Deserialize;

use super::{ConfigurationId, TaskId};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct FilePattern {
    text: String,
    literal: bool,
}

impl FilePattern {
    pub(crate) const fn path(text: String) -> Self {
        Self { text, literal: true }
    }

    #[must_use]
    pub const fn is_literal(&self) -> bool {
        self.literal
    }

    #[must_use]
    pub fn is_path(&self) -> bool {
        self.literal || Pattern::escape(&self.text) == self.text
    }
}

impl AsRef<str> for FilePattern {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl TryFrom<String> for FilePattern {
    type Error = PatternError;

    fn try_from(text: String) -> Result<Self, PatternError> {
        Pattern::new(&text).map(|_| Self { text, literal: false })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSource {
    Pattern(FilePattern),
    Outputs(TaskId),
    Configuration(ConfigurationId),
}
