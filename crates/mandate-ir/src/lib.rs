//! Reads, canonicalises and hashes Mandate IR exactly as the TypeScript
//! reference compiler does, and holds what the other crates of the Rust
//! compiler share.
//!
//! A program's hash is an identity that approvals and the runtime bind to, so
//! a second implementation must give the same bytes and the same hashes. This
//! crate ports the TypeScript modules those depend on, which remain the
//! specification:
//!
//! - [`parse`] and [`parse_bytes`]: the strict JSON reader,
//!   with its limits ([`limits`]).
//! - [`canonicalize`]: RFC 8785 canonical text.
//! - [`domain_hash`], [`hash_program`] and [`package_hash`].
//! - [`Diagnostic`], [`Location`], [`Repair`], [`ptr`], [`has_errors`] and
//!   [`format_diagnostic`].
//! - [`load_json`] and [`validate_ir`]: reading a program given as JSON IR,
//!   `load(text, "json")` and `validateIr` of the TypeScript reference compiler (the language, the closed schema, the
//!   version gates, the number of definitions), with [`nearest_span`].
//! - [`Schema`]: a JSON Schema validator that gives Ajv's raw errors
//!   ([`SchemaError`]) in Ajv's order, for the subset of draft 2020-12 the
//!   two schemas use; [`ir_schema`] and [`lock_schema`] are
//!   `spec/ir.schema.json` and `spec/lock.schema.json`, embedded when the
//!   crate is built, and [`lock_schema_diagnostics`] is the E0140 that
//!   `validateLock` of the TypeScript reference compiler makes of a refused lock. Its
//!   `pattern`s are matched by hand, with no regular expression engine.
//! - [`validate_lock`]: `validateLock` whole, the schema and the rules after
//!   it (the lock format a field needs, a key under two members, a role's
//!   members, a tier's tariff), with the lock formats ([`LOCK_FORMATS`],
//!   [`lock_at_least`]). It is here and not in `mandate-check` because it needs
//!   nothing but the schema and the lock as a [`Value`].
//! - The closed sets of tags the IR schema defines, as enums ([`Language`],
//!   [`DefKind`], [`ExprOp`], [`StmtOp`], [`PatternKind`], [`TierBy`],
//!   [`TypeForm`], [`VerifierForm`], [`ReadSource`], [`TemplatePart`]), each
//!   with `ALL`, `as_str` and `from_tag`; a test fails when the schema and
//!   the enums differ.
//! - Typed views of a program over its [`Value`] ([`Program`], [`Import`],
//!   [`Definition`]; expressions [`Expr`], [`Arg`], [`OnUnmet`],
//!   [`SwitchCase`], [`ChangesetMember`]; statements [`Stmt`], [`Pattern`],
//!   [`CallSpec`]; types [`TypeExpr`], [`Param`], [`Variant`]; the parts of
//!   definitions [`Skill`], [`Remote`], [`Envelope`], [`OnHandler`],
//!   [`Criterion`], [`Verifier`], [`Read`], [`Tier`], [`TestDef`]; and the
//!   kinds the capability checks read, [`CapabilityDef`], [`ComponentDef`],
//!   [`Command`], [`EnvironmentDef`]; and of 0.6, [`ConnectorDef`], [`Tool`],
//!   a pattern [`PatternDef`] with its [`Slot`]s, and the [`Application`] a
//!   workflow carries with its [`SlotArg`]s). A view is a `Copy` struct that borrows the value and
//!   has one method per member, which converts it (a tag to its enum, a list
//!   to an iterator of views); a member that is missing or of another type
//!   reads as `None` or as nothing, so a view never panics, even on a value
//!   that was not validated. Views of other constructs follow that pattern
//!   when a phase needs them.
//!
//! - [`BUDGET_DIMENSIONS`], [`budget_amount`], [`WorkflowBounds`] and
//!   [`workflow_bounds`]: the functions of the TypeScript reference compiler that
//!   read a budget and a workflow's bounds (its envelope's, when it has one).
//!
//! - [`codes`]: the table of diagnostic codes with their titles and
//!   explanations (`mandate explain`), as constant data. Up to language 0.5 it
//!   is the TypeScript reference compiler's, held to `vectors/codes.json`; the codes added
//!   from 0.6 on are in this table alone.
//!
//! Language 0.6 (spec/library.md) is read by this compiler alone; the
//! TypeScript one stays at 0.5. [`Language::V0_6`] is its tag, and a 0.6
//! document is read by schemas of its own: a program by
//! `spec/ir-0.6.schema.json` ([`ir_schema_0_6`], [`IR_0_6_SCHEMA_TEXT`]), a
//! lock of format `mandate/lock/0.6` ([`LOCK_FORMAT_0_6`]) by
//! `spec/lock-0.6.schema.json` ([`lock_schema_0_6`],
//! [`LOCK_0_6_SCHEMA_TEXT`]), each chosen by the document's own version
//! ([`ir_schema_of`], [`lock_schema_of`]). A document of an earlier version
//! is read by the schema it always had, so nothing it gives changes, except
//! that the list of versions E0103 names has 0.6 in it. Libraries are hashed
//! in a domain of their own ([`HashDomain::Library`], under
//! [`LIBRARY_HASH_VERSION`]).
//!
//! Language 0.7 (spec/attention.md) is read by this compiler alone too:
//! [`Language::V0_7`], a program by `spec/ir-0.7.schema.json`
//! ([`ir_schema_0_7`], [`IR_0_7_SCHEMA_TEXT`]) and a lock of format
//! `mandate/lock/0.7` ([`LOCK_FORMAT_0_7`]) by `spec/lock-0.7.schema.json`
//! ([`lock_schema_0_7`], [`LOCK_0_7_SCHEMA_TEXT`]), chosen as for 0.6. Each
//! is the schema of 0.6 with what 0.7 adds, construct by construct.
//!
//! Language 0.8 (spec/assurance.md) is read by this compiler alone too:
//! [`Language::V0_8`], a program by `spec/ir-0.8.schema.json`
//! ([`ir_schema_0_8`], [`IR_0_8_SCHEMA_TEXT`]), the schema of 0.7 with what
//! 0.8 adds. It has no lock format of its own: a lock chooses its schema by
//! its own `lock` field.
//!
//! And the ECMAScript behaviour the compiler's output depends on, so that no
//! phase reinvents it: objects that keep their members in ECMAScript order
//! ([`Map`], [`JsObject`]); the output value [`JsValue`] with `undefined`, and
//! `JSON.stringify` with and without indentation ([`stringify`],
//! [`stringify_pretty`]); `Number::toString` ([`number_to_string`]); and the
//! string operations that count UTF-16 code units or use ECMAScript white
//! space ([`utf16_len`], [`compare_utf16`], [`sort_utf16`], [`trim`]).
//!
//! Known differences, and a trap for porters:
//!
//! - A Rust string cannot hold a lone surrogate. Where the reader's message
//!   quotes half of a surrogate pair, it holds U+FFFD: the text form of the
//!   diagnostic is what TypeScript's becomes in UTF-8, but in JSON output
//!   TypeScript writes an escape such as `\ud83d` and [`stringify`] writes
//!   U+FFFD. No vector has such an input (`vectors/README.md`, "Where the Rust
//!   compiler is not held to the TypeScript").
//! - In TypeScript `o["__proto__"] = v` on a plain `{}` sets the prototype
//!   and adds no member (on an object made by `Object.create(null)`, as the
//!   JSON reader's are, it adds one); [`JsObject::insert`] and [`Map::insert`]
//!   always add one, so check how the TypeScript object was made. Ajv's
//!   `uniqueItems` meets this: in an array of strings two items
//!   `"__proto__"` are not found to be the same, and [`Schema`] gives that.
//!
//! The crate reads no file, environment variable or clock and starts no
//! process (a test in `mandate-testkit` holds it to that), and it builds for
//! `wasm32-wasip1`. The vectors in the repository's `vectors/` directory are
//! written by the TypeScript implementation and read by this crate's tests.
//!
//! ```
//! let parsed = mandate_ir::parse(r#"{"b": 1, "a": "é"}"#).map_err(|d| d[0].message.clone())?;
//! assert_eq!(mandate_ir::canonicalize(&parsed.value), "{\"a\":\"é\",\"b\":1}");
//!
//! let refused = mandate_ir::parse(r#"{"a": 1, "a": 2}"#).unwrap_err();
//! assert_eq!(refused[0].code, "MDT-E0102");
//! assert_eq!(refused[0].at.path.as_deref(), Some("/a"));
//! # Ok::<(), String>(())
//! ```

