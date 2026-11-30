//! The second mode of the module: a session, the native command line
//! (`mandate_cli::run`) run inside the module, whose [`Io`] the host
//! answers.
//!
//! The module imports nothing but the seven functions of
//! `wasi_snapshot_preview1` the host serves, and the crates forbid `unsafe`,
//! so the session speaks to the host over the standard streams: it writes a
//! request as a frame on standard output and reads the host's answer as a
//! frame on standard input. A frame is a header line of ASCII, a tag and the
//! length in bytes of each field, separated by one space, then the fields'
//! bytes one after the other:
//!
//! ```text
//! <tag> <length> <length> …\n<field><field>…
//! ```
//!
//! The host starts a session with the frame `mandate-session/1`, whose
//! first field is the legacy MCP session to open again (empty for none,
//! [`mandate_cli::resume_mcp_session`]) and whose other fields are the
//! command's arguments. The requests, and the fields of the answer `ok`:
//!
//! ```text
//! read <path>            ok <bytes>
//! write <path> <bytes>   ok
//! mkdir <path>           ok
//! list <path>            ok (<"d" or "f"> <name>)…
//! input                  ok <bytes>             standard input to its end
//! part <most>            ok <bytes>             at most <most> bytes of it; none at its end
//! out <text>             ok                     standard output
//! now                    ok <seconds>           since 1970-01-01T00:00:00Z, in decimal
//! parent <path>          ok <path>
//! join <dir> <name>      ok <path>
//! usage                  ok <lines>             what ends the usage instead of its last line; empty for none
//! ```
//!
//! A request that fails is answered `err <kind> <message>`, the kind
//! `not_found` or `other`. Standard error is the module's own: what the
//! command writes there goes straight to the host's.
//!
//! Three frames have no answer. While `mandate mcp` handles a request, the
//! session tells the host each door it calls, `door <door> <before> <after>
//! <session>` as it begins and `done` as it ends, and `panic` when the
//! door panics (here a panic ends the instance; the native server catches
//! it): with them the host answers the request itself, as the server answers
//! a door that fails, and starts a session in the failed one's place with
//! the legacy session it had open (`bridge/src/wasm/session.ts`).

use std::io::{BufRead, Read, Write};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use mandate_cli::{DirEntry, DoorCall, Io, IoError, IoErrorKind};

/// The tag of the frame that starts a session, with the space after it: a
/// request of a door begins with `{` and is never taken for it.
pub(crate) const START: &[u8] = b"mandate-session/1 ";

/// Writes the frame `tag` with `fields` on standard output; whether it was.
fn send(tag: &str, fields: &[&[u8]]) -> bool {
    let size = fields.iter().fold(64, |n: usize, f| {
        n.saturating_add(f.len()).saturating_add(12)
    });
    let mut frame = Vec::with_capacity(size);
    frame.extend_from_slice(tag.as_bytes());
    for f in fields {
        frame.push(b' ');
        frame.extend_from_slice(f.len().to_string().as_bytes());
    }
    frame.push(b'\n');
    for f in fields {
        frame.extend_from_slice(f);
    }
    let mut out = crate::host_output();
    out.write_all(&frame).and_then(|()| out.flush()).is_ok()
}

/// Reads one frame from standard input: its tag and its fields; `None`
/// when standard input does not hold one.
fn receive() -> Option<(String, Vec<Vec<u8>>)> {
    let mut input = crate::host_input();
    let mut header = Vec::new();
    input.read_until(b'\n', &mut header).ok()?;
    if header.pop()? != b'\n' {
        return None;
    }
    let text = std::str::from_utf8(&header).ok()?;
    let mut words = text.split(' ');
    let tag = words.next()?.to_owned();
    let mut fields = Vec::new();
    for word in words {
        let mut field = vec![0u8; word.parse::<usize>().ok()?];
        input.read_exact(&mut field).ok()?;
        fields.push(field);
    }
    Some((tag, fields))
}

/// The failure of a host that did not answer as the session speaks.
fn lost() -> IoError {
    IoError::new(
        IoErrorKind::Other,
        "the host did not answer the session's request",
    )
}

/// The [`Io`] the host answers.
struct Hosted;

impl Hosted {
    /// The fields of the host's answer `ok` to the request `tag`, or its
    /// failure.
    fn ask(&self, tag: &str, fields: &[&[u8]]) -> Result<Vec<Vec<u8>>, IoError> {
        if !send(tag, fields) {
            return Err(lost());
        }
        match receive() {
            Some((answer, fields)) if answer == "ok" => Ok(fields),
            Some((answer, fields)) if answer == "err" => {
                let text = |i: usize| {
                    fields
                        .get(i)
                        .map(|f| String::from_utf8_lossy(f).into_owned())
                        .unwrap_or_default()
                };
                let kind = if text(0) == "not_found" {
                    IoErrorKind::NotFound
                } else {
                    IoErrorKind::Other
                };
                Err(IoError::new(kind, text(1)))
            }
            _ => Err(lost()),
        }
    }

