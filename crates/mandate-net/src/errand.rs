//! The second permission: what may be sent although no run asks for it.
//!
//! There are two errands. A [`Listing`] reads the list of models of a program
//! on this computer. An [`Errand`] puts a set of questions that is part of the
//! build to one model, after a person saw where it goes and what it may cost.
//!
//! No maker and no sender here takes a document or a row. What a caller gives
//! is an address, short names without a space, numbers and the key of the
//! service. The key is the one text of a caller that leaves as it is: up to 1024
//! characters without a space, the same for all requests of an errand.
//!
//! Every other byte is written by a [`QuestionWriter`]. The compiler does not see
//! where an implementation takes its text from: code that reads a document from
//! a file or a static could send it. So the product has one implementation, in
//! `mandate-models`, whose text is a constant of the build, and a test of this
//! crate fails when any other source of the product names the trait.

use std::cell::{Cell, OnceCell};
use std::fmt;
use std::marker::PhantomData;

use crate::endpoint::Endpoint;

const LONGEST_NAME: usize = 200;
const LONGEST_ENDPOINT: usize = 500;

/// Leave to read the list of models of a program on this computer. It sends
/// nothing but the question for the list, and it costs nothing, so no person is
/// asked.
///
/// ```compile_fail,E0451
/// let made_up = mandate_net::errand::Listing { endpoint: String::new() };
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct Listing {
    pub(crate) endpoint: String,
}

impl Listing {
    /// `None` when the endpoint is not on this computer.
    #[must_use]
    pub fn of(endpoint: &str) -> Option<Listing> {
        let is_here = |known: &Endpoint| !known.local.is_empty();
        Endpoint::of(endpoint).filter(is_here).map(|_| Listing {
            endpoint: endpoint.to_owned(),
        })
    }
}

/// The model that a set of questions goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    endpoint: String,
    provider: String,
    model: String,
    effort: Option<String>,
    most_output: u32,
}

/// A name of a service, a model or an effort. No sentence is one.
fn is_name(text: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._:/@+".contains(&b);
    !text.is_empty() && text.len() <= LONGEST_NAME && text.bytes().all(plain)
}

impl Target {
    /// `None` when the endpoint is none that the gate takes, or when a name has
    /// a space, another character that no name has, or more than 200 bytes.
    #[must_use]
    pub fn of(
        endpoint: &str,
        provider: &str,
        model: &str,
        effort: Option<&str>,
        most_output: u32,
    ) -> Option<Target> {
        let names = [Some(provider), Some(model), effort];
        let fits = endpoint.len() <= LONGEST_ENDPOINT
            && Endpoint::of(endpoint).is_some()
            && names.into_iter().flatten().all(is_name);
        fits.then(|| Target {
            endpoint: endpoint.to_owned(),
            provider: provider.to_owned(),
            model: model.to_owned(),
            effort: effort.map(str::to_owned),
            most_output,
        })
    }

    /// The only address that the questions go to.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The service.
    #[must_use]
    pub fn provider(&self) -> &str {
        &self.provider
    }

    /// The model.
    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    /// How hard the model is to think.
    #[must_use]
    pub fn effort(&self) -> Option<&str> {
        self.effort.as_deref()
    }

    /// The most tokens of one answer.
    #[must_use]
    pub fn most_output(&self) -> u32 {
        self.most_output
    }

    /// Whether the address is one of this computer.
    #[must_use]
    pub fn is_here(&self) -> bool {
        Listing::of(&self.endpoint).is_some()
    }
}

/// What a set of questions may cost. The gate counts the requests; the money
/// is what a person is shown, and whoever knows the prices keeps to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ceiling {
    requests: u32,
    spend: Option<String>,
}

impl Ceiling {
    /// At most so many requests, and so much money, such as `2.00 USD`.
    #[must_use]
    pub fn of(requests: u32, spend: &str) -> Ceiling {
        Ceiling {
            requests,
            spend: Some(spend.to_owned()).filter(|spend| !spend.trim().is_empty()),
        }
    }

    /// At most so many requests to a model of this computer, which costs
    /// nothing.
    #[must_use]
    pub fn free(requests: u32) -> Ceiling {
        Ceiling {
            requests,
            spend: None,
        }
    }

    /// The most requests that may leave.
    #[must_use]
    pub fn requests(&self) -> u32 {
        self.requests
    }

