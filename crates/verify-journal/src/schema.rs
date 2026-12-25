use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use crate::fault::{Check, Fault, fault, must, named};
use crate::pattern::Pattern;
use crate::read::read;
use crate::times::{in_range, millis};
use crate::value::Value;

const JOURNAL: &str = "journal.schema.json";
const DECISION: &str = "decision.schema.json";
const LOCK: &str = "lock.schema.json";

pub(crate) struct Schemas {
    files: HashMap<&'static str, Value>,
    patterns: HashMap<String, Pattern>,
}

pub(crate) fn schemas() -> &'static Schemas {
    static LOADED: OnceLock<Schemas> = OnceLock::new();
    LOADED.get_or_init(|| {
        let sources: [(&str, &[u8]); 3] = [
            (
                JOURNAL,
                include_bytes!("../../../spec/v1/journal.schema.json"),
            ),
            (
                DECISION,
                include_bytes!("../../../spec/v1/decision.schema.json"),
            ),
            (LOCK, include_bytes!("../../../spec/v1/lock.schema.json")),
        ];
        let mut files = HashMap::new();
        let mut patterns = HashMap::new();
        for (name, source) in sources {
            let file = read(source).unwrap_or(Value::Null);
            compile(&file, &mut patterns);
            files.insert(name, file);
        }
        Schemas { files, patterns }
    })
}

fn compile(schema: &Value, patterns: &mut HashMap<String, Pattern>) {
    if let Some(text) = schema.get("pattern").text()
        && let Some(pattern) = Pattern::new(text)
    {
        patterns.insert(text.to_owned(), pattern);
    }
    schema.members().for_each(|(_, s)| compile(s, patterns));
    schema.items().iter().for_each(|s| compile(s, patterns));
}

const OTHER_TYPE: &str = "other type";

impl Schemas {
    pub(crate) fn journal(&self, definition: &str, value: &Value) -> Check {
        self.definition(JOURNAL, definition, value)
    }

    pub(crate) fn decision(&self, definition: &str, value: &Value) -> Check {
        self.definition(DECISION, definition, value)
    }

    pub(crate) fn lock(&self, definition: &str, value: &Value) -> Check {
        self.definition(LOCK, definition, value)
    }

    fn definition(&self, file: &str, definition: &str, value: &Value) -> Check {
        self.refer(file, &format!("#/$defs/{definition}"), value)
            .map_err(shape)
    }

    fn refer(&self, file: &str, reference: &str, value: &Value) -> Check {
        let (other, path) = reference.split_once('#').ok_or(fault("shape"))?;
        let file = if other.is_empty() { file } else { other };
        let mut schema = self.files.get(file).ok_or(fault("shape"))?;
        for part in path.split('/').skip(1) {
            schema = schema.member(part).ok_or(fault("shape"))?;
        }
        if let Some(text) = value.text() {
            if path.ends_with("/time") || path.ends_with("/Time") {
                must(millis(text).is_some(), "time")?;
            }
            self.fits(file, schema, value)?;
            if path.ends_with("/decimal") {
                must(in_range(text), "decimal_range")?;
            }
            return Ok(());
        }
        self.fits(file, schema, value)
    }

    fn fits(&self, file: &str, schema: &Value, value: &Value) -> Check {
        if let Some(wanted) = schema.get("type").text() {
            must(wanted == type_of(value), OTHER_TYPE)?;
        }
        if let Some(reference) = schema.get("$ref").text() {
            self.refer(file, reference, value)?;
        }
        if let Some(wanted) = schema.member("const") {
            must(wanted == value, "shape")?;
        }
        if let Some(wanted) = schema.member("enum") {
            must(wanted.items().contains(value), "shape")?;
        }
        self.choices(file, schema, value)?;
        match value {
            Value::Text(text) => self.text(schema, text),
            Value::Int(number) => {
                let least = schema.get("minimum").int().unwrap_or(i64::MIN);
                let most = schema.get("maximum").int().unwrap_or(i64::MAX);
                must((least..=most).contains(number), "shape")
            }
            Value::List(items) => self.list(file, schema, items),
            Value::Object(_) => self.object(file, schema, value),
            Value::Null | Value::Bool(_) => Ok(()),
        }
    }

