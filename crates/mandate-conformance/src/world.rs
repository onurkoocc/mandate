use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use mandate_testkit::{Map, Value, canonicalize};

use crate::case::Case;
use crate::keys::{Key, ORIGIN, RP_ID, hex, sha};
use crate::run::{self, Verifier};
use crate::runtime::Runtime;

const START: &str = "2027-01-15T08:00:00.000Z";

/// A side of a commit of the ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// The transaction is ready and not stored.
    BeforeCommit,
    /// The transaction is stored.
    AfterCommit,
}

/// What an adapter answered.
#[derive(Clone, Debug)]
pub enum Called {
    /// It did what it was asked. For a read, this is the input as the case
    /// gives it.
    Done(Value),
    /// It refused, in the typed form that proves that nothing was done.
    Refused(String),
    /// There is proof that the request never left.
    NotSent,
    /// The request may have left, and no answer came.
    Lost,
    /// An error of the protocol came, which proves nothing.
    Error(i64),
    /// This text came as the answer.
    Raw(String),
    /// What a reconciliation found: `applied`, `not_applied` or `unknown`.
    Found(String),
    /// The process has to die now.
    Die,
}

/// What a service says of the revision that answered.
#[derive(Clone, Debug)]
pub enum Revision {
    /// It is the approved one.
    Approved,
    /// It is this one.
    Other(String),
    /// Nothing.
    Unnamed,
}

/// What the model answered.
#[derive(Clone, Debug)]
pub enum Modelled {
    /// An answer.
    Text {
        /// The text, as it came.
        raw: String,
        /// The tokens it used, in and out.
        tokens: i64,
        /// The revision that answered.
        revision: Revision,
        /// Why the answer is none, although it was paid for.
        fault: Option<String>,
    },
    /// The provider asks to wait, for so many milliseconds when it says how
    /// long.
    Throttled(Option<i64>),
    /// The request never left, for the reason of this name.
    NotSent(String),
    /// The request is refused, by this name, and nothing was spent.
    Refused(String),
    /// The request left and may have cost something; by this name it must not
    /// be sent again before a person has looked.
    Held(String),
    /// No answer came.
    Lost,
    /// The process has to die now.
    Die,
}

/// A person of the case.
#[derive(Clone, Debug)]
pub struct Member {
    /// The name in the case.
    pub id: String,
    /// The name that no file may hold.
    pub name: Option<String>,
    /// Their roles; `None` is every role of the program.
    pub roles: Option<Vec<String>>,
    /// `ed25519` or `webauthn-ed25519`.
    pub alg: String,
    /// The id of the key.
    pub key: String,
    /// The public key, as SPKI in base64url.
    pub public_key: String,
    /// Whether the binding gives this person their roles.
    pub bound: bool,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) now: i64,
    pub(crate) worker: u32,
    pub(crate) dead: bool,
    pub(crate) boundaries: u32,
    pub(crate) die_at: Option<u32>,
    pub(crate) problems: Vec<String>,
    pub(crate) calls: BTreeMap<String, u32>,
    pub(crate) applied: BTreeMap<String, u32>,
    pub(crate) files: BTreeMap<String, Value>,
    pub(crate) requests: Vec<Value>,
    /// Whether the answer to the last request is not in the journal yet.
    pub(crate) asking: bool,
    pub(crate) sent: Vec<(Value, Option<Value>, String)>,
    pub(crate) cards: BTreeMap<usize, String>,
    pub(crate) approved: Vec<String>,
    pub(crate) pending: bool,
    pub(crate) died_sending: bool,
    pub(crate) drawn: BTreeSet<String>,
    pub(crate) nonces: BTreeSet<String>,
    pub(crate) keys: BTreeMap<(String, String), String>,
    sending: bool,
    taken: BTreeSet<String>,
    interrupted: BTreeMap<usize, u32>,
    asked: BTreeMap<String, u32>,
    seen: BTreeMap<usize, u32>,
    draws: u32,
}

/// Everything that is outside the runtime.
pub struct World<'a> {
    pub(crate) case: &'a Case,
    pub(crate) runtime: &'a dyn Runtime,
    pub(crate) verifier: Option<Verifier>,
    pub(crate) state: RefCell<State>,
}

fn text<'v>(value: &'v Value, member: &str) -> Option<&'v str> {
    value.get(member).and_then(Value::as_str)
}

fn count(map: &mut BTreeMap<String, u32>, key: &str) -> u32 {
    let n = map.entry(key.to_owned()).or_default();
    *n = n.saturating_add(1);
    *n
}

