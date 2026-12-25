//! The authoring tools for a model, as an MCP server over standard input and
//! output. A model writes, checks, saves and tests a program here and starts
//! one that a person has approved. No tool approves, answers, binds, makes a
//! key or reads a secret.

mod given;
mod lines;
mod save;
#[cfg(test)]
mod tests;
mod tools;

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use mandate_runtime::{Fault, Json};

use lines::Line;

/// The page a model needs to write a program.
pub const PAGE: &str = include_str!("../../../../docs/authoring-1.0.md");

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const META: &str = "io.modelcontextprotocol/";
const KEPT_MS: &str = "3600000";
const INSTRUCTIONS: &str = "Mandate runs office programs that a person has approved. Call spec before you write a program, check until it has no problems, save, then test with sample files. No tool here approves, answers a question, binds folders, makes a key or reads a secret: a person does that in their own terminal. Start works only for a program that is already approved.";

/// Why something was not done: the name of the reason, and one plain sentence
/// that says what to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The name.
    pub reason: String,
    /// The sentence.
    pub message: String,
}

impl Refused {
    /// A refusal.
    #[must_use]
    pub fn new(reason: &str, message: impl Into<String>) -> Refused {
        Refused {
            reason: reason.to_owned(),
            message: message.into(),
        }
    }
}

/// One run in the mode `test`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Test {
    /// The program, a file in the folder of the server.
    pub file: PathBuf,
    /// The sample file or folder for each input that was given.
    pub samples: BTreeMap<String, PathBuf>,
    /// The parameters of the workflow, an object.
    pub parameters: Json,
    /// The file with the recorded answers.
    pub answers: Option<PathBuf>,
}

/// One run of a program that a person has approved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// The program, a file in the folder of the server.
    pub file: PathBuf,
    /// `supervised` or `live`.
    pub mode: String,
    /// The parameters of the workflow, an object.
    pub parameters: Json,
}

/// What the server needs of the computer. It has no way to approve, decline,
/// answer, bind, make a key or read a secret, and what it gives back holds no
/// data of a run: a model may read it.
pub trait Desk {
    /// The whole text of a new file: `program` and its portable part. The
    /// `previous` file is the version before it.
    ///
    /// # Errors
    ///
    /// Why the program cannot be locked.
    fn lock(&mut self, program: &str, previous: Option<&Path>) -> Result<String, Refused>;

    /// Runs a program in the mode `test`.
    ///
    /// # Errors
    ///
    /// Why it does not start.
    fn test(&mut self, test: &Test) -> Result<Json, Refused>;

    /// Starts a program that is already approved. Its folders and files are
    /// those that a person has bound.
    ///
    /// # Errors
    ///
    /// Why it does not start.
    fn start(&mut self, start: &Start) -> Result<Json, Refused>;

    /// One run: an object with `run`, `state` and what may help, such as how
    /// many questions wait and what a person has to do.
    ///
    /// # Errors
    ///
    /// `unknown_run`, or why it cannot be read.
    fn status(&mut self, run: &str) -> Result<Json, Refused>;

    /// All runs, the oldest first: a list of such objects.
    ///
    /// # Errors
    ///
    /// Why they cannot be read.
    fn runs(&mut self) -> Result<Json, Refused>;
}

struct Failure {
    code: i32,
    message: String,
    data: Option<Json>,
}

/// One server for one client.
pub struct Server<'a> {
    desk: &'a mut dyn Desk,
    folder: PathBuf,
    legacy: bool,
}

impl<'a> Server<'a> {
    /// A server that reads and saves programs in `folder` and nowhere else.
    ///
    /// # Errors
    ///
    /// When there is no such folder.
    pub fn new(desk: &'a mut dyn Desk, folder: &Path) -> io::Result<Server<'a>> {
        let folder = folder.canonicalize()?;
        if !folder.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Server {
            desk,
            folder,
            legacy: false,
        })
    }

    /// Answers one message in a line until the input ends.
    ///
    /// # Errors
    ///
    /// When the input cannot be read or an answer cannot be written.
    pub fn serve(&mut self, input: &mut dyn BufRead, output: &mut dyn Write) -> io::Result<()> {
        while let Some(line) = lines::next(input, lines::MOST)? {
            if let Some(answer) = self.answer(line) {
                writeln!(output, "{}", answer.to_canonical())?;
                output.flush()?;
            }
        }
        Ok(())
    }

    fn answer(&mut self, line: Line) -> Option<Json> {
        let bytes = match line {
            Line::Bytes(bytes) => bytes,
            Line::TooLong(size) => {
                let message = format!(
                    "This message has {size} bytes; the most is {}.",
                    lines::MOST
                );
                return Some(failed(&Json::Null, invalid(message)));
            }
        };
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        let message = match read(&bytes) {
            Ok(message) => message,
            Err(fault) => {
                let failure = Failure {
                    code: -32700,
                    message: format!("This line is not one JSON value ({}).", fault.name()),
                    data: None,
                };
                return Some(failed(&Json::Null, failure));
            }
        };
        let is_id = |id: &&Json| matches!(id, Json::Text(_) | Json::Number(_));
        let id = member(&message, "id");
        let shown = id.filter(is_id).unwrap_or(&Json::Null);
        let method = text(&message, "method");
        let is_request = matches!(message, Json::Object(_))
            && text(&message, "jsonrpc") == Some("2.0")
            && (id.is_none() || id.is_some_and(|id| is_id(&id)));
        let Some(method) = method.filter(|_| is_request) else {
            let message = "This is no request of JSON-RPC 2.0.".to_owned();
            return Some(failed(shown, invalid(message)));
        };
        id?;
        Some(match self.handle(method, member(&message, "params")) {
            Ok(result) => object([
                ("id", shown.clone()),
                ("jsonrpc", word("2.0")),
                ("result", Json::Object(result)),
            ]),
            Err(failure) => failed(shown, failure),
        })
    }

