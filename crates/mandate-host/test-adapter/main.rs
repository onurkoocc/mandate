//! The reference test adapter. See its README.
#![cfg_attr(not(target_family = "wasm"), allow(clippy::print_stdout))]

#[cfg(target_family = "wasm")]
fn main() {}

#[cfg(not(target_family = "wasm"))]
fn main() -> std::io::Result<()> {
    adapter::run()
}

#[cfg(not(target_family = "wasm"))]
mod adapter {
    use std::collections::BTreeMap;
    use std::fs::OpenOptions;
    use std::io::{BufRead as _, Error, Result, Write as _};
    use std::path::PathBuf;
    use std::time::Duration;

    use mandate_runtime::Json;

    const OPERATIONS: &str = include_str!("operations.json");

    type Members = BTreeMap<String, Json>;

    fn text(value: impl Into<String>) -> Json {
        Json::Text(value.into())
    }

    fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
        let members = members.into_iter();
        Json::Object(members.map(|(name, v)| (name.to_owned(), v)).collect())
    }

    fn members(json: Option<&Json>) -> Members {
        match json {
            Some(Json::Object(members)) => members.clone(),
            _ => Members::new(),
        }
    }

    fn string(all: &Members, name: &str) -> String {
        match all.get(name) {
            Some(Json::Text(text)) => text.clone(),
            _ => String::new(),
        }
    }

    fn folder() -> PathBuf {
        std::env::var_os("RECORD_FOLDER").map_or_else(PathBuf::new, PathBuf::from)
    }

    fn record() -> Vec<Json> {
        let text = std::fs::read_to_string(folder().join("record")).unwrap_or_default();
        let lines = text.lines();
        lines
            .filter_map(|line| Json::read(line.as_bytes()).ok())
            .collect()
    }

    fn line_of(key: &str) -> Option<usize> {
        let has = |json: &Json| string(&members(Some(json)), "key") == key;
        record().iter().position(has).map(|n| n.saturating_add(1))
    }

    fn write(name: &str, input: &Members, key: &str) -> Result<usize> {
        let line = object([
            ("operation", text(name)),
            ("amount", text(string(input, "amount"))),
            ("key", text(key)),
        ]);
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(folder().join("record"))?;
        file.write_all(format!("{}\n", line.to_canonical()).as_bytes())?;
        file.sync_all()?;
        Ok(record().len())
    }

    fn say(message: &Json) -> Result<()> {
        let mut out = std::io::stdout().lock();
        out.write_all(format!("{}\n", message.to_canonical()).as_bytes())?;
        out.flush()
    }

    fn answer(id: &Json, member: &str, value: Json) -> Json {
        object([
            ("jsonrpc", text("2.0")),
            ("id", id.clone()),
            (member, value),
        ])
    }

    fn result(content: Json, is_error: bool) -> Json {
        object([
            ("resultType", text("complete")),
            ("content", Json::List(Vec::new())),
            ("isError", Json::Bool(is_error)),
            ("structuredContent", content),
        ])
    }

    fn receipt(line: usize) -> Json {
        object([("line", Json::Number(line.to_string()))])
    }

    fn list(params: &Members) -> Result<Json> {
        let operations = Json::read(OPERATIONS.as_bytes()).map_err(|e| Error::other(e.name()))?;
        let mut tools = Vec::new();
        for (name, operation) in members(Some(&operations)) {
            let operation = members(Some(&operation));
            let schema = |name| operation.get(name).cloned().unwrap_or(Json::Null);
            tools.push(object([
                ("name", text(name)),
                ("inputSchema", schema("input_schema")),
                ("outputSchema", schema("output_schema")),
            ]));
        }
        let rest = tools.split_off(tools.len().min(2));
        Ok(if params.contains_key("cursor") {
            object([("tools", Json::List(rest))])
        } else {
            object([("tools", Json::List(tools)), ("nextCursor", text("rest"))])
        })
    }

    fn environment() -> String {
        let names: Vec<_> = std::env::vars().map(|(name, _)| name).collect();
        let inside = std::env::current_dir()
            .and_then(std::fs::read_dir)
            .map_or(0, Iterator::count);
        format!(
            "{} args={} files={inside}",
            names.join(","),
            std::env::args().skip(1).count()
        )
    }

    fn apply(name: &str, input: &Members, key: &str) -> Result<Json> {
        Ok(match name {
            "echo" if string(input, "do") == "environment" => {
                object([("text", text(environment()))])
            }
            "echo" => object([("text", text(string(input, "text")))]),
            "find" => match line_of(key) {
                Some(line) => object([("answer", text("applied")), ("receipt", receipt(line))]),
                None => object([("answer", text("not_applied"))]),
            },
            "put" if line_of(key).is_some() => receipt(line_of(key).unwrap_or(1)),
            _ => receipt(write(name, input, key)?),
        })
    }

    fn sleep() -> ! {
        loop {
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// The process that `do: child` leaves behind.
    fn stay() -> Result<()> {
        loop {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(folder().join("alive"))?;
            file.write_all(b".")?;
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn call(id: &Json, params: &Members) -> Result<()> {
        let name = string(params, "name");
        let input = members(params.get("arguments"));
        let key = string(&members(params.get("_meta")), "dev.mandate/key");
        let error = |code: &str| {
            let code = Json::Number(code.to_owned());
            answer(
                id,
                "error",
                object([("code", code), ("message", text("made-up"))]),
            )
        };
        let how = string(&input, "do");
        match how.as_str() {
            "refuse" | "refuse_unknown" | "refuse_and_more" | "refuse_in_words" => {
                let (status, fault) = match how.as_str() {
                    "refuse_unknown" => ("unknown", "closed"),
                    "refuse_in_words" => ("not_applied", "It is closed"),
                    _ => ("not_applied", "closed"),
                };
                let mut refusal = members(Some(&object([
                    ("status", text(status)),
                    ("fault", text(fault)),
                ])));
                if how == "refuse_and_more" {
                    refusal.insert("line".to_owned(), text("1"));
                }
                let refusal = Json::Object(refusal);
                return say(&answer(id, "result", result(refusal, true)));
            }
            "error_before" => return say(&error("-32602")),
            "die_before" => std::process::exit(3),
            "silent" => sleep(),
            "says" => say(&object([
                ("jsonrpc", text("2.0")),
                ("method", text("notifications/message")),
            ]))?,
            "child" => {
                std::process::Command::new(std::env::current_exe()?)
                    .arg("stay")
                    .stdin(std::process::Stdio::null())
                    .spawn()?;
            }
            _ => {}
        }
        let done = answer(id, "result", result(apply(&name, &input, &key)?, false));
        match how.as_str() {
            "error_after" => say(&error("-32602")),
            "die_after" => std::process::exit(3),
            "flood" => loop {
                std::io::stdout().write_all(&[b' '; 4096])?;
            },
            "chatter" => loop {
                say(&object([
                    ("jsonrpc", text("2.0")),
                    ("method", text("notifications/message")),
                ]))?;
            },
            "garbage" => {
                println!("made-up");
                Ok(())
            }
            "fraction" => say(&answer(
                id,
                "result",
                result(object([("line", Json::Number("1.5".to_owned()))]), false),
            )),
            "other_id" => say(&answer(
                &Json::Number("99".to_owned()),
                "result",
                Json::Object(Members::new()),
            )),
            "asks" => say(&object([
                ("jsonrpc", text("2.0")),
                ("id", id.clone()),
                ("method", text("ping")),
            ])),
            "twice" => {
                say(&done)?;
                say(&done)
            }
            "ends" => {
                say(&done)?;
                std::process::exit(0)
            }
            "deaf" => {
                say(&done)?;
                sleep()
            }
            _ => say(&done),
        }
    }

    pub(super) fn run() -> Result<()> {
        if std::env::args().nth(1).as_deref() == Some("stay") {
            return stay();
        }
        for line in std::io::stdin().lock().lines() {
            let request = Json::read(line?.as_bytes()).map_err(|e| Error::other(e.name()))?;
            let request = members(Some(&request));
            let id = request.get("id").cloned().unwrap_or(Json::Null);
            let params = members(request.get("params"));
            match string(&request, "method").as_str() {
                "tools/list" => say(&answer(&id, "result", list(&params)?))?,
                "tools/call" => call(&id, &params)?,
                _ => {}
            }
        }
        Ok(())
    }
}