fn number(text: &str, from: usize, to: usize) -> Option<i64> {
    text.get(from..to)?.parse().ok()
}

/// Milliseconds since 1970 of `2027-01-15T08:00:00.000Z`.
fn milliseconds(time: &str) -> Option<i64> {
    let year = number(time, 0, 4)?;
    let month = number(time, 5, 7)?;
    let day = number(time, 8, 10)?;
    let shifted = if month > 2 {
        month.checked_sub(3)?
    } else {
        month.checked_add(9)?
    };
    let year = if month > 2 {
        year
    } else {
        year.checked_sub(1)?
    };
    let leaps = (year / 4)
        .checked_sub(year / 100)?
        .checked_add(year / 400)?;
    let days = year
        .checked_mul(365)?
        .checked_add(leaps)?
        .checked_add(shifted.checked_mul(153)?.checked_add(2)? / 5)?
        .checked_add(day)?
        .checked_sub(719_469)?;
    let minutes = days
        .checked_mul(24)?
        .checked_add(number(time, 11, 13)?)?
        .checked_mul(60)?
        .checked_add(number(time, 14, 16)?)?;
    let seconds = minutes
        .checked_mul(60)?
        .checked_add(number(time, 17, 19)?)?;
    seconds
        .checked_mul(1000)?
        .checked_add(number(time, 20, 23)?)
}

/// Milliseconds of `16m`.
pub(crate) fn span(text: &str) -> i64 {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = match text.get(digits.len()..) {
        Some("ms") => 1,
        Some("s") => 1000,
        Some("m") => 60_000,
        Some("h") => 3_600_000,
        _ => 86_400_000,
    };
    digits
        .parse::<i64>()
        .unwrap_or_default()
        .saturating_mul(unit)
}