    fn handle(
        &mut self,
        method: &str,
        params: Option<&Json>,
    ) -> Result<BTreeMap<String, Json>, Failure> {
        let params = params.unwrap_or(&Json::Null);
        if method == "initialize" {
            let asked = text(params, "protocolVersion").unwrap_or_default();
            let version = LEGACY.iter().find(|one| **one == asked);
            self.legacy = true;
            return Ok(members([
                ("protocolVersion", word(version.unwrap_or(&LEGACY[0]))),
                (
                    "capabilities",
                    object([("tools", object([("listChanged", Json::Bool(false))]))]),
                ),
                ("serverInfo", server_info()),
                ("instructions", word(INSTRUCTIONS)),
            ]));
        }
        let named =
            member(params, "_meta").and_then(|m| text(m, &format!("{META}protocolVersion")));
        let is_modern = match named {
            Some(MODERN) => true,
            Some(other) => return Err(unsupported(word(other))),
            None if self.legacy => false,
            None if method == "server/discover" => true,
            None => return Err(unsupported(Json::Null)),
        };
        let mut result = match method {
            "server/discover" => members([
                ("supportedVersions", versions()),
                (
                    "capabilities",
                    object([("tools", Json::Object(BTreeMap::new()))]),
                ),
                ("instructions", word(INSTRUCTIONS)),
            ]),
            "ping" => BTreeMap::new(),
            "tools/list" => members([("tools", tools::list())]),
            "tools/call" => {
                let name = text(params, "name").unwrap_or_default();
                let nothing = Json::Object(BTreeMap::new());
                let arguments = member(params, "arguments").unwrap_or(&nothing);
                self.call(name, arguments)?
            }
            _ => {
                return Err(Failure {
                    code: -32601,
                    message: format!("Method not found: {method}"),
                    data: None,
                });
            }
        };
        if is_modern {
            if matches!(method, "server/discover" | "tools/list") {
                result.insert("ttlMs".to_owned(), Json::Number(KEPT_MS.to_owned()));
                result.insert("cacheScope".to_owned(), word("public"));
            }
            result.insert("resultType".to_owned(), word("complete"));
            let own = BTreeMap::from([(format!("{META}serverInfo"), server_info())]);
            result.insert("_meta".to_owned(), Json::Object(own));
        }
        Ok(result)
    }

    fn call(&mut self, name: &str, arguments: &Json) -> Result<BTreeMap<String, Json>, Failure> {
        let Some(tool) = tools::find(name) else {
            return Err(Failure {
                code: -32602,
                message: tools::unknown(name),
                data: None,
            });
        };
        let done = tools::fits(tool, arguments).and_then(|()| {
            if tool.name == "spec" {
                return Ok(None);
            }
            self.run(tool.name, arguments).map(Some)
        });
        let (told, structured, is_error) = match done {
            Ok(None) => (PAGE.to_owned(), None, false),
            Ok(Some(result)) => (result.to_canonical(), Some(result), false),
            Err(refused) => {
                let data = object([
                    ("message", word(&refused.message)),
                    ("reason", word(&refused.reason)),
                ]);
                let told = format!("{} ({})", refused.message, refused.reason);
                (told, Some(data), true)
            }
        };
        let content = object([("text", Json::Text(told)), ("type", word("text"))]);
        let mut result = members([
            ("content", Json::List(vec![content])),
            ("isError", Json::Bool(is_error)),
        ]);
        if let Some(structured) = structured {
            result.insert("structuredContent".to_owned(), structured);
        }
        Ok(result)
    }
}

fn read(bytes: &[u8]) -> Result<Json, Fault> {
    match Json::read_outside(bytes) {
        Err(Fault::ReservedName) => Json::read(bytes),
        other => other,
    }
}

fn invalid(message: String) -> Failure {
    Failure {
        code: -32600,
        message,
        data: None,
    }
}

fn unsupported(requested: Json) -> Failure {
    Failure {
        code: -32022,
        message: "Unsupported protocol version".to_owned(),
        data: Some(object([
            ("requested", requested),
            ("supported", versions()),
        ])),
    }
}

fn failed(id: &Json, failure: Failure) -> Json {
    let mut error = members([
        ("code", Json::Number(failure.code.to_string())),
        ("message", Json::Text(failure.message)),
    ]);
    if let Some(data) = failure.data {
        error.insert("data".to_owned(), data);
    }
    object([
        ("error", Json::Object(error)),
        ("id", id.clone()),
        ("jsonrpc", word("2.0")),
    ])
}

fn versions() -> Json {
    let all = std::iter::once(&MODERN).chain(LEGACY.iter());
    Json::List(all.map(|one| word(one)).collect())
}

fn server_info() -> Json {
    object([
        ("name", word("mandate")),
        ("version", word(env!("CARGO_PKG_VERSION"))),
    ])
}

fn word(text: &str) -> Json {
    Json::Text(text.to_owned())
}

fn members<const N: usize>(all: [(&str, Json); N]) -> BTreeMap<String, Json> {
    all.map(|(name, value)| (name.to_owned(), value)).into()
}

fn object<const N: usize>(all: [(&str, Json); N]) -> Json {
    Json::Object(members(all))
}

fn member<'j>(json: &'j Json, name: &str) -> Option<&'j Json> {
    match json {
        Json::Object(all) => all.get(name),
        _ => None,
    }
}

fn text<'j>(json: &'j Json, name: &str) -> Option<&'j str> {
    match member(json, name) {
        Some(Json::Text(text)) => Some(text),
        _ => None,
    }
}
