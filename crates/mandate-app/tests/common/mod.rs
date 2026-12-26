#![allow(dead_code)]

#[cfg(windows)]
mod screen;
pub mod service;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use mandate_files::{CellKind, Column, Language, Others, Sheet, write_workbook};
use mandate_runtime::{Currency, Date, Dec, Json, Money, Record, Value};

const PROGRAM: &str = env!("CARGO_BIN_EXE_mandate");
/// On Linux every command runs without a network, and one that tries to reach
/// it is ended by the signal `TRIED`.
const NO_NETWORK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/no_network.py");

/// `SIGSYS`.
pub const TRIED: i32 = 31;
/// Set by `key-store.sh`: every ledger is the default one, sealed under a key
/// in the key store of the system.
const SEALED: &str = "MANDATE_TEST_SEALED";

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
    /// Whether the commands reach the key store of the system.
    has_keys: bool,
    /// Whether the commands can make a connection.
    is_online: bool,
}

impl Drop for Desk {
    fn drop(&mut self) {
        if self.has_keys
            && let Some(entry) = self.ledger_entry()
            && let Ok(vault) = mandate_vault::system(std::env::var_os)
        {
            let _ = vault.delete(&entry);
        }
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

/// Writes the exam that a model passed, or the reason why it did not, as if it
/// had just sat it on this computer. `model` is a model as a binding has it.
pub fn examined(desk: &Desk, model: &str, fault: Option<&str>) {
    use mandate_models::qualify::{Counts, Failure, Identity, Record};
    use std::time::{SystemTime, UNIX_EPOCH};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let model = Json::read_outside(model.as_bytes()).unwrap();
    let failure = |name: &str| Failure {
        name: name.to_owned(),
        question: "c01".to_owned(),
        fields: Vec::new(),
        fault: None,
    };
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let record = Record {
        identity: Identity::of(&model).unwrap(),
        at: i64::try_from(since.as_millis()).unwrap(),
        counts: Counts {
            contract: 12,
            invoices: 60,
            wrong: 0,
            open: 0,
        },
        failures: fault.map(failure).into_iter().collect(),
        tokens: 1,
        spend: 0,
        currency: "USD".to_owned(),
    };
    let name = format!("made-{}.json", NEXT.fetch_add(1, Ordering::Relaxed));
    let place = desk.folder.join("home/exams").join(name);
    std::fs::write(place, record.json().to_canonical()).unwrap();
}

/// The model `NAME` of a provider at an address, as a binding has it.
pub fn model_at(provider: &str, name: &str, endpoint: &str, revision: Option<&str>) -> String {
    let revision = revision.map_or("null".to_owned(), |one| format!("\"{one}\""));
    format!(
        r#"{{"effort":null,"endpoint":"{endpoint}","max_output_tokens":4096,"model":"{name}","provider":"{provider}","revision":{revision}}}"#
    )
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

const LONGEST: std::time::Duration = std::time::Duration::from_secs(150);

/// The line that a person types after this text, if it asks for one.
fn typed(new: &str, says: &mut std::slice::Iter<'_, &str>) -> Option<String> {
    if new.ends_with("q to leave -- ") {
        return Some(String::new());
    }
    if !new.ends_with("\n> ") && !(new.ends_with(": ") && new.contains("our answer")) {
        return None;
    }
    let said = says.next().copied().unwrap_or("");
    let coded = new.split("type: ").skip(1);
    let coded = coded.filter_map(|one| one.lines().next());
    let mut coded = coded.map(str::trim_end);
    let line = coded.find(|one| one.split(' ').next() == Some(said));
    Some(line.unwrap_or(said).to_owned())
}

/// Lets every account of the computer read a file, or takes that back.
#[cfg(unix)]
pub fn share(path: &Path, is_shared: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if is_shared { 0o644 } else { 0o600 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(windows)]
pub fn share(path: &Path, is_shared: bool) {
    let everyone = if is_shared { "*S-1-1-0:R" } else { "*S-1-1-0" };
    let change = if is_shared { "/grant" } else { "/remove" };
    icacls(path, &[change, everyone]);
}

/// Takes the right to make files in a folder, or gives it back.
#[cfg(unix)]
pub fn seal(folder: &Path, is_sealed: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if is_sealed { 0o500 } else { 0o700 };
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(windows)]
pub fn seal(folder: &Path, is_sealed: bool) {
    let everyone = if is_sealed {
        "*S-1-1-0:(WD)"
    } else {
        "*S-1-1-0"
    };
    let change = if is_sealed { "/deny" } else { "/remove:d" };
    icacls(folder, &[change, everyone]);
}

#[cfg(windows)]
fn icacls(path: &Path, change: &[&str]) {
    let output = Command::new("icacls").arg(path).args(change).output();
    let output = output.unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// Makes a link that leads nowhere. Windows lets only some accounts do that.
pub fn link(at: &Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::symlink("/dev/null", at).is_ok();
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file("nowhere", at).is_ok();
}

impl Desk {
    /// With a ledger that is not encrypted, since most systems of the tests
    /// have no key store, unless `SEALED` is set.
    pub fn new() -> Desk {
        if std::env::var_os(SEALED).is_some() {
            return Desk::sealed();
        }
        let desk = Desk::bare();
        desk.ok(&["ledger", "new", "--plain"]);
        desk
    }

    /// With the key store of the system, and no ledger yet. What it keeps
    /// there is removed with it.
    pub fn with_keys() -> Desk {
        let mut desk = Desk::bare();
        desk.has_keys = true;
        desk
    }

    /// With a ledger that is encrypted.
    pub fn sealed() -> Desk {
        let desk = Desk::with_keys();
        let made = desk.ok(&["ledger", "new"]);
        assert_eq!(get(&made, "encrypted"), &Json::Bool(true));
        desk
    }

    pub fn is_sealed(&self) -> bool {
        self.has_keys
    }

    /// Whether the files of the ledger hold a text as it is.
    pub fn ledger_shows(&self, text: &str) -> bool {
        let files = std::fs::read_dir(self.folder.join("home")).unwrap();
        let files = files.map(|entry| entry.unwrap().path());
        let is_ledger = |path: &PathBuf| path.to_string_lossy().contains("ledger.db");
        files.filter(is_ledger).any(|path| {
            let bytes = std::fs::read(path).unwrap();
            let mut parts = bytes.windows(text.len());
            parts.any(|part| part == text.as_bytes())
        })
    }

    /// With a network, for the made-up services of this computer.
    pub fn online() -> Desk {
        let mut desk = Desk::new();
        desk.is_online = true;
        desk
    }

    /// The entry of the key store that holds the key of the ledger.
    pub fn ledger_entry(&self) -> Option<String> {
        let ledger = self.folder.join("home/ledger.db");
        let standing = mandate_ledger::Ledger::standing(&ledger).ok()?;
        Some(format!("mandate/ledger/{}", standing.id))
    }

    /// Without a data folder.
    pub fn bare() -> Desk {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("mandate-app-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(folder.join("work")).unwrap();
        let folder = folder.canonicalize().unwrap();
        #[cfg(windows)]
        let folder = PathBuf::from(folder.to_str().unwrap().trim_start_matches(r"\\?\"));
        Desk {
            folder,
            env: Vec::new(),
            has_keys: false,
            is_online: false,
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
        let path = self.folder.join("work").join(name);
        path.components().collect()
    }

    pub fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = if self.has_keys || self.is_online {
            Command::new(PROGRAM)
        } else {
            offline(PROGRAM)
        };
        command
            .args(args)
            .current_dir(self.folder.join("work"))
            .env("MANDATE_HOME", self.folder.join("home"))
            .envs(self.env.iter().cloned());
        command
    }

    pub fn output(&self, args: &[&str]) -> Output {
        let output = self.command(args).stdin(Stdio::null()).output().unwrap();
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::ExitStatusExt as _;
            let has_tried = output.status.signal() == Some(TRIED);
            assert!(!has_tried, "{args:?} tried to reach the network");
        }
        output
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

    /// What a person copies from the screen into the shell of this system: its
    /// exit code and both streams.
    pub fn copied(&self, line: &str) -> (i32, String) {
        let own = self.command(&[]);
        let mut shell = if cfg!(windows) {
            let mut shell = Command::new("powershell");
            shell.args(["-NoProfile", "-NonInteractive", "-Command"]);
            shell.arg(format!("{line}; exit $LASTEXITCODE"));
            shell
        } else {
            let mut shell = Command::new("sh");
            shell.args(["-c", line]);
            shell
        };
        let mut path = vec![Path::new(PROGRAM).parent().unwrap().to_owned()];
        path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        let output = shell
            .current_dir(own.get_current_dir().unwrap())
            .envs(
                own.get_envs()
                    .filter_map(|(name, value)| Some((name, value?))),
            )
            .env("PATH", std::env::join_paths(path).unwrap())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = [output.stdout, output.stderr].concat();
        let code = output.status.code().unwrap_or(-1);
        (code, String::from_utf8(said).unwrap())
    }

    pub fn start(&self, args: &[&str]) -> Child {
        let mut command = self.command(args);
        let quiet = command.stdin(Stdio::null()).stdout(Stdio::null());
        quiet.stderr(Stdio::null()).spawn().unwrap()
    }

    /// A person at a terminal: turns every page, and types what `says` gives
    /// for each prompt after the card. Gives the exit code and all that stood
    /// on the screen.
    #[cfg(windows)]
    #[allow(clippy::arithmetic_side_effects)]
    pub fn person(&self, args: &[&str], says: &[&str]) -> (i32, String) {
        use portable_pty::{CommandBuilder, PtySize, native_pty_system};
        use std::io::{Read as _, Write as _};
        use std::sync::mpsc::RecvTimeoutError;
        use std::time::{Duration, Instant};

        /// The console draws the last lines a moment after the program ended.
        const DRAWN_AFTER: Duration = Duration::from_millis(300);
        let size = PtySize {
            rows: 1000,
            cols: 400,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pty = native_pty_system().openpty(size).unwrap();
        let asked = self.command(args);
        let mut command = CommandBuilder::new(asked.get_program());
        command.args(asked.get_args());
        command.cwd(asked.get_current_dir().unwrap());
        command.env_clear();
        for (name, value) in std::env::vars_os() {
            command.env(name, value);
        }
        for (name, value) in asked.get_envs() {
            command.env(name, value.unwrap());
        }
        let mut child = pty.slave.spawn_command(command).unwrap();
        drop(pty.slave);
        let mut reader = pty.master.try_clone_reader().unwrap();
        let mut writer = pty.master.take_writer().unwrap();
        let mut master = Some(pty.master);
        let (sender, written) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(n @ 1..) = reader.read(&mut bytes) {
                if sender.send(bytes[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let mut screen = screen::Screen::default();
        let mut from = 0;
        let mut says = says.iter();
        let mut code = None;
        let begun = Instant::now();
        let mut ended_at = begun;
        loop {
            match written.recv_timeout(Duration::from_millis(20)) {
                Ok(bytes) => {
                    let answers = screen.take(&bytes);
                    let _ = writer.write_all(answers.as_bytes());
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if code.is_none() {
                let ended = child.try_wait().unwrap();
                code = ended.map(|status| status.exit_code().cast_signed());
                if code.is_some() {
                    ended_at = Instant::now();
                } else if let Some(line) = typed(&screen.text(from), &mut says) {
                    from = screen.row() + 1;
                    writer.write_all(format!("{line}\r").as_bytes()).unwrap();
                }
            } else if ended_at.elapsed() > DRAWN_AFTER {
                drop(master.take());
            }
            if begun.elapsed() > LONGEST {
                let _ = child.kill();
                drop(master.take());
                panic!("{args:?} did not end: {}", screen.text(0));
            }
        }
        let shown = screen.text(0);
        (
            code.unwrap_or_else(|| panic!("{args:?} lost its console: {shown}")),
            shown,
        )
    }

    /// A person at a terminal, as above.
    #[cfg(unix)]
    pub fn person(&self, args: &[&str], says: &[&str]) -> (i32, String) {
        use std::fs::File;
        use std::io::{Read as _, Write as _};
        use std::sync::mpsc::RecvTimeoutError;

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
            if let Some(line) = typed(new, &mut says) {
                writeln!(master, "{line}").unwrap();
                seen = screen.len();
            }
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

/// What the server of a folder answers to one call of a model.
pub fn tool(desk: &Desk, folder: &str, tool: &str, arguments: &str) -> String {
    use std::io::Write as _;
    let start = r#"{"id":1,"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"made-up","version":"1"}}}"#;
    let call = format!(
        r#"{{"id":2,"jsonrpc":"2.0","method":"tools/call","params":{{"arguments":{arguments},"name":"{tool}"}}}}"#
    );
    let mut server = desk
        .command(&["mcp", folder])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    writeln!(input, "{start}\n{call}").unwrap();
    drop(input);
    let said = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
    let answer = said.lines().find(|line| line.contains("\"id\":2,"));
    answer.unwrap().to_owned()
}

pub fn invoice(number: &str, net: &str, vat: &str, total: &str) -> String {
    include_str!("../../src/example/invoice.xml")
        .replace("@NUMBER@", number)
        .replace("@ETTN@", &number[4..])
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
        others: Others::default(),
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
