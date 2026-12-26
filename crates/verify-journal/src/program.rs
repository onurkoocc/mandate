use crate::crypto::digest;
use crate::fault::{Check, must};
use crate::times::decimals;
use crate::value::Value;
use std::cmp::Ordering;
use std::collections::BTreeSet;

pub(crate) struct Program<'a>(pub(crate) &'a Value);

impl<'a> Program<'a> {
    fn of_kind(&self, kind: &'a str) -> impl Iterator<Item = (&'a str, &'a Value)> {
        let definitions = self.0.get("defs").members();
        definitions.filter(move |(_, d)| d.get("kind").str() == kind)
    }

    pub(crate) fn has_role(&self, role: &str) -> bool {
        self.of_kind("role").any(|(name, _)| name == role)
    }

    /// The names of its inputs and outputs, which a manifest gives a place.
    pub(crate) fn places(&self) -> BTreeSet<&'a str> {
        let places = self.of_kind("input").chain(self.of_kind("output"));
        places.map(|(name, _)| name).collect()
    }

    pub(crate) fn runs(&self, accepted: &Value) -> Check {
        let mut workflows = self.of_kind("workflow");
        let (workflow, more) = (workflows.next(), workflows.next());
        let workflow = workflow.filter(|(name, workflow)| {
            more.is_none()
                && *name == accepted.get("workflow").str()
                && workflow.get("owner") == accepted.get("owner")
        });
        let budget = workflow.map(|(_, workflow)| workflow.get("budget"));
        must(budget.is_some(), "workflow_mismatch")?;
        let limits = accepted.get("limits");
        let kept = budget.is_some_and(|budget| within(limits, budget));
        must(kept, "limits_mismatch")
    }

    pub(crate) fn criterion(&self, cited: &Value) -> Check<&'a Value> {
        let name = cited.get("contract").str();
        let contract = self.of_kind("contract").find(|(other, _)| *other == name);
        let found = contract.and_then(|(_, contract)| {
            let definition = Value::object([
                ("format", Value::from("mandate/definition/1.0")),
                ("definition", contract.clone()),
                ("name", Value::from(name)),
            ]);
            let mut criteria = contract.get("accept").items().iter();
            let criterion = criteria.find(|c| c.get("name") == cited.get("criterion"));
            criterion.filter(|_| digest(&definition) == cited.get("contract_digest").str())
        });
        must(found.is_some(), "contract_mismatch")?;
        Ok(found.map_or(&Value::Null, |criterion| criterion.get("by")))
    }
}

fn within(limits: &Value, budget: &Value) -> bool {
    let below = |name: &str, most: Option<i64>| {
        most.is_some_and(|most| limits.get(name).int().is_some_and(|limit| limit <= most))
    };
    let counted = ["tokens", "asks"].into_iter().all(|name| {
        let most = budget.member(name);
        most.is_none_or(|most| below(name, most.int()))
    });
    let minutes = budget.get("time_minutes").int();
    let seconds = minutes.map(|minutes| minutes.saturating_mul(60));
    let spend = budget.member("spend").is_none_or(|spend| {
        let limit = limits.get("spend").get(spend.get("currency").str()).text();
        let most = spend.get("amount").text();
        limit
            .zip(most)
            .is_some_and(|(limit, most)| decimals(limit, most) != Ordering::Greater)
    });
    counted && spend && below("seconds", seconds)
}

pub(crate) fn no_looser(assurance: &Value, package: &Value) -> bool {
    let number = |name: &str| assurance.get(name).num() >= package.get(name).num();
    let stops = |settings: &Value| settings.get("retest").str() == "stop";
    number("supervised_runs") && number("sample_rows") && (stops(assurance) || !stops(package))
}
