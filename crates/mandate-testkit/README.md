# mandate-testkit

What the tests of the other crates share: the files of the repository by their
path from its root, SHA-256, and a small strict reader and canonical writer of
JSON (`json.rs`). It uses no crate of Mandate, so what judges the runtime does
not share the runtime's mistakes. It is a dev-dependency only and is not
released.

`tests/authority.rs` reads the sources of the library crates: none of them may
name the file system, the environment, a process, the network, a clock or a
standard stream. A new crate is checked unless the test names it.
The network is stricter: only `mandate-net` may name `std::net` or depend on the
HTTP and TLS crates, and no other crate is exempted. A new outside dependency of
any other crate fails until the test names it; so does a dependency on
`mandate-net`. A `net` or `socket` feature and a `pub use` in `mandate-net`
always fail.
