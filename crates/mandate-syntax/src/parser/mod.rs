//! The parser of Mandate text: a port of the TypeScript reference compiler (retired at the tag `ts-reference-final`).
//!
//! It lowers straight into IR ([`crate::node`]) and gives each object it
//! builds the span of the tokens it read for it, as the TypeScript one does.
//! The structure is the TypeScript's, function for function, so that the
//! two can be read side by side: [`decl`] holds the declarations, [`expr`]
//! the types, statements, patterns and expressions.
//!
//! The parser recurses once for each level of nesting in the text, and stops
//! at [`JSON_DEPTH`] levels (`nest`). An interpolation is read by a parser of
//! its own whose count starts again at zero, and an interpolation cannot
//! hold a string, so the deepest the recursion goes is twice that. The
//! arguments of a call and the fields of a record literal, which `nest` does
//! not count, have a count of their own here ([`Parser::enter_postfix`]),
//! which the TypeScript does not have. The functions on the path of the
//! recursion keep their frames small (see [`expr`]).
//!
//! A program of language 0.6, which only this parser reads, has two things
//! more (spec/library.md "The 0.6 surface"): `pub` before any kind of
//! definition (`"pub": true`; `pub fn` is read as in every version), and doc
//! lines, the `///` comments the lexer keeps beside the tokens, which become
//! the `doc` of the definition they stand directly before
//! (`Parser::doc_of_definition`) and are `MDT-E0101` anywhere else. A
//! program of 0.1 to 0.5 is read as before: the doc lines are not looked at,
//! and `pub` stands before `fn` alone.
//!
//! Language 0.6 also has patterns (spec/library.md "Patterns"), with words
//! that are contextual: `pattern Name<T…>(slot: kind, …) [(params)] -> T
//! { body }` (`decl::pattern_decl`), in whose body a skill slot is delegated
//! to by its name (`delegate work(it)`, `{ op: "delegate", slot }`) and a
//! map's `max` and `par` may be a const slot's name; and `workflow W =
//! P<A, …>(slot: value, …)` with the workflow's caps and budget
//! (`decl::application`), the workflow's `apply`. The list of reserved words
//! does not change.

mod decl;
mod expr;

use decl::Decl;

use mandate_ir::{
    Diagnostic, JsObject, JsValue, Language, Location,
    limits::{JSON_DEPTH, SOURCE_BYTES},
    sort_utf16, unique_in_order,
};

use crate::lexer::{DocLine, Fail, Lexer, TokKind, Token, token_span};
use crate::node::{Node, O, Obj, obj, sort_canon, too_deep};

/// What a parse step gives: a value, or the diagnostic that stops the
/// reading.
pub(crate) type Res<T> = Result<T, Fail>;

/// `parseMdt(src)`: the program, and what the parser found while it read
/// on; or the one diagnostic that stopped it.
///
/// It refuses an input of more than [`SOURCE_BYTES`] bytes of UTF-8 before
/// reading it, as the JSON reader does; lexes the whole input, so that a
/// lexical error anywhere is the one reported; parses; and refuses an IR
/// nested deeper than [`JSON_DEPTH`] (`tooDeep`).
pub(crate) fn parse_program(src: &str) -> Result<(Node, Vec<Diagnostic>), Fail> {
    let bytes = src.len();
    if bytes > SOURCE_BYTES {
        let facts = JsObject::new()
            .with("limit", SOURCE_BYTES)
            .with("actual", bytes);
        return Err(Box::new(Diagnostic::new(
            "E0105",
            format!("Input exceeds the {SOURCE_BYTES}-byte source limit."),
            Location::default(),
            Some(facts),
        )));
    }
    let units: Vec<u16> = src.encode_utf16().collect();
    let (toks, docs) = Lexer::new(&units, 1, 1).tokenize_with_docs()?;
    let mut p = Parser::new(&toks);
    p.docs = &docs;
    let program = Node::Obj(p.program()?);
    if let Some(deep) = too_deep(&program) {
        return Err(deep);
    }
    Ok((program, p.diagnostics))
}

