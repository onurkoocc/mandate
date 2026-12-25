#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fault {
    pub(crate) reason: &'static str,
    pub(crate) name: Option<String>,
}

pub(crate) type Check<T = ()> = Result<T, Fault>;

pub(crate) fn fault(reason: &'static str) -> Fault {
    Fault { reason, name: None }
}

pub(crate) fn named(reason: &'static str, name: &str) -> Fault {
    let name = Some(name.chars().take(200).collect());
    Fault { reason, name }
}

pub(crate) fn must(holds: bool, reason: &'static str) -> Check {
    if holds { Ok(()) } else { Err(fault(reason)) }
}
