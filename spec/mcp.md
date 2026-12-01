# The compiler as an MCP server

`mandate mcp` serves the compiler to agents over the Model Context Protocol
on stdio. An agent checks
a program, reads what a diagnostic means, and changes the program with
structural patches, through tools, instead of through a shell.

## Tools

| Tool | Input | Result |
|---|---|---|
| `mandate.check` | `source` (`.mdt` text or JSON IR), `kind?`, `modules?`, `lock?` | `ok`, the program and definition hashes, and the diagnostics with their codes, facts and repair patches |
| `mandate.explain` | `code`, e.g. `E0320` | The code, its title and its explanation |
| `mandate.apply_patch` | `source`, `kind?`, `base` (the program hash the patch was written for), `ops` (RFC 6902 `add`, `remove`, `replace`) | The new program and hash, its diagnostics, the governance changes, and `requires_approval` |
| `mandate.caps_of` | `source`, `name` of an agent or workflow | Its authority, and each of its delegations' grants ([`views.md`](views.md)) |
| `mandate.project` | `source`, `view` (`architecture`, `authority`, `cost`, `diff`), `before?`, `lock?` | A human view; `diff` compares `before` with `source` |
| `mandate.spec` | `section?`, e.g. `4` or `7.2` | The core specification, or one numbered section |

A program that imports a module with `use` (a system model, [`system.md`](system.md))
is checked against it. The server is started with the modules every call may
import, `mandate mcp --module <file>…`, and a call may add its own as
`modules`: a list of module sources, each `.mdt` text or JSON IR. `check`,
`apply_patch`, `caps_of` and `project` take it.

The server only computes:

- It reads no file but the core specification and the modules it was
  started with, writes none, and runs nothing.
- It holds no credentials.
- A patch's result is returned, never saved.

