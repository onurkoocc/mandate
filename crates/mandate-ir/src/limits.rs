//! The reference-profile resource limits (Doc 4 §3.4), the same in every
//! language version from 0.1 to 0.5: `LIMITS` in the TypeScript reference compiler (retired at the tag `ts-reference-final`),
//! and the bound of the gate check, which language 0.8 adds.
//! They bound what the checker accepts; they are not scale claims.

/// The largest input the reader accepts, in bytes of UTF-8 (1 MiB). Over it
/// is E0105.
pub const SOURCE_BYTES: usize = 1024 * 1024;

/// The deepest nesting the reader accepts. The top-level value is at depth 1
/// and each array element or object member one deeper, scalars included: a
/// number inside 64 nested arrays is at depth 65, which is E0105.
pub const JSON_DEPTH: usize = 64;

/// The most top-level definitions one program may have; more is E0105.
pub const DEFINITIONS: usize = 64;

/// The most nodes the static checks expand a program to (0.1 step 2).
pub const EXPANDED_NODES: usize = 1000;

/// The most steps the gate check of language 0.8 (`MDT-E0240`,
/// spec/assurance.md "The bound") takes over one workflow: each node of the
/// workflow's gate graph the walk reaches, whether it adds the node to the
/// graph or only reads past it (a constant's value, a skill's body, a
/// handler other than the budget handler), each function or skill body it
/// unfolds, and each visit of a node as the graph is read. A workflow whose
/// check passes it is E0105. It is a count, not a time, so a program gets the
/// same answer on every machine.
pub const GATE_NODES: usize = 200_000;
