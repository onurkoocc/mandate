//! Reads Mandate text (`.mdt`) into IR exactly as the TypeScript reference
//! compiler does: the same IR, members in the same order, the same table of
//! spans, the same diagnostics. It is made of:
//!
//! - the lexer;
//! - the parser, which lowers straight into IR and records a span for every
//!   object it builds;
//! - the source map, which turns those spans into a table of JSON Pointers
//!   ([`SourceMap`]).
//!
//! [`parse_mdt`] is `parseMdt` followed by `sourceMap` and the plain-JSON
//! copy that `load` of the TypeScript reference compiler made: what `load(text, "mdt")`
//! gives before the schema validation. [`load`] is the front door for both
//! forms of a program: for text, [`parse_mdt`], then the validation of
//! [`ParseResult::program`] against the schema
//! ([`mandate_ir::validate_ir`]), whose diagnostics come after
//! [`ParseResult::diagnostics`]; for JSON, [`mandate_ir::load_json`].
//!
//! [`print_program`] is the other direction, `printProgram` of
//! the TypeScript reference compiler, which is what `mandate fmt` prints: IR
//! as text, definitions grouped by kind and sorted by name, two-space
//! indents, no comments (they are not part of the IR). It gives the TypeScript
//! printer's text byte for byte, odd results included: the text of a
//! comparison in parentheses on the left of a comparison reads back as another
//! program, as it does in TypeScript (four vectors record this). It is `Err`
//! where the TypeScript throws, with its message, and takes a program that
//! was loaded (at most 64 levels deep).
//!
//! It also reads the header `mandate @ 0.6` (spec/library.md), which only
//! the Rust compiler reads: a 0.6 program reads as the same program of 0.5
//! does, with its `language`; the reserved words do not change, and a
//! program under an older header reads exactly as before. The only text that
//! differs for an older program is the list of versions an unknown one's
//! E0103 names, which has 0.6 in it. The header `mandate @ 0.7`
//! (spec/attention.md) is read the same way, and the list has 0.7 too; a
//! 0.7 program reads as the same program of 0.6 but for what 0.7 adds,
//! read behind its header alone: so far `stage <name> "<title>"` at the
//! start of a statement (the word `stage` and, on its line, a name and a
//! string; anywhere else `stage` is an ordinary name), printed on a line of
//! its own after a blank line unless it starts its block. The header
//! `mandate @ 0.8` (spec/assurance.md) is read the same way, with 0.8 in the
//! list, and a 0.8 program reads as the same program of 0.7.
//!
//! What another implementation has to copy, and the vectors that hold this crate to it, are
//! described in `vectors/README.md` ("Reading Mandate text"). In short:
//!
//! - Positions count UTF-16 code units from 1; only a line feed breaks a
//!   line. A message that quotes a character quotes one code unit; for half
//!   of a surrogate pair, where the TypeScript message holds a lone
//!   surrogate, it holds U+FFFD.
//! - The IR is built in the order the TypeScript assigns members, which is
//!   not always source order, and its objects list array-index names first,
//!   as a JavaScript object does (only `tests` has such names).
//! - The reading stops at the first error it cannot read past; the
//!   diagnostics it had gathered (`MDT-E0103`, `MDT-E0121`, `MDT-E0120`) are
//!   lost with it, as they are in TypeScript.
//! - The input is at most 1 MiB of UTF-8; text nested more than 64 deep is
//!   refused while it is read, before the parser's stack can run out, and an
//!   IR nested more than 64 deep after it is read.
//!
//! One difference from TypeScript, where it cannot be followed: it reads
//! the arguments of a call and the fields of a record literal without
//! counting their nesting, until V8's stack runs out (some 3,000 levels).
//! This crate refuses the 65th level of those, with the `MDT-E0105` the
//! other nesting gets. TypeScript refuses every such input too, since its IR
//! is far deeper than 64, but with another diagnostic (the IR's depth, or a
//! syntax error later in the text) or by throwing `RangeError`.
//!
//! The crate reads no file, environment variable or clock: it takes text and
//! gives values. It builds for `wasm32-wasip1`.
//!
//! ```
//! let read = mandate_syntax::parse_mdt("module m @ 0.1\nlet x = 1 + 2\n");
//! let program = read.program.expect("a program");
//! assert_eq!(
//!     mandate_ir::canonicalize(program.get("defs").expect("defs")),
//!     r#"{"x":{"kind":"const","value":{"bop":"+","left":{"op":"int","value":1},"op":"binary","right":{"op":"int","value":2}}}}"#
//! );
//! let span = read.spans.get("/defs/x/value").expect("a span");
//! assert_eq!((span.start_line, span.start_col, span.end_line, span.end_col), (2, 9, 2, 14));
//! assert!(read.diagnostics.is_empty());
//!
//! let refused = mandate_syntax::parse_mdt("module m @ 0.1\nlet = 1\n");
//! assert!(refused.program.is_none());
//! assert_eq!(refused.diagnostics[0].message, "Expected a name but found '='.");
//! ```

#![forbid(unsafe_code)]

mod lexer;
mod load;
mod node;
mod parser;
mod printer;
mod sourcemap;

use mandate_ir::{Diagnostic, Value};

pub use load::{SourceKind, kind_of, load};
pub use parser::{INTERFACE_PROTOCOLS, RESERVED};
pub use printer::print_program;
pub use sourcemap::SourceMap;

/// What [`parse_mdt`] gives: `ParseResult`, with its span
/// table already turned into a [`SourceMap`].
#[derive(Clone, Debug, PartialEq)]
pub struct ParseResult {
    /// The program's IR, when the text was read: the plain-JSON copy `load`
    /// makes, members in the order the parser assigned them. `None` when the
    /// reading stopped at an error, or the IR is nested too deep.
    pub program: Option<Value>,
    /// JSON Pointer into [`ParseResult::program`] → the span of text it came
    /// from, for every object the parser marked; empty when there is no
    /// program, as `load` gives it.
    pub spans: SourceMap,
    /// With a program: what the parser found while it read on, in order
    /// (`MDT-E0103` and `MDT-E0121` as found, then `MDT-E0120` for each
    /// handler without its workflow). Without one: the one diagnostic that
    /// stopped the reading.
    pub diagnostics: Vec<Diagnostic>,
}

/// Reads Mandate text: `parseMdt(src)`, then `sourceMap(program, spans)`,
/// as `load(text, "mdt")` does before the schema validation.
#[must_use]
pub fn parse_mdt(src: &str) -> ParseResult {
    match parser::parse_program(src) {
        Ok((program, diagnostics)) => {
            let (program, spans) = node::finish(program);
            ParseResult {
                program: Some(program),
                spans,
                diagnostics,
            }
        }
        Err(stop) => ParseResult {
            program: None,
            spans: SourceMap::new(),
            diagnostics: vec![*stop],
        },
    }
}
