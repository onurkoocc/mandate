use std::collections::BTreeMap;
use std::path::Path;

use mandate_lang::compile_text;
use mandate_lang::ir::{DefinitionKind, Param, Place, Program, Type, Workflow};
use mandate_lang::lock::{self, Assurance, Library, Package, Pin, Portable, Retest};
use mandate_runtime::{Currency, Date, Dec, Enum, Int, Json, Money, Month, Value};

use crate::home::Home;
use crate::json::word;
use crate::local::Local;
use crate::say::{Fail, problem};

/// The file of a program.
pub(crate) struct Source {
    pub(crate) bytes: Vec<u8>,
}

pub(crate) fn load(path: &Path) -> Result<Source, Fail> {
    let bytes = std::fs::read(path).map_err(|e| Fail::storage(path.display(), &e))?;
    Ok(Source { bytes })
}

impl Source {
    /// The bytes of the program without its portable part.
    pub(crate) fn text(&self) -> Result<&[u8], Fail> {
        match lock::split(&self.bytes) {
            Ok(parts) => Ok(parts.program),
            Err(refusal) if refusal.reason == "trailer" => Err(Fail::named("trailer")),
            Err(refusal) => Err(Fail::new(refusal.reason, refusal.message)),
        }
    }

    pub(crate) fn is_locked(&self) -> bool {
        lock::split(&self.bytes).is_ok_and(|parts| parts.portable.is_some())
    }

    pub(crate) fn program(&self) -> Result<Program, Fail> {
        let text = self.text()?;
        if text.trim_ascii_start().starts_with(b"{") {
            let read = mandate_lang::compile_ir(text);
            return read
                .map(|(program, _)| program)
                .map_err(|p| Fail::problems(&p));
        }
        let read = compile_text(text).map_err(|p| Fail::problems(&p))?;
        Ok(read.0.program)
    }

    /// The program as text, printed when the file is IR.
    pub(crate) fn words(&self) -> Result<String, Fail> {
        let text = self.text()?;
        if text.trim_ascii_start().starts_with(b"{") {
            return Ok(mandate_lang::print(&self.program()?));
        }
        self.program()?;
        Ok(String::from_utf8_lossy(text).into_owned())
    }

    /// The package that the portable part of the file locks.
    pub(crate) fn package(&self) -> Result<Package, Fail> {
        self.program()?;
        if !self.is_locked() {
            return Err(Fail::new(
                "not_locked",
                "This file does not say which readers and writers it was made with. Lock it with: adapter pin <program.mdt>",
            ));
        }
        open(&self.bytes)
    }

    /// The package, locked with what is installed here when the file is not
    /// locked yet.
    pub(crate) fn package_here(&self, home: &Home, local: &Local) -> Result<Package, Fail> {
        if self.is_locked() {
            return self.package();
        }
        let text = self.words()?;
        open(locked(home, local, &text, None)?.as_bytes())
    }
}

fn open(bytes: &[u8]) -> Result<Package, Fail> {
    let loaded = [Library::std_table()];
    let opened = if bytes.trim_ascii_start().starts_with(b"{") {
        lock::open_source(bytes, &loaded)
    } else {
        lock::open_file(bytes, &loaded)
    };
    opened.map_err(|problems| {
        let all: Vec<String> = problems.iter().map(problem).collect();
        Fail::new(
            problems.first().map_or("problems", |one| one.reason),
            all.join("\n"),
        )
    })
}

/// The text of a program with a portable part that pins what is installed.
pub(crate) fn locked(
    home: &Home,
    local: &Local,
    program: &str,
    previous: Option<&Package>,
) -> Result<String, Fail> {
    let (reading, _) = compile_text(program.as_bytes()).map_err(|p| Fail::problems(&p))?;
    let std = Library::std_table();
    let least = Assurance {
        supervised_runs: 1,
        sample_rows: 0,
        retest: Retest::Stop,
    };
    let own = home.settings("")?.assurance;
    let before = previous.map_or(least, |package| package.portable.assurance);
    let mut portable = Portable {
        libraries: BTreeMap::new(),
        adapters: BTreeMap::new(),
        assurance: own.map_or(before, |own| own.strictest(before)),
        lineage: previous.map(|package| package.package_digest.clone()),
        signatures: Vec::new(),
    };
    for name in reading.program.uses.iter().map(|one| &one.from) {
        if *name == std.name {
            let pin = Pin {
                version: std.version.clone(),
                digest: std.digest(),
            };
            portable.libraries.insert(name.clone(), pin);
            continue;
        }
        let manifest = mandate_engine::Adapters::manifest(local, name);
        let found = manifest.and_then(|m| mandate_lang::adapter::Adapter::read(&m).ok());
        let Some(found) = found else {
            return Err(Fail::new(
                "adapter_mismatch",
                format!("There is no {name} on this computer. adapter list shows what there is."),
            ));
        };
        let pin = Pin {
            version: found.version,
            digest: found.digest,
        };
        portable.adapters.insert(name.clone(), pin);
    }
    Ok(lock::join(program, &portable))
}