impl<'a> World<'a> {
    pub(crate) fn new(
        case: &'a Case,
        runtime: &'a dyn Runtime,
        verifier: Option<Verifier>,
        die_at: Option<u32>,
    ) -> World<'a> {
        let clock = case.get("clock").and_then(Value::as_str).unwrap_or(START);
        World {
            case,
            runtime,
            verifier,
            state: RefCell::new(State {
                now: milliseconds(clock).unwrap_or_default(),
                worker: 1,
                die_at,
                ..State::default()
            }),
        }
    }

    /// The case: its `inputs`, `adapters`, `assurance`, `answer_within`,
    /// `sees`, `signed_by`, `secrets` and `tariff` say how the runtime is set
    /// up.
    #[must_use]
    pub fn case(&self) -> &Case {
        self.case
    }

    /// The time, in milliseconds since 1970.
    #[must_use]
    pub fn now(&self) -> i64 {
        self.state.borrow().now
    }

    /// 32 bytes in hex that no draw gave before.
    #[must_use]
    pub fn draw(&self) -> String {
        let mut state = self.state.borrow_mut();
        state.draws = state.draws.saturating_add(1);
        let draw = hex(&sha(format!("made-up draw {}", state.draws).as_bytes()));
        state.drawn.insert(draw.clone());
        draw
    }

    /// The value in an entry of this computer's safe.
    #[must_use]
    pub fn secret(&self, entry: &str) -> Option<String> {
        let (_, value) = self.entries().into_iter().find(|(name, _)| name == entry)?;
        self.state.borrow_mut().taken.insert(entry.to_owned());
        Some(value)
    }

    /// The path that an output folder is bound to.
    #[must_use]
    pub fn folder(&self, output: &str) -> String {
        self.state.borrow_mut().taken.insert(output.to_owned());
        let folders = self.case.get("folders");
        let given = folders.and_then(|folders| text(folders, output));
        given.map_or_else(|| format!("/made-up/{output}"), str::to_owned)
    }

    fn entries(&self) -> Vec<(String, String)> {
        let adapters = self.case.get("secrets").and_then(Value::as_object);
        let secrets = adapters.into_iter().flat_map(Map::iter);
        secrets
            .filter_map(|(_, secrets)| secrets.as_object())
            .flat_map(Map::iter)
            .filter_map(|(_, one)| Some((text(one, "entry")?.into(), text(one, "value")?.into())))
            .collect()
    }

    /// A secret or a folder of the case that the runtime did not ask for.
    pub(crate) fn not_taken(&self) -> Option<String> {
        let folders = self.case.get("folders").and_then(Value::as_object);
        let folders = folders.into_iter().flat_map(Map::keys).map(str::to_owned);
        let entries = self.entries().into_iter().map(|(entry, _)| entry);
        let taken = &self.state.borrow().taken;
        folders.chain(entries).find(|name| !taken.contains(name))
    }

    /// The origin and the relying party id of the local app.
    #[must_use]
    pub fn app(&self) -> (&'static str, &'static str) {
        (ORIGIN, RP_ID)
    }

    /// The people.
    #[must_use]
    pub fn people(&self) -> Vec<Member> {
        let Some(people) = self.case.get("people").and_then(Value::as_object) else {
            return vec![member("ana", None)];
        };
        people.iter().map(|(id, p)| member(id, Some(p))).collect()
    }

    /// The company and the country that the model's data goes to; `None` for a
    /// model on this computer.
    #[must_use]
    pub fn destination(&self) -> Option<(&str, &str)> {
        let destination = self.case.get("destination")?;
        Some((text(destination, "company")?, text(destination, "country")?))
    }

    /// Lets so many milliseconds pass, in which the runtime does nothing.
    pub fn wait(&self, ms: i64) {
        let mut state = self.state.borrow_mut();
        state.now = state.now.saturating_add(ms);
    }

    /// How long a question may wait, in milliseconds.
    #[must_use]
    pub fn answer_within(&self) -> Option<i64> {
        let within = self.case.get("answer_within").and_then(Value::as_str);
        within.map(span)
    }

    /// The signature of a person over these bytes, as the preparer of a
    /// package, with their public key as SPKI.
    #[must_use]
    pub fn signature(&self, person: &str, bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        self.key(person).sign(bytes)
    }

    pub(crate) fn key(&self, person: &str) -> Key {
        let entry = self.case.get("people").and_then(|p| p.get(person));
        key(person, entry)
    }

    /// Called on both sides of every commit, with the types of the events
    /// that it stores. `false` orders the process to die.
    #[must_use]
    pub fn commit(&self, moment: Moment, events: &[&str]) -> bool {
        let at = match moment {
            Moment::BeforeCommit => "before_commit",
            Moment::AfterCommit => "after_commit",
        };
        if moment == Moment::AfterCommit {
            let mut state = self.state.borrow_mut();
            for event in events {
                match *event {
                    "action_committed" => state.sending = true,
                    "action_confirmed" | "action_rejected" | "action_not_sent"
                    | "action_reconciled" => state.sending = false,
                    "command_completed" | "command_throttled" | "charge_possible" => {
                        state.asking = false;
                    }
                    _ => {}
                }
            }
        }
        let lives = self.lives(at, "event", events);
        if lives && moment == Moment::AfterCommit {
            self.interrupt(events);
        }
        lives
    }

    fn interrupt(&self, events: &[&str]) {
        for (n, entry) in self.case.list("interrupt").iter().enumerate() {
            if !text(entry, "after_commit").is_some_and(|name| events.contains(&name)) {
                continue;
            }
            let seen = {
                let mut state = self.state.borrow_mut();
                let seen = state.interrupted.entry(n).or_default();
                *seen = seen.saturating_add(1);
                i64::from(*seen)
            };
            let nth = entry.get("nth").and_then(Value::as_i64).unwrap_or(1);
            if let Some(steps) = entry.get("meanwhile").filter(|_| nth == seen) {
                run::meanwhile(self, steps);
            }
        }
    }

    /// Looks at the key that another system would get for a write, JNL-14.
    fn look_at_key(&self, operation: &str, params: &Value, key: Option<&str>) {
        let write = self
            .asks_about(operation)
            .unwrap_or_else(|| operation.to_owned());
        let (member, key) = match (self.differs(&write, "key"), key) {
            (None, None) => return,
            (None, Some(_)) => {
                return self.problem(format!("{operation} has no business key and got a key"));
            }
            (Some(_), None) => return self.problem(format!("{operation} got no key")),
            (Some(member), Some(key)) => (member, key),
        };
        let digits = key.strip_prefix("hmac-sha256:").unwrap_or_default();
        let is_digit = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
        if digits.len() != 64 || !digits.chars().all(is_digit) {
            return self.problem(format!("{operation} got a key that is no keyed value"));
        }
        let business = text(params, &member).unwrap_or_default().to_owned();
        let mut state = self.state.borrow_mut();
        let one = (write, business);
        let known = state.keys.get(&one).map(String::as_str);
        let shared = state.keys.iter().any(|(o, k)| *o != one && k == key);
        if shared || known.is_some_and(|known| known != key) {
            let problem = format!("{operation} got a key that does not stand for its business key");
            state.problems.push(problem);
        }
        state.keys.insert(one, key.to_owned());
    }

    /// Calls an operation, such as `adapters.csv.write_new_csv`, with its
    /// parameters. A read has `{"input": name}`, a reconciliation has the
    /// parameters of the write it asks about, and a write has what the
    /// manifest says. `key` is the keyed value of JNL-14 for an operation
    /// with a business key, and for its reconciliation.
    #[must_use]
    pub fn call(&self, operation: &str, params: &Value, key: Option<&str>) -> Called {
        if !self.lives("before_call", "call", &[operation]) {
            return Called::Die;
        }
        self.look_at_key(operation, params, key);
        let nth = count(&mut self.state.borrow_mut().asked, operation);
        let entry = self.case.list("script").iter().find(|entry| {
            let at = entry.get("nth").and_then(Value::as_i64);
            text(entry, "on") == Some(operation) && at.is_none_or(|at| at == i64::from(nth))
        });
        let others = || {
            if let Some(steps) = entry.and_then(|e| e.get("meanwhile")) {
                run::meanwhile(self, steps);
            }
        };
        let what = entry.and_then(|e| text(e, "do")).unwrap_or("apply");
        if what == "not_sent" {
            others();
            return Called::NotSent;
        }
        count(&mut self.state.borrow_mut().calls, operation);
        let before = [
            "refuse",
            "lost_before",
            "error_before",
            "die_before",
            "answer",
        ];
        let done = if before.contains(&what) {
            Value::Null
        } else {
            self.apply(operation, params)
        };
        others();
        let code = || entry.and_then(|e| e.get("code")).and_then(Value::as_i64);
        let given = |member| {
            entry
                .and_then(|e| text(e, member))
                .unwrap_or_default()
                .to_owned()
        };
        let answer = match what {
            "refuse" => Called::Refused(given("fault")),
            "lost_before" | "lost_after" | "die_before" | "die_after" => Called::Lost,
            "error_before" | "error_after" => Called::Error(code().unwrap_or(-32000)),
            "return" => Called::Raw(given("raw")),
            "answer" => Called::Found(given("answer")),
            _ => match self.asks_about(operation) {
                Some(write) => Called::Found(self.find(&write, params)),
                None => Called::Done(done),
            },
        };
        if self.lives("after_call", "call", &[operation]) {
            answer
        } else {
            Called::Die
        }
    }

    /// Asks the model about one row. `request` is `{"prompt": text, "give":
    /// value}`, exactly what the model is given beside the schema.
    #[must_use]
    pub fn infer(&self, request: &Value) -> Modelled {
        if !self.lives("before_call", "call", &["model"]) {
            return Modelled::Die;
        }
        let nth = {
            let mut state = self.state.borrow_mut();
            state.requests.push(request.clone());
            state.asking = true;
            state.requests.len()
        };
        let Some(entry) = self.case.list("model").get(nth.saturating_sub(1)) else {
            self.problem(format!(
                "the model was asked {nth} times, more than the case allows"
            ));
            return Modelled::Lost;
        };
        if let Some(steps) = entry.get("meanwhile") {
            run::meanwhile(self, steps);
        }
        if !self.lives("after_call", "call", &["model"]) {
            return Modelled::Die;
        }
        match text(entry, "do") {
            Some("throttled") => Modelled::Throttled(text(entry, "after").map(span)),
            Some("not_sent") => {
                Modelled::NotSent(text(entry, "fault").unwrap_or_default().to_owned())
            }
            Some("refused") => {
                Modelled::Refused(text(entry, "fault").unwrap_or_default().to_owned())
            }
            Some("held") => Modelled::Held(text(entry, "fault").unwrap_or_default().to_owned()),
            Some(_) => Modelled::Lost,
            None => Modelled::Text {
                raw: text(entry, "raw").unwrap_or_default().to_owned(),
                tokens: entry.get("tokens").and_then(Value::as_i64).unwrap_or(10),
                revision: match (entry.get("revision"), text(entry, "revision")) {
                    (None, _) => Revision::Approved,
                    (_, Some(other)) => Revision::Other(other.to_owned()),
                    _ => Revision::Unnamed,
                },
                fault: text(entry, "fault").map(str::to_owned),
            },
        }
    }

    pub(crate) fn problem(&self, problem: String) {
        self.state.borrow_mut().problems.push(problem);
    }

    fn lives(&self, at: &str, member: &str, names: &[&str]) -> bool {
        let mut state = self.state.borrow_mut();
        if state.dead {
            state.problems.push(format!(
                "a process that had to die went on to {at} {names:?}"
            ));
            return false;
        }
        let boundary = state.boundaries;
        state.boundaries = boundary.saturating_add(1);
        let mut dies = state.die_at == Some(boundary);
        for (n, crash) in self.case.list("crash").iter().enumerate() {
            if text(crash, "at") == Some(at)
                && text(crash, member).is_some_and(|name| names.contains(&name))
            {
                let seen = state.seen.entry(n).or_default();
                *seen = seen.saturating_add(1);
                let nth = crash.get("nth").and_then(Value::as_i64).unwrap_or(1);
                dies = dies || nth == i64::from(*seen);
            }
        }
        if state.asking && state.die_at == Some(boundary) {
            state.requests.pop();
            state.asking = false;
        }
        state.dead = dies;
        state.died_sending = state.died_sending || (dies && state.sending);
        !dies
    }

    fn differs(&self, operation: &str, member: &str) -> Option<String> {
        let entry = self.case.get("adapters")?.get(operation)?;
        text(entry, member).map(str::to_owned)
    }

    /// The write that a reconciliation asks about.
    fn asks_about(&self, operation: &str) -> Option<String> {
        let (adapter, name) = operation.rsplit_once('.')?;
        let adapters = self.case.get("adapters")?.as_object()?;
        adapters
            .iter()
            .find(|(other, entry)| {
                other.rsplit_once('.').is_some_and(|(a, _)| a == adapter)
                    && text(entry, "reconcile") == Some(name)
            })
            .map(|(other, _)| other.to_owned())
    }

    fn find(&self, write: &str, params: &Value) -> String {
        let key = self.differs(write, "key").unwrap_or_default();
        let known =
            text(params, &key).is_some_and(|name| self.state.borrow().files.contains_key(name));
        if known { "applied" } else { "not_applied" }.to_owned()
    }

    fn apply(&self, operation: &str, params: &Value) -> Value {
        if let Some(input) = text(params, "input") {
            let given = self.case.get("inputs").and_then(|inputs| inputs.get(input));
            return given.cloned().unwrap_or_else(|| {
                self.problem(format!(
                    "{operation} reads {input}, which the case does not have"
                ));
                Value::Null
            });
        }
        if self.asks_about(operation).is_some() {
            return Value::Null;
        }
        let name = text(params, "name").unwrap_or_default().to_owned();
        let repeats = self.differs(operation, "retry").as_deref() == Some("idempotent");
        let mut state = self.state.borrow_mut();
        if !(repeats && state.files.contains_key(&name)) {
            count(&mut state.applied, operation);
            let rows = params.get("rows").cloned().unwrap_or(Value::Null);
            state.files.insert(name.clone(), rows);
        }
        let receipt: Map = [("name", Value::from(name))].into_iter().collect();
        Value::from(receipt)
    }

    pub(crate) fn given(&self) -> Vec<String> {
        self.state
            .borrow()
            .requests
            .iter()
            .map(canonicalize)
            .collect()
    }
}