    /// The one field of the host's answer to `tag`.
    fn ask_one(&self, tag: &str, fields: &[&[u8]]) -> Result<Vec<u8>, IoError> {
        self.ask(tag, fields)?.into_iter().next().ok_or_else(lost)
    }

    /// The one field of the host's answer to `tag`, as text; empty when the
    /// host gives none.
    fn ask_text(&self, tag: &str, fields: &[&[u8]]) -> String {
        self.ask_one(tag, fields)
            .map(|f| String::from_utf8_lossy(&f).into_owned())
            .unwrap_or_default()
    }
}

impl Io for Hosted {
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, IoError> {
        self.ask_one("read", &[path.as_bytes()])
    }

    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), IoError> {
        self.ask("write", &[path.as_bytes(), bytes]).map(drop)
    }

    fn create_dir_all(&mut self, path: &str) -> Result<(), IoError> {
        self.ask("mkdir", &[path.as_bytes()]).map(drop)
    }

    fn list_dir(&mut self, path: &str) -> Result<Vec<DirEntry>, IoError> {
        let fields = self.ask("list", &[path.as_bytes()])?;
        Ok(fields
            .chunks(2)
            .filter_map(|pair| match pair {
                [kind, name] => Some(DirEntry {
                    name: String::from_utf8_lossy(name).into_owned(),
                    is_dir: kind.as_slice() == b"d",
                }),
                _ => None,
            })
            .collect())
    }

    fn read_input(&mut self) -> Result<Vec<u8>, IoError> {
        self.ask_one("input", &[])
    }

    fn read_input_part(&mut self, buf: &mut [u8]) -> Result<usize, IoError> {
        let part = self.ask_one("part", &[buf.len().to_string().as_bytes()])?;
        let into = buf.get_mut(..part.len()).ok_or_else(lost)?;
        into.copy_from_slice(&part);
        Ok(part.len())
    }

    fn write_out(&mut self, text: &str) {
        // A reader that went away is not the command's failure.
        let _ = self.write_out_part(text);
    }

    fn write_out_part(&mut self, text: &str) -> Result<(), IoError> {
        self.ask("out", &[text.as_bytes()]).map(drop)
    }

    fn write_err(&mut self, text: &str) {
        let mut err = crate::host_errors();
        let _ = err.write_all(text.as_bytes()).and_then(|()| err.flush());
    }

    fn now_unix_seconds(&mut self) -> i64 {
        self.ask_text("now", &[]).parse().unwrap_or(-1)
    }

    fn parent(&self, path: &str) -> String {
        self.ask_text("parent", &[path.as_bytes()])
    }

    fn join(&self, dir: &str, name: &str) -> String {
        self.ask_text("join", &[dir.as_bytes(), name.as_bytes()])
    }

    fn usage_tail(&self) -> Option<String> {
        Some(self.ask_text("usage", &[])).filter(|tail| !tail.is_empty())
    }
}

/// Whether a door told to the host is being called.
static IN_DOOR: AtomicBool = AtomicBool::new(false);

/// The panic hook that tells the host of a door's panic is set once.
static PANIC_HOOK: Once = Once::new();

/// Tells the host each door `mandate mcp` calls while it handles a request,
/// and its end.
fn watch(call: Option<&DoorCall<'_>>) {
    match call {
        Some(c) => {
            // Set the first time a door is called, over the server's own
            // hook, which says nothing for a door's panic.
            PANIC_HOOK.call_once(|| {
                let before = std::panic::take_hook();
                std::panic::set_hook(Box::new(move |info| {
                    if IN_DOOR.load(Ordering::Relaxed) {
                        send("panic", &[]);
                    }
                    before(info);
                }));
            });
            IN_DOOR.store(true, Ordering::Relaxed);
            send(
                "door",
                &[
                    c.door.as_bytes(),
                    c.before.as_bytes(),
                    c.after.as_bytes(),
                    c.session.unwrap_or_default().as_bytes(),
                ],
            );
        }
        None => {
            IN_DOOR.store(false, Ordering::Relaxed);
            send("done", &[]);
        }
    }
}

/// Runs the session the host started: reads its first frame, runs the
/// command, and exits with the command's status (2 when the frame is not
/// one that starts a session).
pub(crate) fn run() -> u8 {
    let Some((tag, fields)) = receive() else {
        return 2;
    };
    if tag.as_bytes() != START.strip_suffix(b" ").unwrap_or(START) {
        return 2;
    }
    let mut fields = fields.into_iter();
    let session = fields
        .next()
        .map(|f| String::from_utf8_lossy(&f).into_owned())
        .filter(|s| !s.is_empty());
    let args: Vec<String> = fields
        .map(|f| String::from_utf8_lossy(&f).into_owned())
        .collect();
    mandate_cli::watch_mcp_doors(watch);
    mandate_cli::resume_mcp_session(session);
    let code = mandate_cli::run(&args, &mut Hosted);
    u8::try_from(code).unwrap_or(1)
}
