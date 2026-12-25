use std::path::Path;

use crate::say::Fail;

/// Who can read a file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Readers {
    /// This account, and those that administer the computer.
    Own,
    Others,
    Unknown,
}

#[cfg(unix)]
pub(crate) fn readers(path: &Path) -> Readers {
    use std::os::unix::fs::MetadataExt as _;
    match std::fs::metadata(path) {
        Ok(found) if found.mode() & 0o077 == 0 => Readers::Own,
        Ok(_) => Readers::Others,
        Err(_) => Readers::Unknown,
    }
}

#[cfg(unix)]
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn close(_: &Path) -> Result<(), Fail> {
    Ok(())
}

/// What a person can type to leave a file or folder to their account alone.
#[cfg(unix)]
pub(crate) fn how(path: &Path) -> String {
    let mode = if path.is_dir() { "700" } else { "600" };
    format!("chmod {mode} \"{}\"", path.display())
}

#[cfg(windows)]
pub(crate) use windows::{close, how, readers};

pub(crate) fn refuse_shared(path: &Path) -> Result<(), Fail> {
    let place = path.to_string_lossy();
    let told = match readers(path) {
        Readers::Own => return Ok(()),
        Readers::Others => format!(
            "{} Run: {}",
            Fail::about("not_private", &place).message,
            crate::say::harmless_name(&how(path))
        ),
        Readers::Unknown => format!(
            "It cannot be told which accounts can read {}, so it is not used.",
            crate::say::harmless_name(&place)
        ),
    };
    Err(Fail::new("not_private", told))
}

/// Reads what `icacls /save` writes for one file: its name and its access list
/// in the security descriptor definition language, in UTF-16.
#[cfg(any(windows, test))]
fn judge(saved: &[u8], own: &str) -> Readers {
    let units = saved.as_chunks::<2>().0.iter();
    let units: Vec<u16> = units.map(|two| u16::from_le_bytes(*two)).collect();
    let Ok(text) = String::from_utf16(&units) else {
        return Readers::Unknown;
    };
    let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
    let [_, list] = lines.as_slice() else {
        return Readers::Unknown;
    };
    let Some(list) = list.strip_prefix("D:") else {
        return Readers::Unknown;
    };
    let mut entries = list.split('(');
    let flags = entries.next().unwrap_or_default();
    if !["", "P", "AI", "AR", "PAI", "PAR", "ARAI", "PARAI"].contains(&flags) {
        return Readers::Others;
    }
    if entries.all(|entry| is_harmless(entry, own)) {
        Readers::Own
    } else {
        Readers::Others
    }
}

#[cfg(any(windows, test))]
fn is_harmless(entry: &str, own: &str) -> bool {
    let fields = entry.strip_suffix(')').unwrap_or_default().split(';');
    let fields: Vec<&str> = fields.collect();
    let [kind, _, _, _, _, account] = fields.as_slice() else {
        return false;
    };
    match *kind {
        "D" | "OD" => true,
        "A" | "OA" => is_trusted(account, own),
        _ => false,
    }
}

/// This account, the system, the administrators, whoever makes or owns the
/// file, and app containers, which get nothing that their account has not.
#[cfg(any(windows, test))]
fn is_trusted(account: &str, own: &str) -> bool {
    const TRUSTED: [&str; 10] = [
        "SY",
        "S-1-5-18",
        "BA",
        "S-1-5-32-544",
        "LA",
        "CO",
        "S-1-3-0",
        "OW",
        "S-1-3-4",
        "AC",
    ];
    let short = match own {
        "S-1-5-19" => "LS",
        "S-1-5-20" => "NS",
        _ => own,
    };
    account == own
        || account == short
        || account.starts_with("S-1-15-")
        || TRUSTED.contains(&account)
}

#[cfg(windows)]
mod windows {
    use std::os::windows::process::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;

