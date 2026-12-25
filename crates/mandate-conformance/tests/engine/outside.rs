//! The world of a case as the engine sees it.

use mandate_conformance as world;
use mandate_conformance::World;
use mandate_engine::{Adapters, Asked, Call, Called, Found, Model, Permit, Places, Tokens};
use mandate_ledger::{Host, Moment, raw_digest};
use mandate_runtime::Json;

use super::setup::{Setup, given, mine, raw};

/// The revision that the binding names. The world names one only when another
/// one answers.
pub(crate) const REVISION: &str = "made-up-revision-1";

/// Everything outside the engine, for one act.
pub(crate) struct Around<'a> {
    pub(crate) world: &'a World<'a>,
    pub(crate) setup: &'a Setup,
    /// The workers whose process has died.
    pub(crate) dead: Vec<u32>,
}

impl Host for Around<'_> {
    fn now(&self) -> i64 {
        self.world.now()
    }

    fn random(&self) -> Option<[u8; 32]> {
        let draw = self.world.draw();
        let byte = |at: usize| {
            let digits = draw.get(at.checked_mul(2)?..at.checked_mul(2)?.checked_add(2)?)?;
            u8::from_str_radix(digits, 16).ok()
        };
        let bytes: Option<Vec<u8>> = (0..32).map(byte).collect();
        bytes?.try_into().ok()
    }

    fn public_key(&self) -> [u8; 32] {
        let (public, _) = self.world.signature("the ledger", b"");
        raw(&public)
    }

    fn sign(&self, message: &[u8]) -> Option<[u8; 64]> {
        let (_, signature) = self.world.signature("the ledger", message);
        signature.try_into().ok()
    }

    fn commit(&self, moment: Moment, events: &[&str]) -> bool {
        let moment = match moment {
            Moment::BeforeCommit => world::Moment::BeforeCommit,
            Moment::AfterCommit => world::Moment::AfterCommit,
        };
        self.world.commit(moment, events)
    }
}

impl Around<'_> {
    fn ask(&self, call: &Call<'_>) -> world::Called {
        let operation = format!("{}.{}", call.adapter, call.operation);
        self.world.call(&operation, &given(call.params), call.key)
    }
}

/// What a write says of its file: the world names it, and the engine needs
/// its size and its digest.
fn receipt(call: &Call<'_>) -> Vec<u8> {
    let bytes = call.params.to_canonical().into_bytes();
    let digest = raw_digest(&bytes);
    format!("{{\"bytes\":{},\"digest\":\"{digest}\"}}", bytes.len()).into_bytes()
}

impl Adapters for Around<'_> {
    fn manifest(&self, adapter: &str) -> Option<Json> {
        self.setup.installed(adapter)
    }

    fn ready(&self, adapter: &str, _: &str) -> Result<(), String> {
        match self.setup.changed(adapter) {
            Some("program") => Err("adapter_target".to_owned()),
            Some("tools") => Err("adapter_tools".to_owned()),
            _ => Ok(()),
        }
    }

    fn call(&self, call: &Call<'_>) -> Called {
        match self.ask(call) {
            world::Called::Done(_) if call.operation.starts_with("write_") => {
                Called::Done(receipt(call))
            }
            world::Called::Done(value) => Called::Done(mine(&value).to_canonical().into_bytes()),
            world::Called::Raw(text) => Called::Done(text.into_bytes()),
            world::Called::Refused(fault) => Called::NotApplied(fault),
            world::Called::NotSent => Called::NotSent,
            world::Called::Error(code) => Called::Unknown(format!("error {code}")),
            world::Called::Lost | world::Called::Found(_) => {
                Called::Unknown("no answer".to_owned())
            }
            world::Called::Die => Called::Stopped,
        }
    }

    fn find(&self, call: &Call<'_>) -> Found {
        match self.ask(call) {
            world::Called::Found(answer) if answer == "applied" => Found::Applied(receipt(call)),
            world::Called::Found(answer) if answer == "not_applied" => Found::NotApplied,
            world::Called::Die => Found::Stopped,
            _ => Found::Unknown,
        }
    }
}

impl Model for Around<'_> {
    fn infer(&self, request: &Json, _: &Json, _: Option<&str>, _: &Permit) -> Asked {
        let Json::Object(members) = request else {
            return Asked::Lost;
        };
        let two = members
            .iter()
            .filter(|(name, _)| *name != "schema")
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        match self.world.infer(&given(&Json::Object(two))) {
            world::Modelled::Text {
                raw,
                tokens,
                revision,
                fault,
            } => Asked::Text {
                raw: raw.into_bytes(),
                tokens: Some(Tokens {
                    input: tokens,
                    ..Tokens::default()
                }),
                fault,
                revision: match revision {
                    world::Revision::Approved => Some(REVISION.to_owned()),
                    world::Revision::Other(other) => Some(other),
                    world::Revision::Unnamed => None,
                },
            },
            world::Modelled::Throttled(after) => Asked::Throttled(after),
            world::Modelled::NotSent(fault) => Asked::NotSent(fault),
            world::Modelled::Refused(fault) => Asked::Refused(fault),
            world::Modelled::Held(fault) => Asked::Held(fault),
            world::Modelled::Lost => Asked::Lost,
            world::Modelled::Die => Asked::Stopped,
        }
    }

    fn wait(&self, ms: i64) -> bool {
        self.world.wait(ms);
        true
    }
}

impl Places for Around<'_> {
    fn secret(&self, entry: &str) -> Option<String> {
        self.world.secret(entry)
    }

    fn path(&self, name: &str) -> Option<String> {
        let inputs = self.world.case().get("inputs");
        let is_input = inputs.is_some_and(|inputs| inputs.get(name).is_some());
        Some(if is_input {
            format!("/made-up/{name}")
        } else {
            self.world.folder(name)
        })
    }

    fn is_gone(&self, worker: &str) -> bool {
        let number = worker.strip_prefix("worker-");
        let number = number.and_then(|number| number.parse().ok());
        number.is_some_and(|number| self.dead.contains(&number))
    }
}
