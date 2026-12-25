use std::cell::RefCell;
use std::thread::sleep;
use std::time::Duration;

use mandate_engine::{Asked, Model, Permit, Sent};
use mandate_net::errand::{Errand, Listing};
use mandate_net::gate::{Gate, Request};
use mandate_net::outcome::{Failure, Kind, Trace};
use mandate_net::permission::{Class, Permission};
use mandate_runtime::Json;

use crate::ask::{Question, ask};
use crate::exam::{QuestionSet, Set, binding_of, question};
use crate::fields::text;
use crate::local;
use crate::profile::{Profile, Runs};

/// The models of all profiles, behind the gate of the network.
#[derive(Debug)]
pub struct Models {
    gate: Gate,
    left: RefCell<Option<Sent>>,
    root: RefCell<Option<String>>,
}

impl Models {
    /// The models that are reached through a gate.
    #[must_use]
    pub fn new(gate: Gate) -> Models {
        Models {
            gate,
            left: RefCell::new(None),
            root: RefCell::new(None),
        }
    }

    /// The digest of the root that nobody approved, when the certificate of
    /// the last request rested on one. It is told once.
    pub fn offered_root(&self) -> Option<String> {
        self.root.take()
    }

    /// The digest that the Ollama of this computer has for a model. A binding
    /// takes it as the revision.
    ///
    /// # Errors
    ///
    /// Why there is none: [`Asked::NotSent`], or [`Asked::Refused`] with
    /// `model_missing`, `model_not_local` or another name.
    pub fn digest(&self, listing: &Listing, model: &str) -> Result<String, Asked> {
        if local::is_of_cloud(model) {
            return Err(Asked::Refused(local::REMOTE.to_owned()));
        }
        local::digest(&|_| self.gate.list(listing), model)
    }

    /// Puts one question of a set, counted from 0, to the model of an errand,
    /// as a run would ask it. It asks once and never again by itself.
    pub fn examine<S: QuestionSet>(
        &self,
        errand: &Errand<Set<S>>,
        number: usize,
        secret: Option<&str>,
    ) -> Asked {
        self.left.replace(None);
        let Some(request) = question::<S>(number) else {
            return Asked::Refused("model_request".to_owned());
        };
        let listing = errand.listing();
        let send = |request: &Request<'_>| match (request.body, &listing) {
            (Some(_), _) => self.gate.carry(errand, number, secret),
            (None, Some(listing)) => self.gate.list(listing),
            (None, None) => Err(Failure {
                kind: Kind::Refused,
                name: "egress_path",
                trace: Trace::default(),
            }),
        };
        let question = Question {
            request: &request,
            binding: &binding_of(errand.target()),
            secret,
            class: Class::Public,
        };
        let mut left = None;
        let asked = ask(&send, &question, &mut left);
        self.left.replace(left);
        asked
    }
}

impl Model for Models {
    fn infer(
        &self,
        request: &Json,
        binding: &Json,
        secret: Option<&str>,
        permit: &Permit,
    ) -> Asked {
        self.left.replace(None);
        let is_its = text(binding, "endpoint") == Some(permit.endpoint());
        let Some(permission) = Permission::of(permit).filter(|_| is_its) else {
            return Asked::Refused("egress_not_approved".to_owned());
        };
        self.root.replace(None);
        let send = |request: &Request<'_>| {
            let answer = self.gate.send(&permission, request);
            if let Err(failure) = &answer {
                self.root.replace(failure.trace.offered_root.clone());
            }
            answer
        };
        let question = Question {
            request,
            binding,
            secret,
            class: permission.max_class(),
        };
        let mut left = None;
        let asked = ask(&send, &question, &mut left);
        self.left.replace(left);
        asked
    }

    fn wait(&self, ms: i64) -> bool {
        sleep(Duration::from_millis(u64::try_from(ms).unwrap_or_default()));
        true
    }

    fn share(&self, binding: &Json) -> i64 {
        let profile = text(binding, "provider").and_then(Profile::named);
        profile.map_or(0, |profile| profile.share)
    }

    fn stays(&self, binding: &Json) -> bool {
        let profile = text(binding, "provider").and_then(Profile::named);
        profile.is_some_and(|profile| profile.runs == Runs::Ollama)
    }

    fn sent(&self) -> Option<Sent> {
        self.left.take()
    }
}
