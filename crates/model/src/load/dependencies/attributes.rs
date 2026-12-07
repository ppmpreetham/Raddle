use super::{AttributeRule, AttributeSchema, Deserialize, Error, IndexMap, JVM_PRECEDENCE, Pick, Spanned};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct AttributesSchemaFile {
    #[serde(default)]
    precedence: Vec<Spanned<String>>,
    #[serde(default)]
    rules: IndexMap<String, AttributeRuleFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct AttributeRuleTable {
    #[serde(default)]
    compatible: IndexMap<String, Vec<String>>,
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    reverse: bool,
    pick: Option<Pick>,
    #[serde(default)]
    prefer: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "AttributeRuleTable")]
struct AttributeRuleFile(AttributeRuleTable);

#[derive(Debug, Error)]
#[error("An attribute rule declares 'reverse' or 'pick' only together with 'order'.")]
pub struct AttributeRuleProblem;

impl TryFrom<AttributeRuleTable> for AttributeRuleFile {
    type Error = AttributeRuleProblem;

    fn try_from(table: AttributeRuleTable) -> Result<Self, AttributeRuleProblem> {
        if table.order.is_empty() && (table.reverse || table.pick.is_some()) {
            return Err(AttributeRuleProblem);
        }
        Ok(Self(table))
    }
}

impl AttributesSchemaFile {
    pub fn into_schema(self, jvm: bool) -> Result<AttributeSchema, Spanned<String>> {
        let file = self;
        let mut precedence = Vec::with_capacity(file.precedence.len());
        for attribute in file.precedence {
            let taken = jvm && JVM_PRECEDENCE.contains(&attribute.get_ref().as_str());
            if taken || precedence.contains(attribute.get_ref()) {
                return Err(attribute);
            }
            precedence.push(attribute.into_inner());
        }
        Ok(AttributeSchema {
            rules: file
                .rules
                .into_iter()
                .map(|(name, AttributeRuleFile(table))| AttributeRule {
                    name,
                    compatible: table.compatible.into_iter().collect(),
                    order: table.order,
                    reverse: table.reverse,
                    pick: table.pick,
                    prefer: table.prefer,
                })
                .collect(),
            precedence,
        })
    }
}
