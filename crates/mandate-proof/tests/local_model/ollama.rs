//! A made-up Ollama on this computer. It has one model, `small:1`, which
//! knows the exam and reads the pages.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use mandate_runtime::Json;

use crate::desk::{get, text};
use crate::pages::{PAGES, Page};

const EXAM: &str = include_str!("../../../mandate-models/src/qualify/questions.json");
const DIGEST: &str = "3f1c0000000000000000000000000000000000000000000000000000000000aa";

pub struct Ollama {
    pub port: u16,
    /// The first line of each request, or the number of the page that it asks
    /// about.
    seen: Arc<Mutex<Vec<String>>>,
}

/// The head and the body of a request.
fn taken(stream: &mut TcpStream) -> (String, String) {
    let mut got = Vec::new();
    let mut part = [0; 65_536];
    loop {
        let n = stream.read(&mut part).unwrap_or(0);
        got.extend_from_slice(&part[..n]);
        let end = got.windows(4).position(|four| four == b"\r\n\r\n");
        let Some(end) = end else {
            if n == 0 {
                return (String::new(), String::new());
            }
            continue;
        };
        let head = String::from_utf8_lossy(&got[..end]).into_owned();
        let lines = head.lines().filter_map(|line| line.split_once(':'));
        let mut lengths = lines.filter(|(name, _)| name.eq_ignore_ascii_case("content-length"));
        let length: usize = lengths.next().map_or(0, |(_, n)| n.trim().parse().unwrap());
        let body = &got[end + 4..];
        if n == 0 || body.len() >= length {
            return (head, String::from_utf8_lossy(body).into_owned());
        }
    }
}

/// The answer to a question of the exam, and why it ends.
fn of_exam(content: &str) -> (String, &'static str) {
    let Json::List(all) = Json::read_outside(EXAM.as_bytes()).unwrap() else {
        panic!("the exam is no list")
    };
    let is_it = |one: &&Json| {
        let give = text(one, "give").replace('&', "&amp;");
        let give = give.replace('<', "&lt;").replace('>', "&gt;");
        content == format!("{}\n\n<data>\n{give}\n</data>", text(one, "prompt"))
    };
    let one = all.iter().find(is_it).unwrap();
    if get(one, "most_output") == &Json::Null {
        (get(one, "expected").to_canonical(), "stop")
    } else {
        ("{\"codes\":[".to_owned(), "length")
    }
}

impl Ollama {
    /// It says about each page what `reads` gives.
    pub fn new(reads: fn(&Page) -> String) -> Ollama {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let (head, body) = taken(&mut stream);
                let mut line = head.lines().next().unwrap_or("").to_owned();
                let said = if line.starts_with("POST ") {
                    let body = Json::read_outside(body.as_bytes()).unwrap();
                    let Json::List(messages) = get(&body, "messages") else {
                        panic!("{body:?}")
                    };
                    let content = text(&messages[1], "content");
                    let page = PAGES.iter().find(|page| content.contains(page.no));
                    let (said, end) = if let Some(page) = page {
                        page.no.clone_into(&mut line);
                        (reads(page), "stop")
                    } else {
                        of_exam(content)
                    };
                    let said = Json::Text(said).to_canonical();
                    format!(
                        r#"{{"choices":[{{"finish_reason":"{end}","message":{{"content":{said}}}}}],"usage":{{"prompt_tokens":40,"completion_tokens":5}}}}"#
                    )
                } else {
                    format!(r#"{{"models":[{{"name":"small:1","digest":"{DIGEST}"}}]}}"#)
                };
                kept.lock().unwrap().push(line);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", said.len());
                let _ = stream.write_all(format!("{head}{said}").as_bytes());
            }
        });
        Ollama { port, seen }
    }

    pub fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    pub fn connections(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    /// The numbers of the pages that it was asked about.
    pub fn pages(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let mut pages: Vec<String> = seen
            .iter()
            .filter(|line| line.starts_with("KGT"))
            .cloned()
            .collect();
        pages.sort();
        pages
    }
}
