use crate::fault::{Check, must, named};
use crate::value::Value;

pub(crate) fn format(document: &Value, wanted: &str) -> Check {
    match document.get("format").text() {
        Some(found) if found != wanted => Err(named("unsupported_format", found)),
        _ => Ok(()),
    }
}

pub(crate) fn features(document: &Value) -> Check {
    let feature = document
        .get("features")
        .items()
        .iter()
        .find_map(Value::text);
    feature.map_or(Ok(()), |name| Err(named("unsupported_feature", name)))
}

pub(crate) fn no_deeper_than_60(value: &Value) -> Check {
    must(value.depth() <= 60, "depth")
}