    /// The most money, as a person reads it.
    #[must_use]
    pub fn spend(&self) -> Option<&str> {
        self.spend.as_deref()
    }
}

/// One question as the service wants it.
pub struct Written {
    /// The path, from the first `/`.
    pub path: String,
    /// The headers.
    pub headers: Vec<(&'static str, String)>,
    /// The body.
    pub body: Vec<u8>,
}

/// A set of questions that is part of the build. It has no `self`, so a caller
/// hands it nothing but a number, the target and the key. That its text is a
/// constant is the duty of the implementation; see the [module](self).
pub trait QuestionWriter {
    /// Writes one question, counted from 0, for a model. `None` when there is
    /// no such question or the model takes none like it.
    fn write(number: usize, target: &Target, key: Option<&str>) -> Option<Written>;
}

/// What a person said at the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// The person saw the target and the ceiling, and agrees.
    Yes,
    /// Anything else.
    No,
}

/// A set of questions that nobody has agreed to yet. It sends nothing.
#[derive(Debug)]
#[must_use = "nothing may be sent before a person agrees"]
pub struct Offer<Q> {
    target: Target,
    ceiling: Ceiling,
    set: PhantomData<fn() -> Q>,
}

impl<Q: QuestionWriter> Offer<Q> {
    /// `None` when no request may leave, or when the target is not on this
    /// computer and the ceiling names no money.
    #[must_use]
    pub fn of(target: Target, ceiling: Ceiling) -> Option<Offer<Q>> {
        let is_whole = ceiling.requests > 0 && (target.is_here() || ceiling.spend.is_some());
        is_whole.then_some(Offer {
            target,
            ceiling,
            set: PhantomData,
        })
    }

    /// Lets `person` put the target and the ceiling to a person at a terminal.
    /// That is the duty of the caller, which this crate cannot see done: only
    /// what a person typed after reading both may become [`Said::Yes`].
    pub fn after_a_person_said(
        self,
        person: impl FnOnce(&Target, &Ceiling) -> Said,
    ) -> Option<Errand<Q>> {
        match person(&self.target, &self.ceiling) {
            Said::Yes => Some(Errand {
                left: Cell::new(self.ceiling.requests),
                key: OnceCell::new(),
                target: self.target,
                set: PhantomData,
            }),
            Said::No => None,
        }
    }
}

/// Leave to put one set of questions to one model, so many times at most.
///
/// Nothing makes one but [`Offer::after_a_person_said`]:
///
/// ```compile_fail,E0451
/// use mandate_net::errand::{Errand, QuestionWriter, Target};
/// fn made_up<Q: QuestionWriter>(target: Target) -> Errand<Q> {
///     let (left, key) = (9.into(), Default::default());
///     Errand { target, left, key, set: std::marker::PhantomData }
/// }
/// ```
///
/// ```compile_fail,E0277
/// fn wants<T: Clone>() {}
/// fn again<Q: mandate_net::errand::QuestionWriter>() {
///     wants::<mandate_net::errand::Errand<Q>>();
/// }
/// ```
///
/// It is no permission of a run, so no request of a caller goes with it:
///
/// ```compile_fail,E0308
/// use mandate_net::{errand::Errand, gate::{Gate, Request}};
/// fn send<Q>(gate: &Gate, errand: &Errand<Q>, request: &Request<'_>) {
///     let _ = gate.send(errand, request);
/// }
/// ```
#[derive(Debug)]
pub struct Errand<Q> {
    pub(crate) target: Target,
    pub(crate) left: Cell<u32>,
    key: OnceCell<Key>,
    set: PhantomData<fn() -> Q>,
}

struct Key(Option<String>);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key")
    }
}

impl<Q> Errand<Q> {
    /// Whether this is the key of the errand, which the first one becomes.
    pub(crate) fn is_its_key(&self, key: Option<&str>) -> bool {
        let first = self.key.get_or_init(|| Key(key.map(str::to_owned)));
        first.0.as_deref() == key
    }

    /// The model that the person agreed to.
    #[must_use]
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// How many requests may still leave.
    #[must_use]
    pub fn left(&self) -> u32 {
        self.left.get()
    }

    /// Leave to read the list of the same program, when it is on this computer.
    #[must_use]
    pub fn listing(&self) -> Option<Listing> {
        Listing::of(&self.target.endpoint)
    }
}
