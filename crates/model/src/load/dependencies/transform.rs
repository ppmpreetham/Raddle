use super::{AttributeValue, Deserialize, Error, IndexMap, Transform, TransformAction};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TransformTable {
    #[serde(default)]
    from: IndexMap<String, AttributeValue>,
    #[serde(default)]
    to: IndexMap<String, AttributeValue>,
    #[serde(default)]
    unzip: bool,
    command: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "TransformTable")]
pub struct TransformFile(Transform);

#[derive(Debug, Error)]
pub enum TransformProblem {
    #[error("At least one 'to' attribute must be provided.")]
    To,
    #[error("At least one 'from' attribute must be provided.")]
    From,
    #[error("Each 'to' attribute must be included as a 'from' attribute.")]
    Included,
    #[error("A transform declares either `unzip = true` or a `command` that names the program to run.")]
    Action,
}

impl TryFrom<TransformTable> for TransformFile {
    type Error = TransformProblem;

    fn try_from(table: TransformTable) -> Result<Self, TransformProblem> {
        if table.to.is_empty() {
            return Err(TransformProblem::To);
        }
        if table.from.is_empty() {
            return Err(TransformProblem::From);
        }
        if !table.to.keys().all(|name| table.from.contains_key(name)) {
            return Err(TransformProblem::Included);
        }
        let action = match (table.unzip, table.command) {
            (true, None) => TransformAction::Unzip,
            (false, Some(command)) if !command.is_empty() => TransformAction::Command(command),
            _ => return Err(TransformProblem::Action),
        };
        Ok(Self(Transform {
            from: table.from.into_iter().collect(),
            to: table.to.into_iter().collect(),
            action,
        }))
    }
}

impl TransformFile {
    pub fn into_transform(self) -> Transform {
        self.0
    }
}
