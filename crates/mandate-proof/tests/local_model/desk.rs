//! The product on a computer of its own, without a network where the system
//! has a way to take it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use mandate_runtime::Json;

const GUARD: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/local_model/guard.py");
const TERMINAL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/local_model/terminal.py");

/// The command `mandate` of this source, which cargo builds here when it is
/// not there yet. `MANDATE_PROGRAM` names another one.
fn product() -> &'static Path {
    static PRODUCT: OnceLock<PathBuf> = OnceLock::new();
    PRODUCT.get_or_init(|| {
        if let Some(given) = std::env::var_os("MANDATE_PROGRAM") {
            return given.into();
        }
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).parent().unwrap();
        let cargo = std::env::var_os("CARGO").unwrap_or("cargo".into());
        let done = Command::new(cargo)
            .args(["build", "--locked", "-p", "mandate-app", "--bin", "mandate"])
            .arg("--target-dir")
            .arg(target)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status();
        assert!(done.unwrap().success());
        let name = format!("mandate{}", std::env::consts::EXE_SUFFIX);
        target.join("debug").join(name)
    })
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

pub struct Desk {
    folder: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A command that reaches this computer alone. Each connection that it tries
/// stands in the log.
pub fn guarded(log: &Path, program: &Path) -> Command {
    if cfg!(target_os = "linux") {
        let mut command = Command::new("python3");
        command.arg(GUARD).arg(log).arg(program);
        return command;
    }
    Command::new(program)
}

impl Desk {
    pub fn new() -> Desk {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("mandate-local-model-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(folder.join("work")).unwrap();
        let desk = Desk { folder };
        desk.ends(0, &["ledger", "new", "--plain"]);
        desk
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join("work").join(name)
    }

    pub fn settings(&self, settings: &str) {
        std::fs::write(self.folder.join("home/settings.json"), settings).unwrap();
    }

    fn log(&self) -> PathBuf {
        self.folder.join("connections")
    }

    /// Every connection that a command tried, in order.
    pub fn connections(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.log()).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    fn output(&self, mut command: Command, args: &[&str]) -> Output {
        command
            .args(args)
            .current_dir(self.folder.join("work"))
            .env("MANDATE_HOME", self.folder.join("home"))
            .stdin(Stdio::null());
        command.output().unwrap()
    }

    /// Whether the product has a command.
    pub fn knows(&self, command: &str) -> bool {
        let help = self.output(Command::new(product()), &["help"]).stdout;
        let help = String::from_utf8(help).unwrap();
        help.contains(&format!("\n  {command} "))
    }

    /// Runs a command that has to end with this code.
    pub fn ends(&self, code: i32, args: &[&str]) -> Json {
        let args = [args, &["--json"]].concat();
        let output = self.output(guarded(&self.log(), product()), &args);
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
        Json::read(output.stdout.trim_ascii_end()).unwrap()
    }

    /// A person at a terminal types these words. Gives the exit code and what
    /// stood on the screen.
    pub fn person(&self, args: &[&str], words: &str) -> (i32, String) {
        let guarded = guarded(&self.log(), product());
        let mut command = Command::new("python3");
        command.args([TERMINAL, words]).arg(guarded.get_program());
        command.args(guarded.get_args());
        let output = self.output(command, args);
        let screen = String::from_utf8(output.stdout).unwrap();
        (output.status.code().unwrap(), screen)
    }
}