/// `PREC_AND + 1`: what binds tighter than `and` (a verifier's operand, the
/// target of `escalate`, what follows `pause and`).
const ABOVE_AND: u8 = expr::PREC_AND + 1;

/// The names an object made as `{}` has through `Object.prototype`, which
/// `key in o` finds although the object has no such member.
const OBJECT_PROTOTYPE: [&str; 12] = [
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "__proto__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// `key in o` for an object the TypeScript makes as `{}` (`budget`,
/// `progress`, `spawn`), where a name of `Object.prototype` is found too.
/// The parser refuses such a name as unknown right after asking, so the
/// duplicate it reports for one is never seen; it is kept for fidelity.
/// The maps the TypeScript makes with `Object.create(null)` use
/// [`Obj::has`].
fn in_plain_object(o: &Obj, key: &str) -> bool {
    o.has(key) || OBJECT_PROTOTYPE.contains(&key)
}

/// `Unknown data class '<cls>'; expected one of …` at `t`.
fn unknown_class(cls: &str, t: &Token) -> Fail {
    fail_at(
        format!(
            "Unknown data class '{cls}'; expected one of {}.",
            DATA_CLASSES.join(", ")
        ),
        t,
    )
}

/// `RESERVED`: the words that cannot be a name.
pub const RESERVED: [&str; 34] = [
    "module",
    "use",
    "type",
    "enum",
    "capability",
    "fn",
    "pub",
    "extern",
    "effect",
    "agent",
    "skill",
    "workflow",
    "contract",
    "let",
    "par",
    "delegate",
    "spawn",
    "await",
    "verify",
    "infer",
    "if",
    "else",
    "loop",
    "return",
    "switch",
    "on",
    "with",
    "in",
    "where",
    "and",
    "or",
    "not",
    "true",
    "false",
];

/// `DATA_CLASSES` of the TypeScript reference compiler. A copy until the checks
/// (`mandate-check`) give them; a unit test holds it to the schema's three
/// enums of data classes.
pub(crate) const DATA_CLASSES: [&str; 4] = ["public", "internal", "confidential", "restricted"];

/// `INTERFACE_PROTOCOLS` of the TypeScript reference compiler. A copy; a unit test
/// holds it to the schema's enum of an interface's `protocol`.
pub const INTERFACE_PROTOCOLS: [&str; 5] = ["openapi", "mcp_tools", "oauth", "event", "db_schema"];

fn is_reserved(word: &str) -> bool {
    RESERVED.contains(&word)
}

/// `/^[A-Z]/.test(name)`.
pub(crate) fn starts_upper(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
}

/// The end-of-input token that stands in should a token list be empty
/// (the lexer always ends one with an `eof`).
static EOF: Token = Token {
    kind: TokKind::Eof,
    text: String::new(),
    num: None,
    parts: Vec::new(),
    nl: false,
    line: 1,
    col: 1,
    end_line: 1,
    end_col: 1,
};

/// `isP(text, t)`.
pub(crate) fn is_p(t: &Token, text: &str) -> bool {
    t.kind == TokKind::Punct && t.text == text
}

/// `isW(word, t)`.
pub(crate) fn is_w(t: &Token, word: &str) -> bool {
    t.kind == TokKind::Ident && t.text == word
}

/// `describe(t)`: how a message names the token found.
pub(crate) fn describe(t: &Token) -> String {
    match t.kind {
        TokKind::Eof => "end of input".to_owned(),
        TokKind::String | TokKind::Prompt => "a string".to_owned(),
        _ => format!("'{}'", t.text),
    }
}

/// `fail(message, t)`: `MDT-E0101` at the token.
pub(crate) fn fail_at(message: String, t: &Token) -> Fail {
    Box::new(Diagnostic::new(
        "E0101",
        message,
        Location::span(token_span(t)),
        None,
    ))
}

/// `[...new Set(items)].sort()`, as a list of strings.
pub(crate) fn sorted_set(items: Vec<String>) -> Vec<Node> {
    let mut unique = unique_in_order(items);
    sort_utf16(&mut unique);
    unique.into_iter().map(Node::Str).collect()
}

/// An integer token's number, or a duration's milliseconds, as the IR
/// number it is (the lexer makes only safe integers).
pub(crate) fn num_node(t: &Token) -> Node {
    Node::Int(mandate_ir::Int::saturating(t.num.unwrap_or(0.0) as i64))
}

/// The parser: `new Parser(toks, spans)`.
pub(crate) struct Parser<'a> {
    toks: &'a [Token],
    i: usize,
    /// The version the file declares; a message names the fields that
    /// version has.
    language: Language,
    /// What the parser found while it read on: `MDT-E0103`, `MDT-E0121`,
    /// `MDT-E0120`.
    pub(crate) diagnostics: Vec<Diagnostic>,
    in_test: bool,
    /// How many expressions, types, blocks, patterns and operators the
    /// parser is inside.
    depth: usize,
    /// How many call argument lists and record literals the parser is inside
    /// (Rust only; see [`Parser::enter_postfix`]).
    postfix_depth: usize,
    /// The comments of the text that start with `///`, in its order; read
    /// only in a program of language 0.6 (spec/library.md "Doc lines").
    docs: &'a [DocLine],
    /// The first of [`Parser::docs`] that no definition has taken yet.
    doc_next: usize,
    /// 0.6: the parser is in the body of a pattern, where a skill slot is
    /// delegated to by its name (`delegate work(it)`) and a const slot may
    /// stand for a map's `max` or `par` (spec/library.md "Slots").
    pub(crate) in_pattern: bool,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(toks: &'a [Token]) -> Parser<'a> {
        Parser {
            toks,
            i: 0,
            language: Language::V0_1,
            diagnostics: Vec::new(),
            in_test: false,
            depth: 0,
            postfix_depth: 0,
            docs: &[],
            doc_next: 0,
            in_pattern: false,
        }
    }

    /// Whether the program reads doc lines and `pub` on every definition:
    /// it is of language 0.6 or later.
    pub(crate) fn reads_0_6(&self) -> bool {
        self.language.at_least(Language::V0_6)
    }

    /// Whether the program reads what 0.7 adds (spec/attention.md): it is of
    /// language 0.7 or later. Each construct of 0.7 is read behind it: today
    /// `stage`; `report`, `owner` and `asks` by the slices that add them.
    pub(crate) fn reads_0_7(&self) -> bool {
        self.language.at_least(Language::V0_7)
    }

    /// Whether the program reads what 0.8 adds (spec/assurance.md): it is of
    /// language 0.8 or later. 0.8 adds no construct of its own in the
    /// scaffold; each one is read behind this by the slice that adds it.
    #[allow(dead_code)]
    pub(crate) fn reads_0_8(&self) -> bool {
        self.language.at_least(Language::V0_8)
    }

    /// `MDT-E0101` at the first doc line before the current token that no
    /// definition has taken: a `///` line stands only directly before a
    /// definition (or its `pub`). Nothing in a program that does not read
    /// doc lines.
    fn no_doc_before(&self) -> Res<()> {
        match self.docs.get(self.doc_next) {
            Some(d) if self.reads_0_6() && d.before(self.t()) => Err(misplaced_doc(d)),
            _ => Ok(()),
        }
    }

    /// The doc of the definition that starts at the current token: the doc
    /// lines directly before it, each a line of its own, on consecutive
    /// lines, the last on the line before the token, joined with `\n`; or
    /// none. A doc line before the current token that is not one of them is
    /// `MDT-E0101`: inside the body of the definition before, at the end of
    /// a line, or with a blank line (or a `//` comment) between it and the
    /// definition.
    fn doc_of_definition(&mut self) -> Res<Option<String>> {
        if !self.reads_0_6() {
            return Ok(None);
        }
        let t = self.t();
        let start = self.doc_next;
        let end = start.saturating_add(
            self.docs
                .get(start..)
                .unwrap_or_default()
                .iter()
                .take_while(|d| d.before(t))
                .count(),
        );
        let before = self.docs.get(start..end).unwrap_or_default();
        let mut first = before.len();
        let mut line = t.line.checked_sub(1);
        while let Some(d) = first.checked_sub(1).and_then(|i| before.get(i)) {
            if !d.own_line || Some(d.line) != line {
                break;
            }
            first = first.saturating_sub(1);
            line = d.line.checked_sub(1);
        }
        if let Some(d) = before.get(..first).and_then(<[DocLine]>::first) {
            return Err(misplaced_doc(d));
        }
        self.doc_next = end;
        if before.is_empty() {
            return Ok(None);
        }
        let lines: Vec<&str> = before.iter().map(|d| d.text.as_str()).collect();
        Ok(Some(lines.join("\n")))
    }

    // ── token helpers ──────────────────────────────────────────────────

    fn tok(&self, i: usize) -> &'a Token {
        self.toks.get(i).or(self.toks.last()).unwrap_or(&EOF)
    }

    /// `this.t`.
    pub(crate) fn t(&self) -> &'a Token {
        self.tok(self.i)
    }

    fn at_eof(&self) -> bool {
        self.t().kind == TokKind::Eof
    }

    /// `la(n)`: the token `n` on, or the last one.
    fn la(&self, n: usize) -> &'a Token {
        let last = self.toks.len().saturating_sub(1);
        self.tok(self.i.saturating_add(n).min(last))
    }

    fn bump(&mut self) -> &'a Token {
        let t = self.t();
        if t.kind != TokKind::Eof {
            self.i = self.i.saturating_add(1);
        }
        t
    }

    fn is_p(&self, text: &str) -> bool {
        is_p(self.t(), text)
    }

    fn is_w(&self, word: &str) -> bool {
        is_w(self.t(), word)
    }

    fn eat_p(&mut self, text: &str) -> bool {
        if self.is_p(text) {
            self.bump();
            return true;
        }
        false
    }

    fn eat_w(&mut self, word: &str) -> bool {
        if self.is_w(word) {
            self.bump();
            return true;
        }
        false
    }

    /// `fail(message)`: at the token the parser is at.
    fn fail(&self, message: String) -> Fail {
        fail_at(message, self.t())
    }

    /// `Expected <what> but found <the token>.`
    fn expected(&self, what: &str) -> Fail {
        self.fail(format!("Expected {what} but found {}.", describe(self.t())))
    }

    fn expect_p(&mut self, text: &str) -> Res<&'a Token> {
        if !self.is_p(text) {
            return Err(self.expected(&format!("'{text}'")));
        }
        Ok(self.bump())
    }

    fn expect_w(&mut self, word: &str) -> Res<&'a Token> {
        if !self.is_w(word) {
            return Err(self.expected(&format!("'{word}'")));
        }
        Ok(self.bump())
    }

    fn reserved(&self, what: &str) -> Fail {
        self.fail(format!(
            "'{}' is a reserved keyword and cannot be used as {what}.",
            self.t().text
        ))
    }

    /// `ident(what)`: a name that is not a reserved word.
    fn ident(&mut self, what: &str) -> Res<String> {
        let t = self.t();
        if t.kind != TokKind::Ident {
            return Err(self.expected(what));
        }
        if is_reserved(&t.text) {
            return Err(self.reserved(what));
        }
        self.bump();
        Ok(t.text.clone())
    }

    /// `ident()`: `ident("a name")`.
    fn name(&mut self) -> Res<String> {
        self.ident("a name")
    }

    /// `qname()`: names joined by `.`.
    fn qname(&mut self) -> Res<String> {
        let mut name = self.name()?;
        while self.is_p(".") && self.la(1).kind == TokKind::Ident {
            self.bump();
            name.push('.');
            name.push_str(&self.name()?);
        }
        Ok(name)
    }

    /// `string(what)`: a string literal without interpolation, as its text.
    fn string(&mut self, what: &str) -> Res<String> {
        let t = self.t();
        if t.kind != TokKind::String {
            return Err(self.expected(what));
        }
        self.bump();
        if t.parts
            .iter()
            .any(|p| matches!(p, crate::lexer::RawPart::Src { .. }))
        {
            return Err(fail_at(
                format!("Interpolation is not allowed in {what}."),
                t,
            ));
        }
        let mut out = String::new();
        for p in &t.parts {
            if let crate::lexer::RawPart::Text(text) = p {
                out.push_str(text);
            }
        }
        Ok(out)
    }

    /// The first half of `nest`: one level deeper, or `MDT-E0105` at the
    /// token when the text is nested deeper than the IR may be. The caller
    /// calls [`Parser::leave`] after the step, whatever it gave (`finally`).
    fn enter(&mut self) -> Res<()> {
        if self.depth >= JSON_DEPTH {
            return Err(self.too_deep());
        }
        self.depth = self.depth.saturating_add(1);
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// One level deeper into the arguments of a call or the fields of a
    /// record literal, which the TypeScript reads without `nest`: `f(f(…))`
    /// and `T { a: T { … } }` are refused there only after they are read, by
    /// the depth of their IR, and past some three thousand levels V8's stack
    /// runs out (a `RangeError`, which `parseMdt` throws on). This port
    /// cannot follow it there without running out of stack itself, so it
    /// refuses, as `nest` does, the [`JSON_DEPTH`]th level, counted on from
    /// the enclosing text into an interpolation.
    ///
    /// No input that TypeScript reads is refused here: every such level adds
    /// at least two levels to the IR (`fields`, or `args` and an argument), so
    /// one 64 deep is far deeper than the IR may be. What differs is the
    /// diagnostic: TypeScript gives the `MDT-E0105` of the IR's depth, at its
    /// first value too deep, or a syntax error that comes later in the text.
    fn enter_postfix(&mut self) -> Res<()> {
        if self.postfix_depth >= JSON_DEPTH {
            return Err(self.too_deep());
        }
        self.postfix_depth = self.postfix_depth.saturating_add(1);
        Ok(())
    }

    fn leave_postfix(&mut self) {
        self.postfix_depth = self.postfix_depth.saturating_sub(1);
    }

    fn too_deep(&self) -> Fail {
        let facts = JsObject::new().with("limit", JSON_DEPTH);
        Box::new(Diagnostic::new(
            "E0105",
            format!("Nesting exceeds the depth limit of {JSON_DEPTH}."),
            Location::span(token_span(self.t())),
            Some(facts),
        ))
    }

    /// `at(node, start)`: the span from `start` to the previous token.
    fn at(&self, mut node: O, start: &Token) -> O {
        let end = self.tok(self.i.saturating_sub(1));
        node.span = Some(mandate_ir::Span {
            start_line: start.line,
            start_col: start.col,
            end_line: end.end_line,
            end_col: end.end_col,
        });
        node
    }

    /// `dup(kind, name, t)`: `MDT-E0121`, and the reading goes on.
    fn dup(&mut self, kind: &str, name: &str, t: &Token) {
        let facts = JsObject::new().with("name", name);
        self.diagnostics.push(Diagnostic::new(
            "E0121",
            format!("Duplicate {kind} '{name}'."),
            Location::span(token_span(t)),
            Some(facts),
        ));
    }

    // ── program ────────────────────────────────────────────────────────

    /// `program()`.
    pub(crate) fn program(&mut self) -> Res<O> {
        let start = self.t();
        // `mandate @ 0.2` names the language version; a file without it is 0.1.
        let mut language = Language::V0_1;
        if self.is_w("mandate") && is_p(self.la(1), "@") {
            let lang_tok = self.bump();
            self.bump();
            if self.t().kind != TokKind::Version {
                return Err(self.expected("a language version after 'mandate @'"));
            }
            let v = format!("mandate/{}", self.bump().text);
            // `isLanguageVersion(v)`.
            match Language::from_tag(&v) {
                Some(known) => {
                    self.language = known;
                    language = known;
                }
                None => self.diagnostics.push(unsupported_language(&v, lang_tok)),
            }
        }
        // 0.6: a doc line before the header, `module` or a `use` documents
        // nothing.
        self.no_doc_before()?;
        self.expect_w("module")?;
        let module = self.qname()?;
        self.expect_p("@")?;
        if self.t().kind != TokKind::Version {
            return Err(self.expected("a module version after '@'"));
        }
        let version = self.bump().text.clone();

        let mut uses: Vec<Node> = Vec::new();
        while self.is_w("use") {
            self.no_doc_before()?;
            uses.push(Node::Obj(self.use_decl()?));
        }

        let mut defs = obj();
        let mut tests = obj();
        let mut handlers: Vec<(String, O, &'a Token)> = Vec::new();

        while !self.at_eof() {
            let t = self.t();
            if self.is_w("on") {
                self.no_doc_before()?;
                handlers.push(self.top_level_on()?);
                continue;
            }
            if self.is_w("test") && self.la(1).kind == TokKind::String {
                self.no_doc_before()?;
                self.bump();
                let name_tok = self.t();
                let name = self.string("a test name")?;
                let body = self.test_body()?;
                let test = self.at(body, t);
                if tests.has(&name) {
                    self.dup("test", &name, name_tok);
                }
                tests.set(&name, test);
                continue;
            }
            let doc = self.doc_of_definition()?;
            let (name, def, name_tok) = self.definition()?;
            if defs.has(&name) {
                self.dup("definition", &name, name_tok);
            }
            let mut def = self.at(def, t);
            if let Some(doc) = doc {
                def.set("doc", doc);
            }
            defs.set(&name, def);
        }
        self.no_doc_before()?;

        for (target, handler, tok) in handlers {
            let workflow = defs
                .get_mut(&target)
                .and_then(Node::as_obj_mut)
                .filter(|wf| wf.str("kind") == Some("workflow"));
            match workflow {
                Some(wf) => wf.push("on", handler),
                None => self.diagnostics.push(no_workflow(&target, tok)),
            }
        }

        let mut program = obj()
            .with("language", language.as_str())
            .with("module", module)
            .with("version", version)
            .with("defs", defs);
        if !uses.is_empty() {
            program.set("uses", sort_canon(uses));
        }
        if !tests.is_empty() {
            program.set("tests", tests);
        }
        Ok(self.at(program, start))
    }

    /// A definition at the top of a module: `decl()`, and in a program of
    /// 0.6 a `pub` before any kind (spec/library.md "`pub` and
    /// visibility"), `"pub": true` on the definition. `pub fn` is read by
    /// `decl()` as in every version, so its IR is the same; before 0.6 `pub`
    /// stands before `fn` only (`decl()` refuses it before anything else).
    fn definition(&mut self) -> Res<Decl<'a>> {
        let public = self.reads_0_6() && self.is_w("pub") && !is_w(self.la(1), "fn");
        if !public {
            return self.decl();
        }
        self.bump();
        if self.is_w("pub") {
            return Err(self.expected("a declaration"));
        }
        let (name, mut def, name_tok) = self.decl()?;
        def.set("pub", true);
        Ok((name, def, name_tok))
    }

    fn use_decl(&mut self) -> Res<O> {
        let start = self.bump();
        let module = self.qname()?;
        let mut u = obj().with("module", module);
        if self.is_p(".") && is_p(self.la(1), "{") {
            self.bump();
            self.bump();
            let mut names: Vec<String> = Vec::new();
            while !self.is_p("}") {
                names.push(self.ident("an imported name")?);
                if !self.eat_p(",") {
                    break;
                }
            }
            self.expect_p("}")?;
            u.set("names", sorted_set(names));
        }
        Ok(self.at(u, start))
    }

    fn top_level_on(&mut self) -> Res<(String, O, &'a Token)> {
        let start = self.bump();
        let event = self.ident("an event name")?;
        self.expect_w("in")?;
        let tok = self.t();
        let target = self.ident("a workflow name")?;
        self.expect_p("=>")?;
        let then = self.expr(false)?;
        let handler = self.at(obj().with("event", event).with("then", then), start);
        Ok((target, handler, tok))
    }
}

