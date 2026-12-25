use mandate_ir::Value;
use mandate_testkit::{files, read_json, read_text, subdirectories};

use crate::schema::misfit;

const DIR: &str = "conformance/run";

/// A program as a case gives it.
#[derive(Clone, Debug)]
pub struct Source {
    /// `main`, `other` or `ir`.
    pub name: String,
    /// The text, or the IR as JSON.
    pub text: String,
    /// Whether `text` is IR.
    pub is_ir: bool,
}

/// One case of `conformance/run/`.
#[derive(Clone, Debug)]
pub struct Case {
    id: String,
    value: Value,
    sources: Vec<Source>,
}

impl Case {
    /// The ids of all cases, sorted.
    ///
    /// # Errors
    ///
    /// When the directory cannot be listed.
    pub fn ids() -> Result<Vec<String>, String> {
        subdirectories(DIR)
    }

    /// Reads the case `id`.
    ///
    /// # Errors
    ///
    /// When a file is missing, or the case does not fit its schema.
    pub fn read(id: &str) -> Result<Case, String> {
        let schema = read_json(&format!("{DIR}/case.schema.json"))?;
        let value = read_json(&format!("{DIR}/{id}/case.json"))?;
        if let Some(problem) = misfit(&schema, &schema, &value, "") {
            return Err(format!("{id}: {problem}"));
        }
        if value.get("id").and_then(Value::as_str) != Some(id) {
            return Err(format!("{id}: the id is not the name of the directory"));
        }
        let mut sources = Vec::new();
        for file in files(&format!("{DIR}/{id}"))? {
            let (name, is_ir) = match file.as_str() {
                "program.mdt" => ("main", false),
                "other.mdt" => ("other", false),
                "program.ir.json" => ("ir", true),
                "case.json" => continue,
                _ => return Err(format!("{id}: {file} is no file of a case")),
            };
            sources.push(Source {
                name: name.to_owned(),
                text: read_text(&format!("{DIR}/{id}/{file}"))?,
                is_ir,
            });
        }
        Ok(Case {
            id: id.to_owned(),
            value,
            sources,
        })
    }

    /// A case made from its parts, which may stand elsewhere. `value` is what
    /// `case.json` would hold.
    ///
    /// # Errors
    ///
    /// When the case does not fit its schema.
    pub fn of(value: Value, sources: Vec<Source>) -> Result<Case, String> {
        let schema = read_json(&format!("{DIR}/case.schema.json"))?;
        if let Some(problem) = misfit(&schema, &schema, &value, "") {
            return Err(problem);
        }
        let id = value.get("id").and_then(Value::as_str).unwrap_or_default();
        Ok(Case {
            id: id.to_owned(),
            value,
            sources,
        })
    }

    /// Its id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// A member of `case.json`; `None` when the case leaves it out.
    #[must_use]
    pub fn get(&self, member: &str) -> Option<&Value> {
        self.value.get(member)
    }

    /// One of its programs.
    #[must_use]
    pub fn source(&self, name: &str) -> Option<&Source> {
        self.sources.iter().find(|source| source.name == name)
    }

    pub(crate) fn list(&self, member: &str) -> &[Value] {
        self.get(member)
            .and_then(Value::as_array)
            .unwrap_or_default()
    }
}
