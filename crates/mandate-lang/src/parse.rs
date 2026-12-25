use std::collections::{BTreeMap, BTreeSet};
use std::mem::{replace, take};

use mandate_runtime::{Currency, Date, Dec, Fault, Json, Money, Month};

use crate::ir::{
    Arm, At, BinaryOp, Body, Budget, Capability, CapabilityKind, Class, Criterion, Definition,
    DefinitionKind, EnumValue, Expr, ExprKind, Feature, Field, Method, Named, Param, Part, Place,
    Program, RecordItem, Side, Step, StepKind, Type, UnaryOp, Use, Workflow,
};
use crate::lex::{Spot, Token, at, check_characters, lex, skip_space, syntax};
use crate::node::{
    MAX_BYTES, MAX_DEPTH, MAX_INT, Result, depth, fault, too_deep, too_large, unsupported_feature,
};
use crate::read::{
    CLASSES, KEPT_KINDS, MAX_DEFINITIONS, MODEL_CLASSES, MODES, check_definition_name,
    is_argument_only, is_case, literal, sorted_caps, spend, too_many_definitions,
    unknown_capability, wrong_place,
};
use crate::refusal::shown;
use crate::write::{BINARY, capability, to_json};
use crate::{Refusal, library, names};

/// A program that was read from text.
#[derive(Clone, Debug)]
pub struct Reading {
    /// The program.
    pub program: Program,
    /// Names of `use` lists that are never called. The IR leaves them out
    /// (IR-115).
    pub dropped: Vec<Named>,
}

/// Reads a program from the bytes of its text.
///
/// # Errors
///
/// The first rule of the text form, or of the shape of a program, that it
/// breaks.
pub fn read_text(bytes: &[u8]) -> Result<Reading> {
    if bytes.len() > MAX_BYTES {
        return Err(too_large("The text of a program"));
    }
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Err(fault(Fault::ByteOrderMark, At(0)));
    }
    let source =
        std::str::from_utf8(bytes).map_err(|e| fault(Fault::InvalidUtf8, at(e.valid_up_to())))?;
    header(source)?;
    check_characters(source)?;
    let mut parser = Parser::new(lex(source)?);
    let reading = parser.program()?;
    check_document(&reading.program)?;
    Ok(reading)
}

fn header(source: &str) -> Result<()> {
    let start = skip_space(source);
    let offset = at(source.len().saturating_sub(start.len()));
    let rest = start
        .strip_prefix("mandate")
        .and_then(|rest| skip_space(rest).strip_prefix('@'))
        .map(skip_space);
    let end = |c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.');
    let version = rest.and_then(|rest| rest.split(end).next());
    match version {
        Some("1.0") => Ok(()),
        Some(version) => Err(Refusal::new(
            "unsupported_language",
            offset,
            format!("This file is written in language `{}`, but this version reads only `mandate @ 1.0` and converts no other language; write the program again in 1.0, or use release 1.0.0, which reads 0.1 to 0.7.", shown(version)),
        )
        .naming(version)),
        None => Err(Refusal::new(
            "unsupported_language",
            offset,
            "Start the file with the line `mandate @ 1.0`; this version reads no text without it. Release 1.0.0 reads the languages 0.1 to 0.7.",
        )),
    }
}

fn check_document(program: &Program) -> Result<()> {
    let json = to_json(program);
    if json.to_canonical().len() > MAX_BYTES {
        return Err(too_large("The IR of a program"));
    }
    if depth(&json) <= MAX_DEPTH {
        return Ok(());
    }
    let deepest = match &json {
        Json::Object(members) => match members.get("defs") {
            Some(Json::Object(defs)) => defs.iter().max_by_key(|(_, d)| depth(d)),
            _ => None,
        },
        _ => None,
    };
    let deepest = deepest.and_then(|(name, _)| program.defs.get(name));
    Err(too_deep(deepest.map_or(At(0), |d| d.at)))
}

struct Parser<'a> {
    spots: Vec<Spot<'a>>,
    next: usize,
    /// Whether a `{` after a type name starts a record.
    records: bool,
    /// How many expressions and types stand open around this one.
    level: u32,
    /// How many parentheses around an expression stand open.
    open: u32,
    /// The height of what was read since the expression around it began.
    height: u32,
    constants: BTreeSet<&'a str>,
    called: BTreeSet<String>,
}

enum If {
    Stop { cond: Expr, reason: Expr },
    Value(Expr),
}

impl<'a> Parser<'a> {
    fn new(spots: Vec<Spot<'a>>) -> Parser<'a> {
        let mut constants = BTreeSet::new();
        let mut depth = 0_usize;
        for (i, spot) in spots.iter().enumerate() {
            match spot.token {
                Token::Sign("(" | "{" | "[") | Token::Hole => depth = depth.saturating_add(1),
                Token::Sign(")" | "}" | "]") | Token::HoleEnd => depth = depth.saturating_sub(1),
                Token::Word("const") if depth == 0 => {
                    if let Some(Token::Word(name)) =
                        spots.get(i.saturating_add(1)).map(|spot| spot.token)
                    {
                        constants.insert(name);
                    }
                }
                _ => {}
            }
        }
        Parser {
            spots,
            next: 0,
            records: true,
            level: 0,
            open: 0,
            height: 0,
            constants,
            called: BTreeSet::new(),
        }
    }

    fn peek(&self, ahead: usize) -> Token<'a> {
        self.spots
            .get(self.next.saturating_add(ahead))
            .map_or(Token::End, |spot| spot.token)
    }

