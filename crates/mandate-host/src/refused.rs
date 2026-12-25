use std::fmt;

/// Why something outside is not accepted. Nothing was done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The name of the reason.
    pub reason: &'static str,
    /// The file, folder, adapter or secret that it is about.
    pub name: String,
}

impl Refused {
    pub(crate) fn new(reason: &'static str, name: impl Into<String>) -> Refused {
        Refused {
            reason,
            name: name.into(),
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.reason, self.name)
    }
}

impl std::error::Error for Refused {}