A patch against a stale base is refused (`MDT-E0130`). A patch that widens
authority, raises a budget, removes a criterion or adds an irreversible
effect is reported as a governance change with `requires_approval: true`
(§13.2). The server cannot grant that approval. Each change has a kind, a
path and a `detail`, classified as the semantic diff classifies it
([`views.md`](views.md#what-changed-between-two-versions) lists the kinds),
so a patch that only narrows authority needs no approval.

A call a tool cannot serve, such as an unknown code or a program that does
not check, is a tool result with `isError: true`, which the model reads and
acts on. The protocol errors are these: Parse error (`-32700`), Invalid Request
(`-32600`: a request that is not one, a message over the limits), Method not
found (`-32601`), Unknown tool (`-32602`), an
unsupported protocol version (`-32022`, with the supported versions), and
Internal error (`-32603`), which is a failure of the compiler itself during a
request (through the Node command, for example its WebAssembly module
failing) or a value of the request that cannot be read as text. An Internal
error is for that request alone, and the server reads the next line. After a
compiler failure through the Node command, the server is started again with
the same arguments, so it reads its `--module` files again: a file edited
since changes the answers that follow, and a file removed ends the server,
with an error, after the answer to that request.

## Protocol

Messages are newline-delimited JSON-RPC 2.0 on stdin and stdout. The server
is dual-era:

- **Modern (MCP `2026-07-28`).** Every request names its protocol version
  in `_meta["io.modelcontextprotocol/protocolVersion"]`.
  - `server/discover` advertises the supported versions, the `tools`
    capability and the server's identity. The identity is the name
    `mandate-compiler` and the version `0.2.0`, which is the version of the
    server's tool interface, not the product's version; stored recordings
    pin it.
  - Results carry `resultType: "complete"` and
    `_meta["io.modelcontextprotocol/serverInfo"]`. `tools/list` carries
    `ttlMs` and `cacheScope`.
  - A version the server does not speak gets `UnsupportedProtocolVersion`
    (`-32022`), with the supported versions.
- **Legacy (`2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`).** An
  `initialize` request opens a session for the process, served by the
  negotiated revision.

## Message limits

Every message is bounded before it is handled (`LIMIT_BYTES`, `LIMIT_ITEMS`
and `LIMIT_DEPTH` in `crates/mandate-cli/src/mcp/mod.rs`):

| Limit | Value | Refused with |
|---|---|---|
| Bytes in one line, its line break not counted | 1 048 576 (1 MiB) | `data.reason: "E_INPUT_TOO_LARGE"`, `id: null` |
| Elements in any one array | 10 000 | `data.reason: "E_ARRAY_TOO_LONG"`, the request's `id` |
| Nesting depth | 72: the IR's 64, with room for the request around an IR fragment | `data.reason: "E_INPUT_TOO_DEEP"`, the request's `id` |

- Each refusal is an Invalid Request error (`-32600`) whose `data` carries
  the reason and the limit. For a line that is too long, `data` also carries
  the line's length in `bytes`. For the other two, it carries the JSON
  Pointer of the array or value in `path`.
- The byte limit applies while a line is read. A longer line is never held
  in memory: it is read through to its line break and dropped, which is why
  its `id` is unknown.
- After a refusal the server reads the next line.

A 1 000 000-element array cannot fit in 1 MiB, so it is refused for its
size. A program sent as `source` is a JSON string inside the request, so the
largest program one request can carry is a little smaller than the
compiler's own 1 MiB source limit.

## 0.6

*Specified in [`library.md`](library.md); implemented. Everything above
holds as it was.*

- **The server stays this one.** Its tools check 0.6 programs too
  ([`library.md`](library.md#the-bridge)). Its tools, protocol and limits
  do not change.
- **Mandate as an MCP client.** 0.6 also makes the runtime a client of
  other MCP servers, for connectors. That client speaks a narrow part of
  MCP over HTTP and is specified with connectors
  ([`library.md`](library.md#the-mcp-the-runtime-speaks)); it has nothing
  to do with this server.

## 0.7

*Specified in [`attention.md`](attention.md#the-mcp-server);
0.7, implemented. Everything above holds as it is.*

- **One server, one tool list.** `mandate mcp` is the Rust command line's
  server (`crates/mandate-cli/src/mcp/`): a JSON-RPC loop on stdio that reads
  bounded lines, with the limits and the two protocol eras above, and the
  core specification embedded. The native command and the Node command, which
  runs the same Rust code inside the compiler's WebAssembly module, answer
  the same bytes. The tool list of 0.7 is data from one door of the Rust
  compiler, `mcp_tools`; the recorded conversations of `vectors/mcp/` run
  against the server, in memory and through the native executable
  (`crates/mandate-cli/tests/mcp.rs`, `mcp_process.rs`) and through the Node command
  (`bridge/test/mcp-replay.test.ts`). The command serves the list of 0.7 and
  takes no option for another language. For a client of the TypeScript server
  that served 0.1 to 0.6 and was removed in release 1.0, this is the one
  change: `tools/list` shows new tool descriptions and the parameters
  `libraries`, `lock` and `workflow`, and the message for a view that is
  not one also names `card` and `attention`; the other answers of every
  recorded conversation of 0.1 to 0.6 are unchanged. The frozen list, which
  is the door's list for each of `mandate/0.1` to `mandate/0.6`, is held by
  the door (`crates/mandate-check/tests/mcp_tools.rs`); no command serves it.
- **One source for the list, not for the parameters.** Only the list of tools
  and their schemas has one source, the door. Which parameter each tool reads
  is written by hand (`crates/mandate-cli/src/mcp/tools.rs`), so a parameter
  the door gains is listed in the tool's schema but read by no tool until it is
  coded. The guard
  is `crates/mandate-check/tests/mcp_tools.rs`: one test lists every
  difference between the frozen list and the list of 0.7, one named change
  each, and fails on a difference the specification does not name; another
  fails on a tool that speaks of signing, approving, deciding or promoting
  and on a parameter that would carry a key.
- **The tools.** `check` takes `libraries`, and finds the embedded
  `std.patterns` by default; `project` offers the card and the attention
  view, with the `lock`; `caps_of` and `apply_patch` take the `lock` and
  `libraries` as `check` does, so that a patched program is checked as
  `check` would check it; `spec` takes two more values of its `section`,
  `patterns` and `attention`.
- **Still only computing.** No tool signs, approves or promotes. A card
  approval, a decision and a promotion are a person's, made with their own
  key on the command line (`approve-envelope`, `decide`, `promote`), never by
  an agent through this server.
