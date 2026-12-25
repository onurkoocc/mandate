use crate::ir::At;

/// Why a document is not accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The reason name of the specification.
    pub reason: &'static str,
    /// What the reason is about, where the specification asks for its name.
    pub name: Option<String>,
    /// Where in the bytes that were read.
    pub at: At,
    /// One plain sentence that says what to change.
    pub message: String,
}

impl Refusal {
    /// A refusal without a name.
    #[must_use]
    pub fn new(reason: &'static str, at: At, message: impl Into<String>) -> Refusal {
        Refusal {
            reason,
            name: None,
            at,
            message: message.into(),
        }
    }

    /// The same refusal about `name`.
    #[must_use]
    pub fn naming(mut self, name: impl Into<String>) -> Refusal {
        self.name = Some(name.into());
        self
    }
}