    fn choices(&self, file: &str, schema: &Value, value: &Value) -> Check {
        for part in schema.get("allOf").items() {
            self.fits(file, part, value)?;
        }
        if let Some(condition) = schema.member("if")
            && self.fits(file, condition, value).is_ok()
        {
            self.fits(file, schema.get("then"), value)?;
        }
        for (choice, only_one) in [("anyOf", false), ("oneOf", true)] {
            let Some(parts) = schema.member(choice) else {
                continue;
            };
            let results = parts.items().iter().map(|s| self.fits(file, s, value));
            let (fitting, faults): (Vec<_>, Vec<_>) = results.partition(Result::is_ok);
            must(fitting.len() < 2 || !only_one, "shape")?;
            if fitting.is_empty() {
                let mut faults = faults.into_iter().filter_map(Result::err);
                return Err(faults
                    .find(|f| f.reason != OTHER_TYPE)
                    .unwrap_or(fault("shape")));
            }
        }
        Ok(())
    }

    fn text(&self, schema: &Value, text: &str) -> Check {
        if let Some(pattern) = schema.get("pattern").text() {
            let pattern = self.patterns.get(pattern).ok_or(fault("shape"))?;
            must(pattern.fits(text), "shape")?;
        }
        let least = schema.get("minLength").num();
        must(Value::from(text.chars().count()).num() >= least, "shape")
    }

    fn list(&self, file: &str, schema: &Value, items: &[Value]) -> Check {
        must(
            Value::from(items.len()).num() >= schema.get("minItems").num(),
            "shape",
        )?;
        if schema.get("uniqueItems").is_true() {
            let texts: BTreeSet<String> = items.iter().map(Value::to_string).collect();
            must(texts.len() == items.len(), "shape")?;
        }
        if let Some(wanted) = schema.member("items") {
            for item in items {
                self.fits(file, wanted, item)?;
            }
        }
        Ok(())
    }

    fn object(&self, file: &str, schema: &Value, value: &Value) -> Check {
        let known = schema.get("properties");
        let least = schema.get("minProperties").num();
        must(Value::from(value.members().count()).num() >= least, "shape")?;
        let others = schema.get("additionalProperties");
        for (name, inner) in value.members() {
            if let Some(names) = schema.member("propertyNames") {
                self.fits(file, names, &Value::from(name)).map_err(shape)?;
            }
            match known.member(name) {
                Some(wanted) => self.fits(file, wanted, inner)?,
                None if *others == Value::Bool(false) => {
                    return Err(named("unknown_field", name));
                }
                None => self.fits(file, others, inner)?,
            }
        }
        for name in schema.get("required").items() {
            let name = name.str();
            if value.member(name).is_none() {
                return Err(named("missing_field", name));
            }
        }
        Ok(())
    }
}

fn shape(found: Fault) -> Fault {
    if found.reason == OTHER_TYPE {
        fault("shape")
    } else {
        found
    }
}

fn type_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Int(_) => "integer",
        Value::Text(_) => "string",
        Value::List(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::{compile, schemas};
    use crate::value::Value;
    use std::collections::HashMap;

    const KEYWORDS: &str = "$defs $id $ref $schema additionalProperties allOf anyOf const \
        description enum if items maximum minItems minLength minProperties minimum oneOf pattern \
        properties propertyNames required then title type uniqueItems";

    fn walk(schema: &Value) {
        for (keyword, inner) in schema.members() {
            assert!(
                KEYWORDS.split(' ').any(|k| k == keyword),
                "the keyword {keyword} is not judged"
            );
            match keyword {
                "properties" | "$defs" => inner.members().for_each(|(_, s)| walk(s)),
                "const" | "enum" => {}
                "pattern" => {
                    let mut patterns = HashMap::new();
                    compile(schema, &mut patterns);
                    assert!(patterns.contains_key(inner.str()), "{inner}");
                }
                _ => {
                    walk(inner);
                    inner.items().iter().for_each(walk);
                }
            }
        }
    }

    #[test]
    fn every_keyword_and_pattern_of_the_schemas_is_judged() {
        assert_eq!(schemas().files.len(), 3);
        for file in schemas().files.values() {
            assert!(!file.is_null());
            walk(file);
        }
    }
}
