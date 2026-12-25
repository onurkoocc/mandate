use std::collections::BTreeSet;

use mandate_runtime::Json;

use crate::fields::{Fields, number, object, text};
use crate::{Comparison, Numbers, RehearseFault};

const RULE: &str = "sample";

/// A file that a sample keeps. Its content lies beside the sample.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// The program's input that it was given as; empty for the other files.
    pub input: String,
    /// Its name.
    pub name: String,
    /// The SHA-256 of its content, in small hexadecimal digits.
    pub sha256: String,
}

/// What is kept of a month to do it again when the model changes: which
/// files, which program and model, how it ended and at which attempt. It
/// belongs to no program file and no signature, and a person may delete it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// The digest of the package that ran.
    pub package: String,
    /// The model that ran, as the binding has it; `null` without one.
    pub model: Json,
    /// The input files.
    pub inputs: Vec<Kept>,
    /// The map.
    pub map: Kept,
    /// The finished table.
    pub key: Kept,
    /// The file that the run planned to write.
    pub result: Kept,
    /// How many times this month was compared, this one included. No errors
    /// at the fifth attempt is weaker evidence than at the first.
    pub attempt: u64,
    /// Nobody who writes the program has seen the differences of this month.
    pub blind: bool,
    /// The numbers, as [`Numbers::to_json`] gives them.
    pub numbers: Json,
    key_wrong: BTreeSet<String>,
}

impl Kept {
    fn read(json: &Json, at: &str) -> Result<Kept, RehearseFault> {
        let kept = Fields::of(json, RULE, at, &["input", "name", "sha256"])?;
        let sha256 = kept.text("sha256")?;
        let digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if sha256.len() != 64 || !sha256.bytes().all(digit) {
            return kept.fault("sha256", "is no SHA-256");
        }
        Ok(Kept {
            input: kept.text_if("input")?.unwrap_or_default().to_owned(),
            name: kept.text("name")?.to_owned(),
            sha256: sha256.to_owned(),
        })
    }

    fn to_json(&self) -> Json {
        let input = match self.input.as_str() {
            "" => Json::Null,
            input => text(input),
        };
        object([
            ("input", input),
            ("name", text(&self.name)),
            ("sha256", text(&self.sha256)),
        ])
    }
}

impl Sample {
    /// A sample of the first attempt, which nobody has seen.
    #[must_use]
    pub fn new(
        package: &str,
        model: Json,
        inputs: Vec<Kept>,
        [map, key, result]: [Kept; 3],
        numbers: &Numbers,
    ) -> Sample {
        Sample {
            package: package.to_owned(),
            model,
            inputs,
            map,
            key,
            result,
            attempt: 1,
            blind: true,
            numbers: numbers.to_json(),
            key_wrong: BTreeSet::new(),
        }
    }

    /// Notes that a person says of a difference that the key is wrong. It is
    /// counted beside the numbers and changes none of them: to change them,
    /// mend the key and compare again.
    ///
    /// # Errors
    ///
    /// `difference_unknown` when the comparison has no such difference.
    pub fn say_key_is_wrong(
        &mut self,
        comparison: &Comparison,
        id: &str,
    ) -> Result<(), RehearseFault> {
        let mut ids = comparison.differences.iter().map(crate::Difference::id);
        if !ids.any(|other| other == id) {
            return Err(RehearseFault::new("difference_unknown", id));
        }
        self.key_wrong.insert(id.to_owned());
        Ok(())
    }

    /// The differences of which a person said that the key is wrong.
    #[must_use]
    pub fn key_wrong(&self) -> &BTreeSet<String> {
        &self.key_wrong
    }

    /// Reads a sample.
    ///
    /// # Errors
    ///
    /// `sample`, with what is wrong.
    pub fn read(bytes: &[u8]) -> Result<Sample, RehearseFault> {
        let json = Json::read(bytes).map_err(|fault| RehearseFault::new(RULE, fault.name()))?;
        let known = [
            "mandate_sample",
            "package",
            "model",
            "inputs",
            "map",
            "key",
            "result",
            "attempt",
            "blind",
            "numbers",
            "key_wrong",
        ];
        let sample = Fields::of(&json, RULE, "the sample", &known)?;
        if sample.text("mandate_sample")? != "1" {
            return sample.fault("mandate_sample", "is not \"1\"");
        }
        let kept = |name: &str| match sample.get(name) {
            Some(json) => Kept::read(json, name),
            None => sample.fault(name, "is missing"),
        };
        let inputs = sample.list("inputs")?.iter();
        let inputs = inputs.map(|json| Kept::read(json, "an input"));
        let attempt = sample.number("attempt")?;
        if attempt == 0 {
            return sample.fault("attempt", "is 0, and attempts are counted from 1");
        }
        if sample.get("blind").is_none() {
            return sample.fault("blind", "is missing");
        }
        let Some(numbers @ Json::Object(_)) = sample.get("numbers") else {
            return sample.fault("numbers", "is no object");
        };
        Ok(Sample {
            package: sample.text("package")?.to_owned(),
            model: sample.get("model").cloned().unwrap_or(Json::Null),
            inputs: inputs.collect::<Result<_, _>>()?,
            map: kept("map")?,
            key: kept("key")?,
            result: kept("result")?,
            attempt,
            blind: sample.yes("blind")?,
            numbers: numbers.clone(),
            key_wrong: sample.texts("key_wrong")?.into_iter().collect(),
        })
    }

    /// The sample as canonical JSON.
    #[must_use]
    pub fn write(&self) -> String {
        let json = object([
            ("mandate_sample", text("1")),
            ("package", text(&self.package)),
            ("model", self.model.clone()),
            (
                "inputs",
                Json::List(self.inputs.iter().map(Kept::to_json).collect()),
            ),
            ("map", self.map.to_json()),
            ("key", self.key.to_json()),
            ("result", self.result.to_json()),
            ("attempt", number(self.attempt)),
            ("blind", Json::Bool(self.blind)),
            ("numbers", self.numbers.clone()),
            (
                "key_wrong",
                Json::List(self.key_wrong.iter().map(text).collect()),
            ),
        ]);
        json.to_canonical()
    }
}