    fn token(&self) -> Token<'a> {
        self.peek(0)
    }

    fn at(&self) -> At {
        self.spots
            .get(self.next)
            .or(self.spots.last())
            .map_or(At(0), |spot| spot.at)
    }

    fn advance(&mut self) {
        self.next = self.next.saturating_add(1);
    }

    fn is(&self, sign: &str) -> bool {
        matches!(self.token(), Token::Sign(s) | Token::Word(s) if s == sign)
    }

    fn eat(&mut self, sign: &str) -> bool {
        let found = self.is(sign);
        if found {
            self.advance();
        }
        found
    }

    fn need(&mut self, sign: &str) -> Result<()> {
        if self.eat(sign) {
            Ok(())
        } else {
            Err(self.expected(&format!("`{sign}`")))
        }
    }

    fn expected(&self, what: &str) -> Refusal {
        let found = match self.token() {
            Token::Word(s) | Token::Number(s) | Token::Sign(s) => format!("`{}`", shown(s)),
            Token::Text | Token::TemplateStart | Token::Piece => "a text".to_owned(),
            Token::Hole => "`{`".to_owned(),
            Token::HoleEnd => "the `}` of the text".to_owned(),
            Token::TemplateEnd => "the end of the text".to_owned(),
            Token::End => "the end of the file".to_owned(),
        };
        syntax(self.at(), format!("Write {what} here instead of {found}."))
    }

    fn any_word(&mut self, what: &str) -> Result<Named> {
        let Token::Word(word) = self.token() else {
            return Err(self.expected(what));
        };
        let at = self.at();
        self.advance();
        Ok(Named {
            at,
            name: word.to_owned(),
        })
    }

    fn word(&mut self, what: &str) -> Result<Named> {
        match self.token() {
            Token::Word(word) if names::KEYWORDS.contains(&word) => Err(syntax(
                self.at(),
                format!("`{word}` is a word of the language; write {what} here."),
            )
            .naming(word)),
            _ => self.any_word(what),
        }
    }

    fn shaped(named: Named, form: fn(&str) -> bool, expected: &str) -> Result<Named> {
        if form(&named.name) {
            return Ok(named);
        }
        Err(Refusal::new(
            "wrong_shape",
            named.at,
            format!("Write {expected} instead of `{}`.", shown(&named.name)),
        )
        .naming(named.name))
    }

    /// A name that stands where nothing else can, so that a keyword will do.
    fn member(&mut self) -> Result<Named> {
        Self::shaped(self.any_word("a name")?, names::is_name, names::NAME)
    }

    fn name(&mut self) -> Result<Named> {
        Self::shaped(self.word("a name")?, names::is_name, names::NAME)
    }

    fn type_name(&mut self) -> Result<Named> {
        Self::shaped(
            self.word("the name of a type or contract")?,
            names::is_type_name,
            names::TYPE_NAME,
        )
    }

    fn one_of<T: Copy>(&mut self, choices: &[(&str, T)]) -> Result<T> {
        let known: Vec<_> = choices.iter().map(|(name, _)| *name).collect();
        let known = format!("one of {}", known.join(", "));
        let word = self.any_word(&known)?;
        let choice = choices.iter().find(|(name, _)| *name == word.name);
        choice.map(|(_, value)| *value).ok_or_else(|| {
            Refusal::new(
                "wrong_shape",
                word.at,
                format!("Write {known} instead of `{}`.", shown(&word.name)),
            )
            .naming(word.name)
        })
    }

    fn constant(&mut self) -> Result<String> {
        match self.token() {
            Token::Text => {
                let text = self
                    .spots
                    .get_mut(self.next)
                    .map(|s| take(&mut s.text))
                    .unwrap_or_default();
                self.advance();
                Ok(text)
            }
            Token::TemplateStart => Err(syntax(
                self.at(),
                "Write a constant text here, without an expression in it; `\\{` is a plain brace.",
            )),
            _ => Err(self.expected("a text in quotes")),
        }
    }

    fn label(&mut self) -> Result<String> {
        let at = self.at();
        let label = self.constant()?;
        if label.trim().is_empty() {
            return Err(Refusal::new(
                "wrong_shape",
                at,
                "Write a text that is more than white space here.",
            ));
        }
        Ok(label)
    }

    fn list<T>(
        &mut self,
        end: &str,
        mut read: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let mut out = Vec::new();
        while !self.eat(end) {
            out.push(read(self)?);
            if !self.eat(",") {
                if !self.eat(end) {
                    return Err(self.expected(&format!("`,` or `{end}`")));
                }
                break;
            }
        }
        Ok(out)
    }

    fn filled<T>(
        &mut self,
        end: &str,
        what: &str,
        read: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let at = self.at();
        let out = self.list(end, read)?;
        if out.is_empty() {
            return Err(Refusal::new(
                "wrong_shape",
                at,
                format!("Write at least one {what} here."),
            ));
        }
        Ok(out)
    }

    fn within<T>(&mut self, records: bool, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let outer = replace(&mut self.records, records);
        let out = read(self)?;
        self.records = outer;
        Ok(out)
    }

    /// Reads a part that is a level of the document of its own.
    fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.level = self.level.saturating_add(1);
        if self.level > MAX_DEPTH {
            return Err(too_deep(self.at()));
        }
        let outer = replace(&mut self.height, 0);
        let out = read(self)?;
        self.raise()?;
        self.height = self.height.max(outer);
        self.level = self.level.saturating_sub(1);
        Ok(out)
    }

    fn raise(&mut self) -> Result<()> {
        self.height = self.height.saturating_add(1);
        if self.height > MAX_DEPTH {
            return Err(too_deep(self.at()));
        }
        Ok(())
    }

    fn path(&mut self) -> Result<Named> {
        let mut path = self.any_word("a dotted name")?;
        while self.is(".") && matches!(self.peek(1), Token::Word(_)) {
            self.advance();
            path.name.push('.');
            path.name.push_str(&self.any_word("a name")?.name);
        }
        Ok(path)
    }

    fn number(&mut self, what: &str) -> Result<(At, &'a str)> {
        let at = self.at();
        let Token::Number(number) = self.token() else {
            return Err(self.expected(what));
        };
        self.advance();
        Ok((at, number))
    }

    fn program(&mut self) -> Result<Reading> {
        self.need("mandate")?;
        self.need("@")?;
        self.number("1.0")?;
        self.need("module")?;
        let module = Self::shaped(self.path()?, names::is_path, names::PATH)?;
        self.need("@")?;
        let (at, version) = self.number("the version of the module, such as 1.0")?;
        let version = Named {
            at,
            name: version.to_owned(),
        };
        let version = Self::shaped(version, names::is_version, names::VERSION)?;
        let mut uses = BTreeMap::new();
        let mut defs = BTreeMap::new();
        while self.token() != Token::End {
            if self.is("use") {
                self.one_use(&mut uses)?;
                continue;
            }
            let (name, definition) = self.definition()?;
            if defs.contains_key(&name.name) {
                return Err(Refusal::new(
                    "duplicate_name",
                    name.at,
                    format!(
                        "Rename this definition; `{}` is defined already.",
                        shown(&name.name)
                    ),
                )
                .naming(name.name));
            }
            if defs.len() == MAX_DEFINITIONS {
                return Err(too_many_definitions(name.at));
            }
            defs.insert(name.name, definition);
        }
        let (uses, dropped) = self.called_uses(uses);
        Ok(Reading {
            program: Program {
                module: module.name,
                version: version.name,
                features: self.features(&defs),
                uses,
                defs,
            },
            dropped,
        })
    }

    fn one_use(&mut self, uses: &mut BTreeMap<String, (At, BTreeMap<String, At>)>) -> Result<()> {
        let at = self.at();
        self.need("use")?;
        let from = Self::shaped(self.path()?, names::is_path, names::PATH)?;
        self.need(".")?;
        self.need("{")?;
        let listed = self.list("}", Self::member)?;
        let (_, names) = uses
            .entry(from.name)
            .or_insert_with(|| (at, BTreeMap::new()));
        for name in listed {
            if names.insert(name.name.clone(), name.at).is_some() {
                return Err(Refusal::new(
                    "duplicate_name",
                    name.at,
                    format!("Remove `{}`; it is in a `use` already.", shown(&name.name)),
                )
                .naming(name.name));
            }
        }
        Ok(())
    }

    /// A name that its library does not have stays, so that the check of the
    /// program can refuse it.
    fn called_uses(
        &self,
        uses: BTreeMap<String, (At, BTreeMap<String, At>)>,
    ) -> (Vec<Use>, Vec<Named>) {
        let mut dropped = Vec::new();
        let mut out = Vec::new();
        for (from, (at, names)) in uses {
            let names = names.into_iter().map(|(name, at)| Named { at, name });
            let (kept, unused): (Vec<_>, Vec<_>) = names.partition(|n| {
                self.called.contains(&n.name) || library::owner(&n.name) != Some(from.as_str())
            });
            dropped.extend(unused);
            if !kept.is_empty() {
                out.push(Use {
                    at,
                    from,
                    names: kept,
                });
            }
        }
        (out, dropped)
    }

    fn features(&self, defs: &BTreeMap<String, Definition>) -> Vec<Feature> {
        let human = defs.values().any(|d| {
            matches!(&d.kind, DefinitionKind::Contract { accept, .. }
                if accept.iter().any(|c| matches!(c.by, Method::Human { .. })))
        });
        let calls = |name: &str| self.called.contains(name);
        [
            (Feature::Approve, human),
            (Feature::Ask, calls("ask") || calls("ask_each")),
            (Feature::Infer, calls("infer_each")),
        ]
        .into_iter()
        .filter(|(_, used)| *used)
        .map(|(feature, _)| feature)
        .collect()
    }

    fn definition(&mut self) -> Result<(Named, Definition)> {
        let at = self.at();
        let Token::Word(kind) = self.token() else {
            return Err(self.expected("a definition"));
        };
        if let Some((_, feature)) = KEPT_KINDS.iter().find(|(word, _)| *word == kind) {
            return Err(unsupported_feature(feature, at));
        }
        if matches!(kind, "pub" | "export") {
            return Err(unsupported_feature("module_export", at));
        }
        let read: fn(&mut Self) -> Result<DefinitionKind> = match kind {
            "role" => Self::role,
            "input" => Self::input,
            "output" => Self::output,
            "type" => Self::type_definition,
            "const" => Self::const_definition,
            "contract" => Self::contract,
            "fn" => Self::function,
            "workflow" => Self::workflow,
            _ => {
                return Err(self.expected(
                    "a definition (use, role, input, output, type, const, contract, fn or workflow)",
                ));
            }
        };
        self.advance();
        let name = self.word("the name of the definition")?;
        let kind = read(self)?;
        check_definition_name(&name.name, &kind, name.at)?;
        Ok((name, Definition { at, kind }))
    }

    fn role(&mut self) -> Result<DefinitionKind> {
        let label = self.label()?;
        if self.is("escalate") {
            return Err(unsupported_feature("role_escalation", self.at()));
        }
        Ok(DefinitionKind::Role { label })
    }

    fn input(&mut self) -> Result<DefinitionKind> {
        self.need(":")?;
        let place = self.one_of(&crate::read::PLACES)?;
        let label = self.label()?;
        let class = if self.eat("class") {
            self.one_of(&CLASSES)?
        } else {
            Class::Confidential
        };
        Ok(DefinitionKind::Input {
            place,
            label,
            class,
        })
    }

    fn output(&mut self) -> Result<DefinitionKind> {
        self.need(":")?;
        self.one_of(&[("Folder", Place::Folder)])?;
        Ok(DefinitionKind::Output {
            label: self.label()?,
        })
    }

    fn own_label(&mut self, name: &str) -> Result<Option<String>> {
        if !matches!(self.token(), Token::Text | Token::TemplateStart) {
            return Ok(None);
        }
        Ok(Some(self.label()?).filter(|label| label != name))
    }

    fn other_labels(&mut self) -> Result<Vec<String>> {
        let mut labels = Vec::new();
        while self.eat("or") {
            labels.push(self.label()?);
        }
        Ok(labels)
    }

    fn type_definition(&mut self) -> Result<DefinitionKind> {
        self.need("=")?;
        if self.eat("enum") {
            self.need("{")?;
            let values = self.filled("}", "value", |p| {
                let Named { at, name } = p.member()?;
                let label = p.own_label(&name)?;
                Ok(EnumValue { at, name, label })
            })?;
            return Ok(DefinitionKind::Enum { values });
        }
        if !self.eat("{") {
            return Err(self.expected("`{` and the fields of the type, or `enum {`"));
        }
        let fields = self.filled("}", "field", |p| {
            let Named { at, name } = p.member()?;
            p.need(":")?;
            let ty = p.type_of()?;
            let named = matches!(p.token(), Token::Text | Token::TemplateStart);
            let label = p.own_label(&name)?;
            let other_labels = if named { p.other_labels()? } else { Vec::new() };
            let currency_label = if p.eat("currency") {
                Some(p.label()?)
            } else {
                None
            };
            let other_currency_labels = match currency_label {
                Some(_) => p.other_labels()?,
                None => Vec::new(),
            };
            Ok(Field {
                at,
                name,
                ty,
                label,
                other_labels,
                currency_label,
                other_currency_labels,
                condition: if p.eat("where") {
                    Some(p.expr()?)
                } else {
                    None
                },
            })
        })?;
        Ok(DefinitionKind::Record { fields })
    }

    fn const_definition(&mut self) -> Result<DefinitionKind> {
        self.need(":")?;
        let ty = self.type_of()?;
        self.need("=")?;
        Ok(DefinitionKind::Const {
            ty,
            value: self.expr()?,
        })
    }

    fn params(&mut self) -> Result<Vec<Param>> {
        self.need("(")?;
        self.list(")", |p| {
            let Named { at, name } = p.name()?;
            p.need(":")?;
            Ok(Param {
                at,
                name,
                ty: p.type_of()?,
            })
        })
    }

    fn contract(&mut self) -> Result<DefinitionKind> {
        let params = self.params()?;
        self.need("{")?;
        let mut accept = Vec::new();
        while self.is("accept") {
            accept.push(self.criterion()?);
        }
        if !self.is("}") {
            return Err(self.expected("`accept` and a criterion"));
        }
        if accept.is_empty() {
            return Err(Refusal::new(
                "wrong_shape",
                self.at(),
                "Write at least one criterion here.",
            ));
        }
        self.need("}")?;
        Ok(DefinitionKind::Contract { params, accept })
    }

    fn criterion(&mut self) -> Result<Criterion> {
        self.need("accept")?;
        let Named { at, name } = self.member()?;
        let label = self.label()?;
        self.need("by")?;
        if self.is("reread") {
            return Err(unsupported_feature("blind_reread", self.at()));
        }
        let by = if self.eat("static") {
            Method::Static { test: self.expr()? }
        } else if self.is("human") {
            for sign in ["human", ".", "approve", "(", "role", ":"] {
                self.need(sign)?;
            }
            let role = self.name()?;
            self.eat(",");
            self.need(")")?;
            Method::Human { role }
        } else {
            return Err(self.expected("`static` and a test, or `human.approve(role: …)`"));
        };
        Ok(Criterion {
            at,
            name,
            label,
            by,
        })
    }

    fn function(&mut self) -> Result<DefinitionKind> {
        let params = self.params()?;
        self.need("->")?;
        Ok(DefinitionKind::Fn {
            params,
            returns: self.type_of()?,
            body: self.body()?,
        })
    }

    fn workflow(&mut self) -> Result<DefinitionKind> {
        let params = self.params()?;
        self.need("->")?;
        let returns = self.type_of()?;
        if !self.eat("owner") {
            return Err(Refusal::new(
                "missing_field",
                self.at(),
                "Write `owner` and the role that owns this workflow here.",
            )
            .naming("owner"));
        }
        let owner = self.name()?;
        self.need("caps")?;
        self.need("[")?;
        let mut caps = self.list("]", Self::cap)?;
        caps.sort_by_cached_key(|c| capability(c).to_canonical());
        sorted_caps(&caps)?;
        Ok(DefinitionKind::Workflow(Workflow {
            params,
            returns,
            owner,
            caps,
            budget: self.budget()?,
            body: self.body()?,
        }))
    }

    fn cap(&mut self) -> Result<Capability> {
        let Named { at, name } = self.path()?;
        if !matches!(name.as_str(), "fs.read" | "fs.write_new" | "model.infer") {
            return Err(unknown_capability(at, &name));
        }
        self.need("(")?;
        let kind = match name.as_str() {
            "fs.read" => CapabilityKind::Read {
                place: self.name()?.name,
            },
            "fs.write_new" => CapabilityKind::WriteNew {
                place: self.name()?.name,
            },
            _ => {
                self.need("max_class")?;
                self.need(":")?;
                CapabilityKind::Infer {
                    max_class: self.one_of(&MODEL_CLASSES)?,
                }
            }
        };
        self.eat(",");
        self.need(")")?;
        Ok(Capability { at, kind })
    }

    fn budget(&mut self) -> Result<Budget> {
        let at = self.at();
        self.need("budget")?;
        self.need("{")?;
        let mut time_minutes = None;
        let mut budget = Budget {
            at,
            time_minutes: 0,
            tokens: None,
            spend: None,
            asks: None,
        };
        self.list("}", |p| {
            let limit = p.any_word("time, tokens, spend or asks")?;
            p.need(":")?;
            let again = match limit.name.as_str() {
                "time" => time_minutes
                    .replace(p.scaled(
                        "a time such as 30m, 2h or 1d",
                        &[("m", 1), ("h", 60), ("d", 1440)],
                    )?)
                    .is_some(),
                "tokens" => budget
                    .tokens
                    .replace(p.scaled(
                        "a number of tokens such as 5000 or 200k",
                        &[("k", 1000), ("", 1)],
                    )?)
                    .is_some(),
                "asks" => budget
                    .asks
                    .replace(p.scaled("a number of questions such as 20", &[("", 1)])?)
                    .is_some(),
                "spend" => {
                    let (at, number) = p.number("an amount such as 2.00 USD")?;
                    let (amount, currency) = p.money(at, number)?;
                    budget.spend.replace(spend(at, amount, currency)?).is_some()
                }
                "parallel" => return Err(unsupported_feature("parallel", limit.at)),
                other => {
                    let message = format!(
                        "Remove `{}`; a budget has time, tokens, spend and asks.",
                        shown(other)
                    );
                    return Err(syntax(limit.at, message).naming(other));
                }
            };
            if again {
                return Err(Refusal::new(
                    "duplicate_name",
                    limit.at,
                    format!("Write the limit `{}` only once.", limit.name),
                )
                .naming(limit.name));
            }
            Ok(())
        })?;
        budget.time_minutes = time_minutes.ok_or_else(|| {
            Refusal::new(
                "missing_field",
                at,
                "Add a time limit to the budget, such as `time: 30m`.",
            )
            .naming("time_minutes")
        })?;
        Ok(budget)
    }

    fn scaled(&mut self, what: &str, units: &[(&str, i64)]) -> Result<u64> {
        let (at, number) = self.number(what)?;
        let digits = number.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let unit = number.strip_prefix(digits).unwrap_or_default();
        let unit = units.iter().find(|(name, _)| *name == unit);
        let whole = digits.bytes().all(|b| b.is_ascii_digit()) && !digits.starts_with('0');
        let (Some((_, by)), true) = (unit, whole) else {
            return Err(syntax(
                at,
                format!("Write {what} instead of `{}`.", shown(number)),
            ));
        };
        digits
            .parse::<i64>()
            .ok()
            .and_then(|n| n.checked_mul(*by))
            .filter(|n| *n <= MAX_INT)
            .map(i64::unsigned_abs)
            .ok_or_else(|| fault(Fault::NumberRange, at))
    }

    fn type_of(&mut self) -> Result<Type> {
        self.nested(|p| {
            let Named { at, name } = p.type_name()?;
            let mut ty = Type {
                at,
                name,
                currency: None,
                args: Vec::new(),
            };
            if p.eat("<") {
                if let Token::Word(code) = p.token()
                    && Currency::parse(code).is_ok()
                {
                    p.advance();
                    ty.currency = Some(code.to_owned());
                    p.need(">")?;
                } else {
                    ty.args = p.filled(">", "type", Self::type_of)?;
                }
            }
            Ok(ty)
        })
    }

    fn body(&mut self) -> Result<Body> {
        self.need("{")?;
        self.within(true, |p| {
            let mut steps = Vec::new();
            loop {
                if p.is("}") {
                    return Err(p.expected("the result, the last expression of a body,"));
                }
                let at = p.at();
                let value = match p.step()? {
                    Ok(kind) => {
                        steps.push(Step { at, kind });
                        continue;
                    }
                    Err(value) => value,
                };
                if p.eat("}") {
                    return Ok(Body {
                        steps,
                        result: Box::new(value),
                    });
                }
                let kind = match &value.kind {
                    ExprKind::Verify { .. } => StepKind::Verify { value },
                    ExprKind::Call { name, .. } if library::writes(name) => {
                        StepKind::Write { value }
                    }
                    _ => return Err(p.dropped(&value)),
                };
                steps.push(Step { at, kind });
            }
        })
    }

    fn dropped(&self, value: &Expr) -> Refusal {
        let found = match self.token() {
            Token::Word(word) | Token::Sign(word) | Token::Number(word) => {
                format!(", or check what stands before `{}`", shown(word))
            }
            _ => String::new(),
        };
        let refusal = |message| Refusal::new("dropped_value", value.at, message);
        match &value.kind {
            ExprKind::Name(name) if matches!(name.as_str(), "for" | "while" | "loop") => refusal(
                format!("There is no loop; use select, filter or group on the table instead of `{name}`."),
            )
            .naming(name),
            ExprKind::Name(name) if matches!(name.as_str(), "return" | "var" | "const") => refusal(
                format!("There is no `{name}` in a body; name a value with `let`, and write the result last."),
            )
            .naming(name),
            _ => refusal(format!(
                "This value is computed and dropped; name it with `let`, or remove it{found}."
            )),
        }
    }

    /// A step, or an expression that the caller has to place.
    fn step(&mut self) -> Result<std::result::Result<StepKind, Expr>> {
        if self.eat("let") {
            let name = self.name()?.name;
            self.need("=")?;
            let value = self.expr()?;
            return Ok(Ok(StepKind::Let { name, value }));
        }
        if self.eat("ignore") {
            self.need("(")?;
            let value = self.expr()?;
            if !self.eat(",") {
                return Err(self.expected("`,` and the reason"));
            }
            let reason = self.label()?;
            self.eat(",");
            self.need(")")?;
            return Ok(Ok(StepKind::Ignore { value, reason }));
        }
        if !self.is("if") {
            return self.expr().map(Err);
        }
        self.nested(|p| {
            let at = p.at();
            match p.one_if(true)? {
                If::Stop { cond, reason } => Ok(Ok(StepKind::StopIf { cond, reason })),
                If::Value(value) => {
                    let value = p.postfix(value)?;
                    let value = p.binary(1, value)?;
                    Ok(Err(Expr {
                        at,
                        kind: value.kind,
                    }))
                }
            }
        })
    }

    fn one_if(&mut self, step: bool) -> Result<If> {
        let at = self.at();
        self.need("if")?;
        let cond = self.within(false, Self::expr)?;
        let then = self.body()?;
        if self.eat("else") {
            let otherwise = if self.is("if") {
                let result = self.nested(|p| match p.one_if(false)? {
                    If::Value(value) => Ok(value),
                    If::Stop { .. } => Err(p.expected("`else`")),
                })?;
                Body {
                    steps: Vec::new(),
                    result: Box::new(result),
                }
            } else {
                self.body()?
            };
            return Ok(If::Value(Expr {
                at,
                kind: ExprKind::If {
                    cond: Box::new(cond),
                    then,
                    otherwise,
                },
            }));
        }
        if !step {
            return Err(self.expected("`else` and the other value"));
        }
        match (then.steps.is_empty(), then.result.kind) {
            (true, ExprKind::Stop { reason }) => Ok(If::Stop {
                cond,
                reason: *reason,
            }),
            _ => Err(syntax(
                at,
                "Add `else` to this `if`; only `if … { stop \"…\" }` may stand without it.",
            )),
        }
    }

    /// An expression where a value belongs.
    fn expr(&mut self) -> Result<Expr> {
        self.argument().and_then(value)
    }

    fn argument(&mut self) -> Result<Expr> {
        self.nested(Self::whole)
    }

    fn whole(&mut self) -> Result<Expr> {
        if self.is_lambda() {
            return self.lambda();
        }
        let first = self.operand(1)?;
        self.binary(1, first)
    }

    fn is_lambda(&self) -> bool {
        let arrow = |ahead| self.peek(ahead) == Token::Sign("=>");
        if matches!(self.token(), Token::Word(_)) {
            return arrow(1);
        }
        if self.token() != Token::Sign("(") {
            return false;
        }
        let mut ahead: usize = 1;
        while matches!(self.peek(ahead), Token::Word(_) | Token::Sign(",")) {
            ahead = ahead.saturating_add(1);
        }
        self.peek(ahead) == Token::Sign(")") && arrow(ahead.saturating_add(1))
    }

    fn lambda(&mut self) -> Result<Expr> {
        let at = self.at();
        let params = if self.eat("(") {
            self.filled(")", "parameter", Self::name)?
        } else {
            vec![self.name()?]
        };
        self.need("=>")?;
        Ok(Expr {
            at,
            kind: ExprKind::Lambda {
                params,
                body: Box::new(self.expr()?),
            },
        })
    }

    fn operand(&mut self, tightness: u8) -> Result<Expr> {
        let at = self.at();
        let unary = |op, value: Expr| -> Result<Expr> {
            Ok(Expr {
                at,
                kind: ExprKind::Unary {
                    op,
                    value: Box::new(self::value(value)?),
                },
            })
        };
        if tightness <= NOT && self.eat("not") {
            let inner = self.nested(|p| {
                let first = p.operand(NOT)?;
                p.binary(NOT, first)
            })?;
            return unary(UnaryOp::Not, inner);
        }
        if self.eat("-") {
            let inner = self.nested(|p| p.operand(MINUS))?;
            return unary(UnaryOp::Minus, inner);
        }
        let first = self.primary()?;
        self.postfix(first)
    }

    fn binary(&mut self, tightness: u8, first: Expr) -> Result<Expr> {
        let mut left = first;
        let mut compared = false;
        loop {
            let (Token::Sign(sign) | Token::Word(sign)) = self.token() else {
                return Ok(left);
            };
            let Some((_, op)) = BINARY.iter().find(|(name, _)| *name == sign) else {
                return Ok(left);
            };
            let own = precedence(*op);
            if own < tightness {
                return Ok(left);
            }
            if own == COMPARE && replace(&mut compared, true) {
                return Err(syntax(
                    self.at(),
                    "Comparisons do not chain; write `a < b and b < c`.",
                ));
            }
            self.advance();
            let height = replace(&mut self.height, 0);
            let tighter = own.saturating_add(1);
            let right = self.operand(tighter)?;
            let right = self.binary(tighter, right)?;
            self.height = self.height.max(height);
            self.raise()?;
            left = Expr {
                at: left.at,
                kind: ExprKind::Binary {
                    op: *op,
                    left: Box::new(value(left)?),
                    right: Box::new(value(right)?),
                },
            };
        }
    }

    fn postfix(&mut self, first: Expr) -> Result<Expr> {
        let mut e = first;
        while self.eat(".") {
            self.raise()?;
            e = Expr {
                at: e.at,
                kind: ExprKind::Field {
                    of: Box::new(value(e)?),
                    name: self.member()?.name,
                },
            };
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr> {
        let at = self.at();
        let kind = match self.token() {
            Token::Text => ExprKind::Text(self.constant()?),
            Token::TemplateStart => self.template()?,
            Token::Number(number) => {
                self.advance();
                self.literal(at, number)?
            }
            Token::Word(word) => return self.word_expr(at, word),
            Token::Sign("(") => {
                self.advance();
                self.open = self.open.saturating_add(1);
                if self.open > MAX_DEPTH {
                    return Err(too_deep(at));
                }
                let inner = self.within(true, Self::whole)?;
                self.need(")")?;
                self.open = self.open.saturating_sub(1);
                return Ok(inner);
            }
            Token::Sign("[") => {
                self.advance();
                ExprKind::List(self.within(true, |p| p.list("]", Self::expr))?)
            }
            Token::Sign("{") if self.records => {
                self.advance();
                ExprKind::Record {
                    ty: None,
                    fields: self.fields()?,
                }
            }
            Token::Sign("{") => {
                return Err(syntax(
                    at,
                    "Put this record in parentheses; after `if` and `switch` a `{` opens the block.",
                ));
            }
            _ => return Err(self.expected("an expression")),
        };
        Ok(Expr { at, kind })
    }

    fn literal(&mut self, at: At, number: &str) -> Result<ExprKind> {
        if let Token::Word(word) = self.token()
            && Currency::parse(word).is_ok()
        {
            let (amount, currency) = self.money(at, number)?;
            return Ok(ExprKind::Money { amount, currency });
        }
        let text = shortest(at, number)?;
        if number.contains('.') {
            return literal(at, &text, |t| Dec::parse(t).map(|_| ())).map(ExprKind::Dec);
        }
        match text.parse::<i64>() {
            Ok(n) if n <= MAX_INT => Ok(ExprKind::Int(n.unsigned_abs())),
            _ => Err(fault(Fault::NumberRange, at)),
        }
    }

    fn money(&mut self, at: At, number: &str) -> Result<(String, String)> {
        let amount = shortest(at, number)?;
        let code = self.word("a currency code such as TRY")?;
        let currency = literal(code.at, &code.name, |t| Currency::parse(t).map(|_| ()))?;
        let amount = literal(at, &amount, |t| Money::parse(t, &currency).map(|_| ()))?;
        Ok((amount, currency))
    }

    fn template(&mut self) -> Result<ExprKind> {
        self.advance();
        let mut parts = Vec::new();
        loop {
            match self.token() {
                Token::Piece => {
                    let text = self.spots.get_mut(self.next).map(|s| take(&mut s.text));
                    parts.extend(text.map(Part::Text));
                    self.advance();
                }
                Token::Hole => {
                    self.advance();
                    parts.push(Part::Expr(self.within(true, Self::expr)?));
                    if self.token() != Token::HoleEnd {
                        return Err(self.expected("`}`, or `\\{` for a plain brace before it,"));
                    }
                    self.advance();
                }
                _ => {
                    self.advance();
                    return Ok(ExprKind::Template(parts));
                }
            }
        }
    }

    fn fields(&mut self) -> Result<Vec<RecordItem>> {
        self.within(true, |p| {
            p.filled("}", "field", |p| {
                if p.eat("...") {
                    return p.expr().map(RecordItem::Spread);
                }
                let Named { at, name } = p.member()?;
                p.need(":")?;
                Ok(RecordItem::Field {
                    at,
                    name,
                    value: p.expr()?,
                })
            })
        })
    }

    fn word_expr(&mut self, at: At, word: &'a str) -> Result<Expr> {
        let done = |kind| Ok(Expr { at, kind });
        match word {
            "if" => {
                return match self.one_if(false)? {
                    If::Value(value) => Ok(value),
                    If::Stop { .. } => Err(self.expected("`else`")),
                };
            }
            "switch" => return done(self.switch()?),
            "stop" => {
                self.advance();
                let kind = match self.token() {
                    Token::Text => ExprKind::Text(self.constant()?),
                    Token::TemplateStart => self.template()?,
                    _ => return Err(self.expected("the reason of the stop, a text in quotes,")),
                };
                let reason = Box::new(Expr { at, kind });
                return done(ExprKind::Stop { reason });
            }
            "verify" => return done(self.verify()?),
            word if names::KEYWORDS.contains(&word) && !matches!(word, "true" | "false") => {
                return Err(self.expected("an expression"));
            }
            _ => self.advance(),
        }
        let opens = self.is("(");
        let kind = match word {
            "true" => ExprKind::Bool(true),
            "false" => ExprKind::Bool(false),
            "None" => ExprKind::None,
            "Some" => {
                self.need("(")?;
                let inner = self.within(true, Self::expr)?;
                self.need(")")?;
                ExprKind::Some(Box::new(inner))
            }
            "date" if opens => ExprKind::Date(self.quoted(|t| Date::parse(t).map(|_| ()))?),
            "month" if opens => ExprKind::Month(self.quoted(|t| Month::parse(t).map(|_| ()))?),
            _ => {
                if let Some((_, mode)) = MODES.iter().find(|(name, _)| *name == word) {
                    ExprKind::Rounding(*mode)
                } else if names::is_name(word) {
                    if opens {
                        self.call(word)?
                    } else {
                        ExprKind::Name(word.to_owned())
                    }
                } else {
                    self.capital(at, word)?
                }
            }
        };
        done(kind)
    }

    fn quoted(&mut self, check: impl Fn(&str) -> std::result::Result<(), Fault>) -> Result<String> {
        self.need("(")?;
        let at = self.at();
        let text = self.constant()?;
        self.need(")")?;
        literal(at, &text, check)
    }

    fn capital(&mut self, at: At, word: &str) -> Result<ExprKind> {
        if Currency::parse(word).is_ok() {
            return Ok(ExprKind::Currency(word.to_owned()));
        }
        if self.records && self.is("{") {
            let ty = Self::shaped(
                Named {
                    at,
                    name: word.to_owned(),
                },
                names::is_type_name,
                names::TYPE_NAME,
            )?;
            self.advance();
            return Ok(ExprKind::Record {
                ty: Some(ty.name),
                fields: self.fields()?,
            });
        }
        if self.is(".") && !self.constants.contains(word) && names::is_type_name(word) {
            self.advance();
            return Ok(ExprKind::Enum {
                ty: word.to_owned(),
                value: self.member()?.name,
            });
        }
        if self.is("(") {
            return Err(syntax(
                at,
                format!("`{}` cannot be called; a contract stands after `verify … against`, and a record is written `T {{ … }}`.", shown(word)),
            )
            .naming(word));
        }
        let name = Named {
            at,
            name: word.to_owned(),
        };
        Self::shaped(name, names::is_value_name, names::VALUE_NAME).map(|n| ExprKind::Name(n.name))
    }

    fn switch(&mut self) -> Result<ExprKind> {
        self.need("switch")?;
        let on = Box::new(self.within(false, Self::expr)?);
        self.need("{")?;
        let arms = self.within(true, |p| {
            p.filled("}", "case", |p| {
                let case = p.any_word("a case")?;
                if case.name == "_" {
                    return Err(Refusal::new(
                        "wrong_shape",
                        case.at,
                        "There is no arm for the rest; write every value as a case of its own.",
                    )
                    .naming("_"));
                }
                let Named { at, name: case } =
                    Self::shaped(case, is_case, "Some(x), None or the name of an enum value")?;
                let bind = if p.eat("(") {
                    let bind = p.name()?;
                    p.need(")")?;
                    Some(bind)
                } else {
                    None
                };
                p.need("=>")?;
                Ok(Arm {
                    at,
                    case,
                    bind,
                    value: p.expr()?,
                })
            })
        })?;
        Ok(ExprKind::Switch { on, arms })
    }

    fn verify(&mut self) -> Result<ExprKind> {
        self.need("verify")?;
        let value = Box::new(self.expr()?);
        self.need("against")?;
        let against = self.type_name()?.name;
        self.need("(")?;
        let args = self.within(true, |p| p.filled(")", "argument", Self::expr))?;
        Ok(ExprKind::Verify {
            value,
            against,
            args,
        })
    }

    fn call(&mut self, function: &str) -> Result<ExprKind> {
        self.called.insert(function.to_owned());
        self.need("(")?;
        let mut args = Vec::new();
        let mut named = BTreeMap::new();
        self.within(true, |p| {
            p.list(")", |p| {
                if !matches!(p.token(), Token::Word(_)) || p.peek(1) != Token::Sign(":") {
                    if !named.is_empty() {
                        return Err(syntax(
                            p.at(),
                            "Write the arguments without a name before the named ones.",
                        ));
                    }
                    let slot = match (function, args.len()) {
                        ("check", 1) => Slot::Contract,
                        _ => Slot::Value,
                    };
                    args.push(p.slot(slot)?);
                    return Ok(());
                }
                let Named { at, name } = p.member()?;
                p.need(":")?;
                let slot = match (function, name.as_str()) {
                    ("ask" | "ask_each", "answer")
                    | ("read_sheet" | "read_csv" | "infer_each", "as") => Slot::Type,
                    ("match_exact", "accept") => Slot::Contract,
                    ("match_exact", "many") => Slot::Side,
                    _ => Slot::Value,
                };
                let argument = p.slot(slot)?;
                if named.contains_key(&name) {
                    return Err(Refusal::new(
                        "duplicate_name",
                        at,
                        format!("Give the argument `{}` only once.", shown(&name)),
                    )
                    .naming(name));
                }
                named.insert(name, argument);
                Ok(())
            })
        })?;
        Ok(ExprKind::Call {
            name: function.to_owned(),
            args,
            named,
        })
    }

    fn slot(&mut self, slot: Slot) -> Result<Expr> {
        let at = self.at();
        let Token::Word(word) = self.token() else {
            return self.argument();
        };
        let capital =
            names::is_type_name(word) && !matches!(self.peek(1), Token::Sign("." | "{" | "("));
        let kind = match slot {
            Slot::Type if capital => ExprKind::Type(self.type_of()?),
            Slot::Contract if capital => ExprKind::Contract(self.type_name()?.name),
            Slot::Side if word == "left" => {
                self.advance();
                ExprKind::Side(Side::Left)
            }
            _ => return self.argument(),
        };
        Ok(Expr { at, kind })
    }
}

#[derive(Clone, Copy)]
enum Slot {
    Value,
    Type,
    Contract,
    Side,
}

pub(crate) const NOT: u8 = 3;
pub(crate) const COMPARE: u8 = 4;
pub(crate) const MINUS: u8 = 7;

/// How tightly an operator binds, by the grammar of the text form.
pub(crate) fn precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Or => 1,
        BinaryOp::And => 2,
        BinaryOp::Equal
        | BinaryOp::NotEqual
        | BinaryOp::Less
        | BinaryOp::LessOrEqual
        | BinaryOp::Greater
        | BinaryOp::GreaterOrEqual
        | BinaryOp::In => COMPARE,
        BinaryOp::Add | BinaryOp::Subtract => 5,
        BinaryOp::Multiply => 6,
    }
}

fn value(e: Expr) -> Result<Expr> {
    if is_argument_only(&e.kind) {
        return Err(wrong_place(e.at));
    }
    Ok(e)
}

/// The decimal text without zeros at the end of its fraction.
fn shortest(at: At, number: &str) -> Result<String> {
    let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(fraction) || (whole.len() > 1 && whole.starts_with('0')) {
        return Err(syntax(
            at,
            format!(
                "`{}` is no number; write it as 12 or 0.5, with digits only.",
                shown(number)
            ),
        )
        .naming(number));
    }
    Ok(match fraction.trim_end_matches('0') {
        "" => whole.to_owned(),
        fraction => format!("{whole}.{fraction}"),
    })
}