/// `MDT-E0103` for a language line this compiler does not read.
fn unsupported_language(v: &str, lang_tok: &Token) -> Diagnostic {
    let quoted: Vec<String> = Language::ALL.iter().map(|x| format!("'{x}'")).collect();
    let expected: Vec<JsValue> = Language::ALL
        .iter()
        .map(|x| JsValue::from(x.as_str()))
        .collect();
    let facts = JsObject::new().with("expected", expected).with("found", v);
    Diagnostic::new(
        "E0103",
        format!(
            "Unsupported language version '{v}'; this compiler reads {}.",
            quoted.join(" or ")
        ),
        Location::span(token_span(lang_tok)),
        Some(facts),
    )
}

/// `MDT-E0101` for a doc line that documents no definition.
fn misplaced_doc(d: &DocLine) -> Fail {
    Box::new(Diagnostic::new(
        "E0101",
        "A doc line ('///') stands only on the lines directly before a definition or its 'pub'; write '//' for a comment.".to_owned(),
        Location::span(d.span()),
        None,
    ))
}

/// `MDT-E0120` for a handler whose target is not a workflow.
fn no_workflow(target: &str, tok: &Token) -> Diagnostic {
    let facts = JsObject::new().with("name", target);
    Diagnostic::new(
        "E0120",
        format!("Handler targets '{target}', which is not a workflow in this module."),
        Location::span(token_span(tok)),
        Some(facts),
    )
}

