//! Made-up services on this computer.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use mandate_runtime::Json;

use super::{get, list, text};

type Answers = dyn Fn(&str) -> (String, String) + Send + Sync;

/// A program that takes connections, keeps what each one asked, and answers.
pub struct Service {
    pub port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

fn take(stream: &mut TcpStream) -> String {
    let mut got = Vec::new();
    let mut part = [0; 4096];
    loop {
        let n = stream.read(&mut part).unwrap_or(0);
        got.extend_from_slice(&part[..n]);
        let text = String::from_utf8_lossy(&got).into_owned();
        let length = text.split_once("\r\n\r\n").map(|(head, body)| {
            let lengths = head.lines().filter_map(|line| line.split_once(':'));
            let mut lengths =
                lengths.filter(|(name, _)| name.eq_ignore_ascii_case("content-length"));
            let length = lengths.next().map_or(0, |(_, n)| n.trim().parse().unwrap());
            (body.len(), length)
        });
        if n == 0 || length.is_some_and(|(is, wanted): (usize, usize)| is >= wanted) {
            return text;
        }
    }
}

impl Service {
    /// `answers` gives the status line with more headers, and the body.
    pub fn new(answers: impl Fn(&str) -> (String, String) + Send + Sync + 'static) -> Service {
        let answers: Box<Answers> = Box::new(answers);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let at = kept.lock().unwrap().len();
                kept.lock().unwrap().push(String::new());
                let asked = take(&mut stream);
                let (status, body) = answers(&asked);
                kept.lock().unwrap()[at] = asked;
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len());
                let _ = stream.write_all(format!("{head}\r\n{body}").as_bytes());
            }
        });
        Service { port, seen }
    }

    /// A proxy that lets nothing through.
    pub fn proxy() -> Service {
        Service::new(|_| ("403 Forbidden".to_owned(), String::new()))
    }

    /// An Ollama whose list has one model, `small:1`, with more members.
    pub fn ollama(
        more: &str,
        chat: impl Fn(&str) -> (String, String) + Send + Sync + 'static,
    ) -> Service {
        let list = format!(r#"{{"models":[{{"name":"small:1","digest":"{DIGEST}"{more}}}]}}"#);
        Service::new(move |asked| {
            if asked.starts_with("GET /api/tags ") {
                ("200 OK".to_owned(), list.clone())
            } else {
                chat(asked)
            }
        })
    }

    /// The first line of each connection.
    pub fn lines(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let lines = seen.iter().map(|asked| asked.lines().next().unwrap_or(""));
        lines.map(str::to_owned).collect()
    }

    pub fn questions(&self) -> usize {
        let lines = self.lines();
        lines
            .iter()
            .filter(|line| line.starts_with("POST "))
            .count()
    }
}

pub const DIGEST: &str = "3f1c0000000000000000000000000000000000000000000000000000000000aa";

/// The answer of Chat Completions with the number that stands in the note.
pub fn number(asked: &str) -> (String, String) {
    let no = if asked.contains("A-1") { "A-1" } else { "B-1" };
    chat(&format!(r#"{{\"no\":\"{no}\"}}"#))
}

pub fn chat(content: &str) -> (String, String) {
    let body = format!(
        r#"{{"choices":[{{"finish_reason":"stop","message":{{"content":"{content}"}}}}],"usage":{{"prompt_tokens":40,"completion_tokens":5}}}}"#
    );
    ("200 OK".to_owned(), body)
}

fn read(text: &str) -> Json {
    Json::read_outside(text.as_bytes()).unwrap()
}

/// The answer to a question of the exam, or nothing when it is none. An answer
/// that has no room says that it was cut off.
pub fn exam(asked: &str) -> Option<(String, String)> {
    use mandate_models::QuestionSet as _;
    let body = read(asked.split_once("\r\n\r\n")?.1);
    let Json::List(all) = read(mandate_models::qualify::Questions::TEXT) else {
        return None;
    };
    let content = text(list(&body, "messages").get(1)?, "content").to_owned();
    let question = all.iter().find(|one| {
        let give = text(one, "give").replace('&', "&amp;");
        let give = give.replace('<', "&lt;").replace('>', "&gt;");
        content == format!("{}\n\n<data>\n{give}\n</data>", text(one, "prompt"))
    })?;
    if get(question, "most_output") == &Json::Null {
        return Some(says(&get(question, "expected").to_canonical(), "stop"));
    }
    Some(says("{\"codes\":[", "length"))
}

/// The answer of Chat Completions with any text.
pub fn says(content: &str, end: &str) -> (String, String) {
    let content = Json::Text(content.to_owned()).to_canonical();
    let body = format!(
        r#"{{"choices":[{{"finish_reason":"{end}","message":{{"content":{content}}}}}],"usage":{{"prompt_tokens":40,"completion_tokens":5}}}}"#
    );
    ("200 OK".to_owned(), body)
}
