use std::collections::BTreeMap;

use mandate_runtime::Json;

type Result<T> = std::result::Result<T, String>;

/// An object of the package's own data, whose every name has to be known.
pub(crate) struct Fields {
    of: String,
    left: BTreeMap<String, Json>,
}

impl Fields {
    pub(crate) fn of(json: Json, of: &str) -> Result<Fields> {
        match json {
            Json::Object(left) => Ok(Fields {
                of: of.to_owned(),
                left,
            }),
            _ => Err(format!("{of} is no object")),
        }
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.left.keys().cloned().collect()
    }

    fn wrong(&self, name: &str) -> String {
        format!("{name} of {} is wrong", self.of)
    }

    pub(crate) fn take(&mut self, name: &str) -> Result<Json> {
        self.left
            .remove(name)
            .ok_or_else(|| format!("{} has no {name}", self.of))
    }

    pub(crate) fn text(&mut self, name: &str) -> Result<String> {
        self.maybe(name)?.ok_or_else(|| self.wrong(name))
    }

    pub(crate) fn maybe(&mut self, name: &str) -> Result<Option<String>> {
        match self.take(name)? {
            Json::Null => Ok(None),
            Json::Text(text) if !text.is_empty() => Ok(Some(text)),
            _ => Err(self.wrong(name)),
        }
    }

    pub(crate) fn number<T: std::str::FromStr>(&mut self, name: &str) -> Result<T> {
        match self.take(name)? {
            Json::Number(digits) => digits.parse().map_err(|_| self.wrong(name)),
            _ => Err(self.wrong(name)),
        }
    }

    pub(crate) fn list(&mut self, name: &str) -> Result<Vec<Json>> {
        match self.take(name)? {
            Json::List(items) => Ok(items),
            _ => Err(self.wrong(name)),
        }
    }

    pub(crate) fn texts(&mut self, name: &str) -> Result<Vec<String>> {
        let items = self.list(name)?;
        let texts = items.into_iter().map(|item| match item {
            Json::Text(text) => Ok(text),
            _ => Err(self.wrong(name)),
        });
        texts.collect()
    }

    pub(crate) fn members(&mut self, name: &str) -> Result<BTreeMap<String, Json>> {
        match self.take(name)? {
            Json::Object(members) => Ok(members),
            _ => Err(self.wrong(name)),
        }
    }

    pub(crate) fn one_of<T: Copy>(&mut self, name: &str, all: &[(&str, T)]) -> Result<T> {
        let text = self.text(name)?;
        let found = all.iter().find(|(known, _)| *known == text);
        found
            .map(|(_, value)| *value)
            .ok_or_else(|| self.wrong(name))
    }

    pub(crate) fn done(self) -> Result<()> {
        match self.left.into_keys().next() {
            Some(name) => Err(format!("{} has the unknown field {name}", self.of)),
            None => Ok(()),
        }
    }
}

/// A member of an answer from outside, where a name may be missing.
pub(crate) fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    match json {
        Json::Object(members) => members.get(name).unwrap_or(&Json::Null),
        _ => &Json::Null,
    }
}

pub(crate) fn text<'j>(json: &'j Json, name: &str) -> Option<&'j str> {
    match get(json, name) {
        Json::Text(text) => Some(text),
        _ => None,
    }
}