#[cfg(test)]
mod tests {
    use mandate_ir::{IR_SCHEMA_TEXT, Value, parse};

    use super::{DATA_CLASSES, INTERFACE_PROTOCOLS};

    /// The value at a JSON Pointer of `v` (no token here needs unescaping).
    fn get<'v>(v: &'v Value, pointer: &str) -> Option<&'v Value> {
        pointer.split('/').skip(1).try_fold(v, |v, token| match v {
            Value::Array(items) => items.get(token.parse::<usize>().ok()?),
            _ => v.get(token),
        })
    }

    /// The strings of the `enum` at `pointer` under `base`.
    fn enum_at<'v>(base: Option<&'v Value>, pointer: &str) -> Option<Vec<&'v str>> {
        get(base?, pointer)?
            .as_array()?
            .iter()
            .map(Value::as_str)
            .collect()
    }

    /// The branch of `$defs/Def` for definitions of `kind`.
    fn definition<'v>(schema: Option<&'v Value>, kind: &str) -> Option<&'v Value> {
        get(schema?, "/$defs/Def/oneOf")?
            .as_array()?
            .iter()
            .find(|b| get(b, "/properties/kind/const").and_then(Value::as_str) == Some(kind))
    }

    /// The parser's copies of closed sets are the embedded schema's, value for
    /// value and in order, so that a schema that adds one fails here.
    #[test]
    fn the_private_copies_are_the_schemas_enums() {
        let schema = parse(IR_SCHEMA_TEXT).ok().map(|p| p.value);
        let schema = schema.as_ref();
        assert!(schema.is_some(), "the embedded schema reads");
        let classes = Some(DATA_CLASSES.to_vec());
        assert_eq!(
            enum_at(
                schema,
                "/$defs/Envelope/properties/spawn/properties/max_class/enum"
            ),
            classes,
            "an envelope's spawn.max_class"
        );
        assert_eq!(
            enum_at(definition(schema, "type"), "/properties/class/enum"),
            classes,
            "a type's class"
        );
        assert_eq!(
            enum_at(definition(schema, "environment"), "/properties/class/enum"),
            classes,
            "an environment's class"
        );
        assert_eq!(
            enum_at(definition(schema, "interface"), "/properties/protocol/enum"),
            Some(INTERFACE_PROTOCOLS.to_vec()),
            "an interface's protocol"
        );
    }
}
