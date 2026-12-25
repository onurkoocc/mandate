use std::fmt;

/// Why a map, a sample or a table cannot be used. Nothing was compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RehearseFault {
    rule: &'static str,
    detail: String,
}

impl RehearseFault {
    pub(crate) fn new(rule: &'static str, detail: impl Into<String>) -> RehearseFault {
        RehearseFault {
            rule,
            detail: detail.into(),
        }
    }

    /// The name of the rule.
    #[must_use]
    pub fn rule(&self) -> &'static str {
        self.rule
    }

    /// What was found, for a person. It can quote the key.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for RehearseFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.detail)
    }
}

impl std::error::Error for RehearseFault {}
