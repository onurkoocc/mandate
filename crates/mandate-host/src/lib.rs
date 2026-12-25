//! What Mandate 1.0 has outside: the files a run reads and writes, and the
//! adapters it calls. The engine is not known here.
//!
//! [`readers`] works on bytes and opens nothing. The other modules need files
//! and processes and do not exist on WebAssembly.

pub mod readers;
