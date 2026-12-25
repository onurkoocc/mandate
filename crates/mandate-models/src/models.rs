use std::cell::RefCell;
use std::thread::sleep;
use std::time::Duration;

use mandate_engine::{Asked, Model, Permit, Sent};
use mandate_net::gate::{Gate, Request};
use mandate_net::permission::Permission;
use mandate_runtime::Json;

use crate::ask::{Question, ask};
use crate::fields::text;
use crate::profile::Profile;

/// The models of all profiles, behind the gate of the network.
#[derive(Debug)]
pub struct Models {
    gate: Gate,
    left: RefCell<Option<Sent>>,
}

impl Models {
    /// The models that are reached through a gate.
    #[must_use]
    pub fn new(gate: Gate) -> Models {
        Models {
            gate,
            left: RefCell::new(None),
        }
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
        let send = |request: &Request<'_>| self.gate.send(&permission, request);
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

    fn sent(&self) -> Option<Sent> {
        self.left.take()
    }
}
