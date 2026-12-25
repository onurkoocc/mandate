#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use mandate_files::{CellKind, Column, Language, Sheet, write_workbook};
use mandate_runtime::{Currency, Date, Dec, Json, Money, Record, Value};

const PROGRAM: &str = env!("CARGO_BIN_EXE_mandate");
/// On Linux every command runs without a network: no socket can be made.
const NO_NETWORK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/no_network.py");

pub const TEST_RUN: [&str; 8] = [
    "run",
    "try/match-invoices.mdt",
    "--set",
    "month=2026-07",
    "--in",
    "invoices=try/invoices",
    "--in",
    "payments=try/payments.xlsx",
];
pub const NOTES: &str = r#"mandate @ 1.0
module office.notes @ 1.0
use adapters.csv.{write_new_csv}
use adapters.text.{read_text_folder}
use std.table.{ask_each, check, filter, infer_each, select}

role owner "Owner"
input notes: Folder "Notes"
output results: Folder "Results"
type Got = { no: Text }
contract There(r: Reading<Document, Got>) {
  accept no "The number is in the note" by static mentions(r.row.text, r.value.no)
}
workflow Notes() -> Receipt
  owner owner
  caps [fs.read(notes), fs.write_new(results), model.infer(max_class: confidential)]
  budget { time: 5m, tokens: 100k, spend: 1.00 USD, asks: 5 }
{
  let d = read_text_folder(notes)
  ignore(d.rejected, "only text is there")
  let r = infer_each(d.rows, as: Got, give: x => x.text, prompt: "Give the number.")
  ignore(r.failed, "a person looks at those")
  let c = check(r.done, There)
  let a = ask_each(c.open, role: owner, answer: Bool, max: 5, question: o => "Leave {o.row.row.name} out?")
  ignore(a, "asked for the record")
  write_new_csv(results, "notes.csv", select(c.accepted, x => { no: x.value.no }))
}
"#;

/// A computer of its own: a data folder and a folder to work in.
pub struct Desk {
    pub folder: PathBuf,
    pub env: Vec<(String, String)>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

pub fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    match json {
        Json::Object(all) => all.get(name).unwrap_or(&Json::Null),
        _ => &Json::Null,
    }
}

pub fn text<'j>(json: &'j Json, name: &str) -> &'j str {
    match get(json, name) {
        Json::Text(text) => text,
        _ => "",
    }
}

pub fn list<'j>(json: &'j Json, name: &str) -> &'j [Json] {
    match get(json, name) {
        Json::List(all) => all,
        _ => &[],
    }
}

pub fn error(json: &Json) -> &str {
    text(get(json, "error"), "reason")
}

/// A folder with two notes, a program that reads them and the recorded answers
/// of a model.
pub fn notes(desk: &Desk) {
    desk.write("notes.mdt", NOTES);
    desk.write("notes/a.txt", "The number is A-1.");
    desk.write("notes/b.txt", "The number is B-1.");
    std::fs::create_dir(desk.path("results")).unwrap();
    desk.write(
        "answers.json",
        r#"{"format":"mandate/recorded/1.0","answers":[
            {"give":"The number is A-1.","answer":{"no":"A-1"}},
            {"give":"The number is B-1.","answer":"{\"no\":\"C-1\"}"}]}"#,
    );
}

/// A program that starts without a network where the system has a way to it.
pub fn offline(program: &str) -> Command {
    if cfg!(target_os = "linux") {
        let mut command = Command::new("python3");
        command.arg(NO_NETWORK).arg(program);
        return command;
    }
    Command::new(program)
}

impl Desk {
    pub fn new() -> Desk {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("mandate-app-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(folder.join("work")).unwrap();
        #[cfg(unix)]
        let folder = folder.canonicalize().unwrap();
        Desk {
            folder,
            env: Vec::new(),
        }
    }

    /// From here on every command has another clock or dies at a rename, as
    /// `outside.c` says.
    #[cfg(target_os = "linux")]
    pub fn outside(&mut self, name: &str, value: &str) {
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/outside.c");
        let library = self.folder.join("outside.so");
        let made = Command::new("cc")
            .args(["-O1", "-shared", "-fPIC", "-o"])
            .args([&library, Path::new(source)])
            .status();
        assert!(made.unwrap().success());
        let library = library.to_string_lossy().into_owned();
        self.env = vec![
            ("LD_PRELOAD".to_owned(), library),
            (name.to_owned(), value.to_owned()),
        ];
    }

    /// What a command says to a person: its exit code and both streams.
    pub fn says(&self, args: &[&str]) -> (i32, String) {
        let output = self.output(args);
        let said = [output.stdout, output.stderr].concat();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8(said).unwrap(),
        )
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join("work").join(name)
    }

