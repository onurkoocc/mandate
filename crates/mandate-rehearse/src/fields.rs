use std::collections::BTreeMap;

use mandate_runtime::Json;

use crate::RehearseFault;

type Found<T> = Result<T, RehearseFault>;

/// The members of a JSON object, none of them unknown.
pub(crate) struct Fields<'j> {
    members: &'j BTreeMap<String, Json>,
    rule: &'static str,
    at: String,
}

impl<'j> Fields<'j> {
    pub(crate) fn of(
        json: &'j Json,
        rule: &'static str,
        at: &str,
        known: &[&str],
    ) -> Found<Fields<'j>> {
        let Json::Object(members) = json else {
            return Err(RehearseFault::new(rule, format!("{at} is no object")));
        };
        if let Some(name) = members.keys().find(|name| !known.contains(&name.as_str())) {
            return Err(RehearseFault::new(
                rule,
                format!("{at} has the unknown member \"{name}\""),
            ));
        }
        Ok(Fields {
            members,
            rule,
            at: at.to_owned(),
        })
    }

    pub(crate) fn fault<T>(&self, name: &str, what: &str) -> Found<T> {
        let detail = format!("\"{name}\" of {} {what}", self.at);
        Err(RehearseFault::new(self.rule, detail))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&'j Json> {
        self.members.get(name).filter(|json| **json != Json::Null)
    }

    pub(crate) fn text_if(&self, name: &str) -> Found<Option<&'j str>> {
        match self.get(name) {
            None => Ok(None),
            Some(Json::Text(text)) if !text.is_empty() => Ok(Some(text)),
            Some(_) => self.fault(name, "is no text"),
        }
    }

    pub(crate) fn text(&self, name: &str) -> Found<&'j str> {
        match self.text_if(name)? {
            Some(text) => Ok(text),
            None => self.fault(name, "is missing"),
        }
    }

    pub(crate) fn yes(&self, name: &str) -> Found<bool> {
        match self.get(name) {
            None => Ok(false),
            Some(Json::Bool(yes)) => Ok(*yes),
            Some(_) => self.fault(name, "is neither true nor false"),
        }
    }

    pub(crate) fn number_if(&self, name: &str) -> Found<Option<u64>> {
        match self.get(name) {
            None => Ok(None),
            Some(Json::Number(digits)) => match digits.parse() {
                Ok(number) => Ok(Some(number)),
                Err(_) => self.fault(name, "is no whole number from 0 on"),
            },
            Some(_) => self.fault(name, "is no number"),
        }
    }

    pub(crate) fn number(&self, name: &str) -> Found<u64> {
        match self.number_if(name)? {
            Some(number) => Ok(number),
            None => self.fault(name, "is missing"),
        }
    }

    pub(crate) fn list(&self, name: &str) -> Found<&'j [Json]> {
        match self.get(name) {
            None => Ok(&[]),
            Some(Json::List(items)) => Ok(items),
            Some(_) => self.fault(name, "is no list"),
        }
    }

    pub(crate) fn texts(&self, name: &str) -> Found<Vec<String>> {
        let items = self.list(name)?.iter();
        let texts = items.map(|item| match item {
            Json::Text(text) if !text.is_empty() => Ok(text.clone()),
            _ => self.fault(name, "holds something that is no text"),
        });
        texts.collect()
    }

    pub(crate) fn object(&self, name: &str) -> Found<Vec<(&'j str, &'j Json)>> {
        match self.get(name) {
            None => Ok(Vec::new()),
            Some(Json::Object(members)) => {
                Ok(members.iter().map(|(name, json)| (&**name, json)).collect())
            }
            Some(_) => self.fault(name, "is no object"),
        }
    }

    pub(crate) fn words(&self, name: &str) -> Found<BTreeMap<String, String>> {
        let members = self.object(name)?.into_iter();
        let words = members.map(|(from, to)| match to {
            Json::Text(to) if !to.is_empty() => Ok((from.to_owned(), to.clone())),
            _ => self.fault(name, "holds something that is no text"),
        });
        words.collect()
    }
}

pub(crate) fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(name, json)| (name.to_owned(), json))
            .collect(),
    )
}

pub(crate) fn text(text: impl Into<String>) -> Json {
    Json::Text(text.into())
}

pub(crate) fn number(number: impl ToString) -> Json {
    Json::Number(number.to_string())
}