/// What a program reads and writes, by its names.
pub(crate) struct Spot {
    pub(crate) name: String,
    pub(crate) label: String,
    /// The kind of an input, or `None` for an output, which is a folder.
    pub(crate) input: Option<bool>,
}

pub(crate) fn places(program: &Program) -> Vec<Spot> {
    let one = |(name, one): (&String, &mandate_lang::ir::Definition)| match &one.kind {
        DefinitionKind::Input { place, label, .. } => Some(Spot {
            name: name.clone(),
            label: label.clone(),
            input: Some(matches!(place, Place::Folder)),
        }),
        DefinitionKind::Output { label } => Some(Spot {
            name: name.clone(),
            label: label.clone(),
            input: None,
        }),
        _ => None,
    };
    program.defs.iter().filter_map(one).collect()
}

pub(crate) fn roles(program: &Program) -> BTreeMap<String, String> {
    let role = |(name, one): (&String, &mandate_lang::ir::Definition)| match &one.kind {
        DefinitionKind::Role { label } => Some((name.clone(), label.clone())),
        _ => None,
    };
    program.defs.iter().filter_map(role).collect()
}

pub(crate) fn workflow(program: &Program) -> Option<(&String, &Workflow)> {
    program.defs.iter().find_map(|(name, one)| match &one.kind {
        DefinitionKind::Workflow(flow) => Some((name, flow)),
        _ => None,
    })
}

/// The parameters of a start from the words of a command line.
pub(crate) fn parameters(
    program: &Program,
    given: &BTreeMap<String, String>,
) -> Result<Json, Fail> {
    let params: &[Param] = workflow(program).map_or(&[], |(_, flow)| flow.params.as_slice());
    if let Some(name) = given
        .keys()
        .find(|name| !params.iter().any(|param| param.name == **name))
    {
        return Err(Fail::usage(format!(
            "The workflow has no parameter {name}."
        )));
    }
    let mut out = BTreeMap::new();
    for param in params {
        let kind = mandate_lang::print_type(&param.ty);
        let name = &param.name;
        let Some(text) = given.get(name) else {
            return Err(Fail::usage(format!(
                "The parameter {name}, a {kind}, is missing. Give it with: --set {name}=..."
            )));
        };
        let Some(value) = value(program, &param.ty, text) else {
            return Err(Fail::usage(format!(
                "{text:?} is no {kind} for the parameter {name}. Write a date as 2026-12-31, a month as 2026-12, money as \"750.00 TRY\", yes or no as true or false, an enum as the name of its value, none as an empty text."
            )));
        };
        out.insert(name.clone(), value);
    }
    Ok(Json::Object(out))
}

fn plain(value: &Value) -> Option<Json> {
    Json::read(value.to_canonical().as_bytes()).ok()
}

fn value(program: &Program, ty: &Type, text: &str) -> Option<Json> {
    match ty.name.as_str() {
        "Text" => Some(word(text)),
        "Bool" => text.parse().ok().map(Json::Bool),
        "Int" => plain(&Value::Int(Int::from_outside(text).ok()?)),
        "Dec" => plain(&Value::Dec(Dec::from_outside(text).ok()?)),
        "Date" => plain(&Value::Date(Date::parse(text).ok()?)),
        "Month" => plain(&Value::Month(Month::parse(text).ok()?)),
        "Currency" => plain(&Value::Currency(Currency::parse(text).ok()?)),
        "Money" => plain(&Value::Money(money(text)?)),
        "Option" if text.is_empty() => Some(Json::Null),
        "Option" => {
            let inside = value(program, ty.args.first()?, text)?;
            Some(Json::Object([("$some".to_owned(), inside)].into()))
        }
        name => match &program.defs.get(name)?.kind {
            DefinitionKind::Enum { values } => {
                values.iter().find(|one| one.name == text)?;
                plain(&Value::Enum(Enum::new(name, text).ok()?))
            }
            _ => Json::read(text.as_bytes()).ok(),
        },
    }
}

pub(crate) fn money(text: &str) -> Option<Money> {
    let (amount, code) = text.trim().split_once(' ')?;
    let currency = Currency::parse(code.trim()).ok()?;
    Money::new(Dec::from_outside(amount).ok()?, currency).ok()
}