    pub fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = offline(PROGRAM);
        command
            .args(args)
            .current_dir(self.folder.join("work"))
            .env("MANDATE_HOME", self.folder.join("home"))
            .envs(self.env.iter().cloned());
        command
    }

    pub fn output(&self, args: &[&str]) -> Output {
        self.command(args).stdin(Stdio::null()).output().unwrap()
    }

    /// Runs a command with `--json` and gives its exit code and its answer.
    pub fn json(&self, args: &[&str]) -> (i32, Json) {
        let mut args = args.to_vec();
        args.push("--json");
        let output = self.output(&args);
        let json = Json::read(output.stdout.trim_ascii_end());
        let json = json.unwrap_or_else(|_| panic!("{args:?}: {output:?}"));
        (output.status.code().unwrap(), json)
    }

    /// Runs a command that has to end with this code.
    pub fn ends(&self, code: i32, args: &[&str]) -> Json {
        let (found, json) = self.json(args);
        assert_eq!(found, code, "{args:?}: {}", json.to_canonical());
        json
    }

    pub fn ok(&self, args: &[&str]) -> Json {
        self.ends(0, args)
    }

    pub fn start(&self, args: &[&str]) -> Child {
        let mut command = self.command(args);
        let quiet = command.stdin(Stdio::null()).stdout(Stdio::null());
        quiet.stderr(Stdio::null()).spawn().unwrap()
    }

    /// A person at a terminal: turns every page, and types what `says` gives
    /// for each prompt after the card. Gives the exit code and all that stood
    /// on the screen.
    #[cfg(unix)]
    pub fn person(&self, args: &[&str], says: &[&str]) -> (i32, String) {
        use std::fs::File;
        use std::io::{Read as _, Write as _};
        use std::sync::mpsc::RecvTimeoutError;
        use std::time::Duration;

        const LONGEST: Duration = Duration::from_secs(150);
        let pty = nix::pty::openpty(None, None).unwrap();
        for end in [&pty.master, &pty.slave] {
            use nix::fcntl::{FcntlArg, FdFlag, fcntl};
            fcntl(end, FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC)).unwrap();
        }
        let mut command = self.command(args);
        command
            .stdin(Stdio::from(pty.slave.try_clone().unwrap()))
            .stdout(Stdio::from(pty.slave.try_clone().unwrap()))
            .stderr(Stdio::from(pty.slave));
        let mut child = command.spawn().unwrap();
        drop(command);
        let pid = nix::unistd::Pid::from_raw(i32::try_from(child.id()).unwrap());
        let (over, is_over) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if is_over.recv_timeout(LONGEST) == Err(RecvTimeoutError::Timeout) {
                let _ = nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGKILL);
            }
        });
        let mut master = File::from(pty.master);
        let mut screen = String::new();
        let mut seen = 0;
        let mut says = says.iter();
        let mut bytes = [0; 4096];
        let mut rest = Vec::new();
        while let Ok(n @ 1..) = master.read(&mut bytes) {
            rest.extend_from_slice(&bytes[..n]);
            let good = match std::str::from_utf8(&rest) {
                Ok(text) => text.len(),
                Err(error) => error.valid_up_to(),
            };
            screen.push_str(std::str::from_utf8(&rest[..good]).unwrap());
            rest.drain(..good);
            let new = &screen[seen..];
            if new.ends_with("q to leave -- ") {
                master.write_all(b"\n").unwrap();
            } else if new.ends_with("\n> ") || new.ends_with(": ") && new.contains("our answer") {
                let said = says.next().copied().unwrap_or("");
                let coded = new.split("type: ").skip(1);
                let coded = coded.filter_map(|one| one.lines().next());
                let mut coded = coded.map(str::trim_end);
                let line = coded.find(|one| one.split(' ').next() == Some(said));
                writeln!(master, "{}", line.unwrap_or(said)).unwrap();
            } else {
                continue;
            }
            seen = screen.len();
        }
        let status = child.wait().unwrap();
        drop(over);
        let code = status.code();
        (
            code.unwrap_or_else(|| panic!("{args:?} did not end: {screen}")),
            screen,
        )
    }
}

pub fn invoice(number: &str, net: &str, vat: &str, total: &str) -> String {
    include_str!("../../src/example/invoice.xml")
        .replace("@NUMBER@", number)
        .replace("@SELLER@", "Örnek & Oğlu".replace('&', "&amp;").as_str())
        .replace("@VKN@", "9999936301")
        .replace("@NET@", net)
        .replace("@VAT@", vat)
        .replace("@TOTAL@", total)
}

/// An Excel payment list.
pub fn payments(rows: &[(String, &str)]) -> Vec<u8> {
    let currency = Currency::parse("TRY").unwrap();
    let column = |field: &str, label: &str, kind| Column {
        field: field.to_owned(),
        label: label.to_owned(),
        kind,
        optional: false,
    };
    let columns = [
        column("no", "Invoice no", CellKind::Text),
        column("paid", "Paid", CellKind::Money(currency)),
        column("day", "Date", CellKind::Date),
    ];
    let rows: Vec<Value> = rows
        .iter()
        .map(|(no, paid)| {
            let fields = [
                ("no".to_owned(), Value::Text(no.clone())),
                (
                    "paid".to_owned(),
                    Value::Money(Money::new(Dec::from_outside(paid).unwrap(), currency).unwrap()),
                ),
                (
                    "day".to_owned(),
                    Value::Date(Date::parse("2026-07-10").unwrap()),
                ),
            ];
            Value::Record(Record::new(fields).unwrap())
        })
        .collect();
    let sheet = Sheet {
        name: "Payments",
        columns: &columns,
        rows: &rows,
    };
    write_workbook(&[sheet], Language::En).unwrap()
}

pub fn is_alive(pid: &str) -> bool {
    let state = std::fs::read_to_string(Path::new("/proc").join(pid).join("stat"));
    state.is_ok_and(|state| !state.contains(") Z "))
}