#![forbid(unsafe_code)]

pub mod codes;
mod def_parts;
mod defs;
mod diag;
mod expr;
mod hash;
mod jcs;
mod js_value;
pub mod limits;
mod lock;
mod members;
mod number;
mod pattern;
mod program;
mod reader;
mod schema;
mod stmt;
mod tags;
mod text;
mod type_expr;
mod types;
mod validate;
mod value;
mod view;

pub use def_parts::{Criterion, Envelope, OnHandler, Read, Remote, Skill, TestDef, Tier, Verifier};
pub use defs::{
    Application, CapabilityDef, Command, ComponentDef, ConnectorDef, EnvironmentDef, PatternDef,
    Slot, SlotArg, Tool,
};
pub use diag::{
    Diagnostic, Location, PtrToken, Repair, RepairOp, RepairOpKind, Risk, Severity, Span,
    format_diagnostic, has_errors, ptr, ptr_token,
};
pub use expr::{Arg, ChangesetMember, Expr, OnUnmet, SwitchCase};
pub use hash::{
    HashDomain, LIBRARY_HASH_VERSION, ProgramHashes, RUNTIME_HASH_VERSION, domain_hash,
    hash_program, package_hash, sha256_of,
};
pub use jcs::{canonicalize, compare_utf16, write_json_string};
pub use js_value::{JsObject, JsValue, JsonText, stringify, stringify_pretty};
pub use lock::{
    LOCK_FIELDS_0_5, LOCK_FIELDS_0_6, LOCK_FIELDS_0_7, LOCK_FORMAT, LOCK_FORMAT_0_6,
    LOCK_FORMAT_0_7, LOCK_FORMATS, lock_at_least, lock_schema_diagnostics, validate_lock,
};
pub use number::{is_integer, is_safe_integer, number_to_string, write_number};
pub use program::{Definition, Import, Program};
pub use reader::{Parsed, parse, parse_bytes};
pub use schema::{
    IR_0_6_SCHEMA_TEXT, IR_0_7_SCHEMA_TEXT, IR_0_8_SCHEMA_TEXT, IR_SCHEMA_TEXT,
    LOCK_0_6_SCHEMA_TEXT, LOCK_0_7_SCHEMA_TEXT, LOCK_SCHEMA_TEXT, Schema, SchemaError,
    SchemaOptions, ir_schema, ir_schema_0_6, ir_schema_0_7, ir_schema_0_8, ir_schema_errors,
    ir_schema_of, lock_schema, lock_schema_0_6, lock_schema_0_7, lock_schema_errors,
    lock_schema_of,
};
pub use stmt::{CallSpec, Pattern, ReportField, Stmt};
pub use tags::{
    DefKind, ExprOp, Language, PatternKind, ReadSource, StmtOp, TemplatePart, TierBy, TypeForm,
    VerifierForm,
};
pub use text::{
    is_js_whitespace, sort_utf16, trim, trim_end, trim_start, unique_in_order, utf16_len,
};
pub use type_expr::{Param, TypeExpr, Variant};
pub use types::{BUDGET_DIMENSIONS, WorkflowBounds, budget_amount, budget_asks, workflow_bounds};
pub use validate::{Loaded, Spans, load_json, nearest_span, validate_ir};
pub use value::{Int, Map, Value};
