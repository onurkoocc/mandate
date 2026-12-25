//! A bus with a Secret Service on it that a test makes behave as it likes. It
//! speaks just enough of the D-Bus protocol, in little endian.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const COLLECTION: &str = "/org/freedesktop/secrets/collection/one";
pub const ITEM: &str = "/org/freedesktop/secrets/collection/one/1";
const PROMPT: &str = "/org/freedesktop/secrets/prompt/1";
const OWNER: &str = ":1.1";

pub enum Answer {
    Nothing,
    Values(&'static str, Vec<u8>),
    Error(&'static str),
    /// The window of the store is closed after this time, without a yes.
    Dismissed(Duration),
}

#[derive(Default)]
struct Body(Vec<u8>);

impl Body {
    fn align(&mut self, to: usize) {
        self.0.resize(self.0.len().next_multiple_of(to), 0);
    }

    fn number(&mut self, n: usize) {
        self.align(4);
        let n = u32::try_from(n).expect("a small number");
        self.0.extend(n.to_le_bytes());
    }

    fn text(&mut self, text: &str) {
        self.number(text.len());
        self.0.extend(text.as_bytes());
        self.0.push(0);
    }

    fn signature(&mut self, text: &str) {
        self.0.push(u8::try_from(text.len()).expect("a short one"));
        self.0.extend(text.as_bytes());
        self.0.push(0);
    }

    fn field(&mut self, code: u8, kind: &str) {
        self.align(8);
        self.0.push(code);
        self.signature(kind);
    }
}

pub fn paths(paths: &[&str]) -> Answer {
    let mut inner = Body::default();
    for path in paths {
        inner.text(path);
    }
    let mut body = Body::default();
    body.number(inner.0.len());
    body.0.extend(inner.0);
    Answer::Values("ao", body.0)
}

pub fn path(path: &str) -> Answer {
    let mut body = Body::default();
    body.text(path);
    Answer::Values("o", body.0)
}

pub fn asks() -> Answer {
    path(PROMPT)
}

fn two(signature: &'static str, first: Answer, second: &str) -> Answer {
    let Answer::Values(_, first) = first else {
        return first;
    };
    let mut body = Body(first);
    body.text(second);
    Answer::Values(signature, body.0)
}

pub fn created() -> Answer {
    two("oo", path(ITEM), "/")
}

pub fn unlocking() -> Answer {
    two("aoo", paths(&[]), PROMPT)
}

pub fn yes_or_no(yes: bool) -> Answer {
    let mut body = Body::default();
    body.signature("b");
    body.number(usize::from(yes));
    Answer::Values("v", body.0)
}

/// What an open store with one entry answers.
pub fn open_store(member: &str) -> Answer {
    match member {
        "Hello" | "GetNameOwner" => {
            let mut body = Body::default();
            body.text(OWNER);
            Answer::Values("s", body.0)
        }
        "OpenSession" => {
            let mut body = Body::default();
            body.signature("ay");
            body.number(1);
            body.0.push(2);
            body.text("/org/freedesktop/secrets/session/1");
            Answer::Values("vo", body.0)
        }
        "ReadAlias" => path(COLLECTION),
        "Get" => yes_or_no(false),
        "SearchItems" => paths(&[ITEM]),
        "Delete" => path("/"),
        "AddMatch" | "RemoveMatch" | "SetSecret" => Answer::Values("", Vec::new()),
        _ => Answer::Error("org.freedesktop.DBus.Error.UnknownMethod"),
    }
}

struct Call {
    serial: usize,
    path: String,
    member: String,
}

fn number(bytes: &[u8], at: usize) -> usize {
    let four = bytes[at..at + 4].try_into().expect("four bytes");
    u32::from_le_bytes(four) as usize
}

fn read(from: &mut impl Read) -> std::io::Result<Call> {
    let mut head = [0; 16];
    from.read_exact(&mut head)?;
    assert_eq!(head[0], b'l', "little endian");
    let fields = number(&head, 12);
    let mut rest = vec![0; fields.next_multiple_of(8) + number(&head, 4)];
    from.read_exact(&mut rest)?;
    let (mut path, mut member, mut at) = (String::new(), String::new(), 0);
    while at < fields {
        at = at.next_multiple_of(8);
        let (code, kind) = (rest[at], rest[at + 2]);
        at += 4;
        let length = match kind {
            b'g' => usize::from(rest[at]) + 2,
            b'u' => 4,
            _ => number(&rest, at) + 5,
        };
        let text = || String::from_utf8(rest[at + 4..at + length - 1].to_vec());
        match code {
            1 => path = text().expect("a path"),
            3 => member = text().expect("a member"),
            _ => {}
        }
        at += length;
    }
    Ok(Call {
        serial: number(&head, 8),
        path,
        member,
    })
}

fn send(to: &mut UnixStream, kind: u8, fields: Body, signature: &str, body: &[u8]) {
    let mut fields = fields;
    fields.field(7, "s");
    fields.text(OWNER);
    if !signature.is_empty() {
        fields.field(8, "g");
        fields.signature(signature);
    }
    let mut all = Body(vec![b'l', kind, 1, 1]);
    all.number(body.len());
    all.number(1);
    all.number(fields.0.len());
    all.0.extend(fields.0);
    all.align(8);
    all.0.extend(body);
    let _ = to.write_all(&all.0);
}

fn serve(stream: UnixStream, store: &dyn Fn(&str, &str) -> Answer) -> std::io::Result<()> {
    let mut to = stream.try_clone()?;
    let mut from = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line)? == 0 {
            return Ok(());
        }
        match line.trim_start_matches('\0').trim_end() {
            "BEGIN" => break,
            line if line.starts_with("AUTH") => {
                to.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")?;
            }
            _ => to.write_all(b"ERROR\r\n")?,
        }
    }
    loop {
        let call = read(&mut from)?;
        let mut fields = Body::default();
        fields.field(5, "u");
        fields.number(call.serial);
        match store(&call.member, &call.path) {
            Answer::Nothing => {}
            Answer::Values(signature, body) => send(&mut to, 2, fields, signature, &body),
            Answer::Error(name) => {
                fields.field(4, "s");
                fields.text(name);
                send(&mut to, 3, fields, "", &[]);
            }
            Answer::Dismissed(after) => {
                send(&mut to, 2, fields, "", &[]);
                thread::sleep(after);
                let mut fields = Body::default();
                fields.field(1, "o");
                fields.text(&call.path);
                fields.field(2, "s");
                fields.text("org.freedesktop.Secret.Prompt");
                fields.field(3, "s");
                fields.text("Completed");
                let mut body = Body::default();
                body.number(1);
                body.signature("s");
                body.text("");
                send(&mut to, 4, fields, "bv", &body.0);
            }
        }
    }
}

pub struct Bus(PathBuf);

impl Bus {
    /// A socket that a client can connect to and that says nothing.
    pub fn silent(name: &str) -> (Self, UnixListener) {
        let id = std::process::id();
        let path = std::env::temp_dir().join(format!("mandate-vault-{id}-{name}"));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).expect("a socket");
        (Self(path), listener)
    }

    /// `store` answers each call, by its member and its path.
    pub fn new(name: &str, store: impl Fn(&str, &str) -> Answer + Send + Sync + 'static) -> Self {
        let (bus, listener) = Self::silent(name);
        let store = Arc::new(store);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (stream, store) = (stream.expect("a client"), Arc::clone(&store));
                thread::spawn(move || serve(stream, &*store));
            }
        });
        bus
    }

    pub fn address(&self) -> String {
        format!("unix:path={}", self.0.display())
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