    use super::{Readers, judge};
    use crate::home::{hex, random};
    use crate::say::Fail;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn tool(name: &str) -> Command {
        let system = std::env::var_os("SystemRoot").unwrap_or_default();
        let mut command = Command::new(Path::new(&system).join("System32").join(name));
        command
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// The number by which Windows knows this account.
    fn account() -> Option<&'static str> {
        static ACCOUNT: OnceLock<Option<String>> = OnceLock::new();
        let find = || {
            let mut command = tool("whoami.exe");
            command.args(["/user", "/fo", "csv", "/nh"]);
            let said = command.stdout(Stdio::piped()).output().ok()?.stdout;
            let said = String::from_utf8_lossy(&said);
            let (_, last) = said.trim().rsplit_once(',')?;
            let number = last.trim_matches('"');
            number.starts_with("S-1-").then(|| number.to_owned())
        };
        ACCOUNT.get_or_init(find).as_deref()
    }

    fn found(path: &Path) -> Option<Readers> {
        let own = account()?;
        let path = std::path::absolute(path).ok()?;
        let name = format!("mandate-{}", hex(&random::<8>().ok()?));
        let saved = std::env::temp_dir().join(name);
        let mut command = tool("icacls.exe");
        let status = command.arg(path).arg("/save").arg(&saved).status();
        let list = std::fs::read(&saved);
        let _ = std::fs::remove_file(&saved);
        let is_done = status.is_ok_and(|status| status.success());
        is_done.then(|| list.ok().map(|list| judge(&list, own)))?
    }

    pub(crate) fn readers(path: &Path) -> Readers {
        found(path).unwrap_or(Readers::Unknown)
    }

    fn grant(path: &Path) -> String {
        let rights = if path.is_dir() { "(OI)(CI)F" } else { "F" };
        format!("*{}:{rights}", account().unwrap_or("S-1-3-4"))
    }

    /// Leaves a new folder to its owner alone.
    pub(crate) fn close(folder: &Path) -> Result<(), Fail> {
        let mut command = tool("icacls.exe");
        command.arg(folder).args(["/inheritance:r", "/grant:r"]);
        let done = command.arg(grant(folder)).status();
        if done.is_ok_and(|status| status.success()) {
            Ok(())
        } else {
            let told = format!(
                "{} cannot be left to your account alone. Nothing is kept in it.",
                folder.display()
            );
            Err(Fail::new("not_private", told))
        }
    }

    /// What a person can type to leave a file or folder to their account alone.
    pub(crate) fn how(path: &Path) -> String {
        let shown = path.display();
        format!(
            "icacls \"{shown}\" /reset and then icacls \"{shown}\" /inheritance:r /grant:r \"{}\"",
            grant(path)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Readers, judge};

    const OWN: &str = "S-1-5-21-1-2-3-1001";

    fn of(list: &str) -> Readers {
        let text = format!("me.key\r\n{list}\r\n");
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        judge(&bytes, OWN)
    }

    #[test]
    fn a_list_of_this_account_and_the_system_is_private() {
        for list in [
            "D:PAI(A;OICI;FA;;;S-1-5-21-1-2-3-1001)",
            "D:AI(A;ID;FA;;;SY)(A;ID;FA;;;BA)(A;ID;FA;;;S-1-5-21-1-2-3-1001)",
            "D:P(A;;0x100020;;;S-1-15-3-65536-5)(A;OICIIO;FA;;;CO)(D;;FA;;;WD)",
            "D:P",
        ] {
            assert_eq!(of(list), Readers::Own, "{list}");
        }
    }

    #[test]
    fn a_list_with_another_account_or_an_unknown_entry_is_shared() {
        for list in [
            "D:AI(A;;FR;;;WD)(A;ID;FA;;;S-1-5-21-1-2-3-1001)",
            "D:AI(A;ID;FA;;;S-1-5-21-1-2-3-1001)(A;ID;0x1200a9;;;BU)",
            "D:(A;;FR;;;S-1-5-21-1-2-3-10010)",
            "D:NO_ACCESS_CONTROL",
            "D:(XA;;FX;;;S-1-5-21-1-2-3-1001;(@User.Made == 1))",
        ] {
            assert_eq!(of(list), Readers::Others, "{list}");
        }
    }

    #[test]
    fn what_cannot_be_read_is_not_called_private() {
        assert_eq!(of("O:SY"), Readers::Unknown);
        assert_eq!(judge(b"", OWN), Readers::Unknown);
        assert_eq!(judge(b"m\0\n\0", OWN), Readers::Unknown);
        assert_eq!(of("D:P\r\nb\r\nD:P"), Readers::Unknown);
    }
}
