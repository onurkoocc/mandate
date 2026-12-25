use std::fmt;

/// Why a whole file cannot be read or written. The run stops under the name
/// of the rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFault {
    rule: &'static str,
    detail: String,
}

impl FileFault {
    pub(crate) fn new(rule: &'static str, detail: impl Into<String>) -> FileFault {
        FileFault {
            rule,
            detail: detail.into(),
        }
    }

    pub(crate) fn damaged(detail: impl Into<String>) -> FileFault {
        FileFault::new("file_damaged", detail)
    }

    pub(crate) fn too_large(detail: impl Into<String>) -> FileFault {
        FileFault::new("too_large", detail)
    }

    /// The name of the rule.
    #[must_use]
    pub fn rule(&self) -> &'static str {
        self.rule
    }

    /// What was found, for a person.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for FileFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.detail)
    }
}

impl std::error::Error for FileFault {}