fn key(person: &str, entry: Option<&Value>) -> Key {
    let alg = entry.and_then(|e| text(e, "key")).unwrap_or("ed25519");
    let counter = entry.and_then(|e| e.get("counter")).and_then(Value::as_i64);
    let counter = counter.and_then(|n| u32::try_from(n).ok());
    Key::of(person, alg, counter.unwrap_or_default())
}

fn member(id: &str, entry: Option<&Value>) -> Member {
    let key = key(id, entry);
    let roles = entry.and_then(|e| e.get("roles")).and_then(Value::as_array);
    Member {
        id: id.to_owned(),
        name: entry.and_then(|e| text(e, "name")).map(str::to_owned),
        roles: roles.map(|r| {
            r.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        }),
        public_key: key.public(),
        key: key.id(),
        alg: key.alg,
        bound: entry.and_then(|e| e.get("bound")) != Some(&Value::Bool(false)),
    }
}

#[cfg(test)]
mod tests {
    use super::{milliseconds, span};

    #[test]
    fn times_and_spans_are_milliseconds() {
        assert_eq!(milliseconds("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(
            milliseconds("2027-01-15T08:00:00.000Z"),
            Some(1_800_000_000_000)
        );
        assert_eq!(
            milliseconds("2024-02-29T23:59:59.999Z"),
            Some(1_709_251_199_999)
        );
        assert_eq!(span("16m"), 960_000);
        assert_eq!(span("0s"), 0);
        assert_eq!(span("250ms"), 250);
    }
}
