//! The permission to send.

/// The class of what a request carries. A restricted value has no name here,
/// because it goes to no model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// Anyone may see it.
    Public,
    /// It stays in the company.
    Internal,
    /// Only those who need it may see it.
    Confidential,
}

/// The mode of the run that asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `test`
    Test,
    /// `dry_run`
    DryRun,
    /// `supervised`
    Supervised,
    /// `live`
    Live,
}

/// That a package with a binding may send to one endpoint, up to a class.
///
/// It holds the endpoint itself, so that a request cannot name another one. It
/// is not `Clone`, and nothing outside this crate can make it:
///
/// ```compile_fail,E0451
/// use mandate_net::permission::{Class, Mode, Permission};
/// let made_up = Permission {
///     package: String::new(),
///     binding: String::new(),
///     endpoint: String::new(),
///     max_class: Class::Confidential,
///     mode: Mode::Live,
/// };
/// ```
///
/// ```compile_fail,E0277
/// fn wants<T: Default>() {}
/// wants::<mandate_net::permission::Permission>();
/// ```
///
/// ```compile_fail,E0277
/// fn wants<T: Clone>() {}
/// wants::<mandate_net::permission::Permission>();
/// ```
///
/// Without it there is nothing to call:
///
/// ```compile_fail,E0061
/// use mandate_net::gate::{Gate, Request};
/// fn send(gate: &Gate, request: &Request<'_>) {
///     let _ = gate.send(request);
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct Permission {
    pub(crate) package: String,
    pub(crate) binding: String,
    pub(crate) endpoint: String,
    pub(crate) max_class: Class,
    pub(crate) mode: Mode,
}

impl Permission {
    /// The digest of the package.
    #[must_use]
    pub fn package(&self) -> &str {
        &self.package
    }

    /// The digest of the binding.
    #[must_use]
    pub fn binding(&self) -> &str {
        &self.binding
    }

    /// The endpoint of the binding.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The highest class that may leave.
    #[must_use]
    pub fn max_class(&self) -> Class {
        self.max_class
    }

    /// The mode of the run.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }
}
