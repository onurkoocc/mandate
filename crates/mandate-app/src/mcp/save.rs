use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};

use super::{Desk, Refused};

const MOST_VERSIONS: u32 = 999;
const MOST_BYTES: u64 = 3 * 1024 * 1024;
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

pub(crate) struct Saved {
    pub(crate) file: String,
    pub(crate) previous: Option<String>,
    pub(crate) is_new: bool,
}

pub(crate) fn save(
    folder: &Path,
    name: &str,
    program: &str,
    desk: &mut dyn Desk,
) -> Result<Saved, Refused> {
    let stem = name.strip_suffix(".mdt").unwrap_or(name);
    let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_');
    let numbered = |kind| {
        let rest = stem.strip_prefix(kind).unwrap_or_default();
        rest.len() == 1 && rest.bytes().all(|b| b.is_ascii_digit())
    };
    let is_device = DEVICES.contains(&stem) || numbered("com") || numbered("lpt");
    if stem.is_empty() || stem.len() > 64 || !stem.chars().all(is_plain) || is_device {
        return Err(Refused::new(
            "file_name",
            "Give a name of 1 to 64 small letters a to z, digits, - and _, such as freight-check.",
        ));
    }
    let named = |version: u32| match version {
        1 => format!("{stem}.mdt"),
        more => format!("{stem}-v{more}.mdt"),
    };
    let taken = (1..=MOST_VERSIONS)
        .rev()
        .find(|version| folder.join(named(*version)).symlink_metadata().is_ok());
    let mut previous = taken.map(&named);
    if let Some(last) = &previous
        && program_of(&folder.join(last)).is_some_and(|old| old == program)
    {
        return Ok(Saved {
            file: last.clone(),
            previous: None,
            is_new: false,
        });
    }
    let first = taken.map_or(1, |last| last.saturating_add(1));
    for version in first..=MOST_VERSIONS {
        let file = named(version);
        let before = previous.as_ref().map(|last| folder.join(last));
        let whole = desk.lock(program, before.as_deref())?;
        match create(&folder.join(&file), whole.as_bytes()) {
            Ok(()) => {
                return Ok(Saved {
                    file,
                    previous,
                    is_new: true,
                });
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => previous = Some(file),
            Err(error) => {
                return Err(Refused::new(
                    "storage",
                    format!("The program could not be saved as {file}: {error}."),
                ));
            }
        }
    }
    Err(Refused::new(
        "file_name",
        "This name has too many versions. Give another name.",
    ))
}

fn create(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let done = file.write_all(bytes).and_then(|()| file.sync_all());
    if done.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    done
}

fn program_of(path: &Path) -> Option<String> {
    let bytes = read(path).ok()?;
    let parts = mandate_lang::lock::split(&bytes).ok()?;
    String::from_utf8(parts.program.to_vec()).ok()
}

pub(crate) fn read(path: &Path) -> Result<Vec<u8>, Refused> {
    let mut bytes = Vec::new();
    let done = File::open(path).and_then(|file| {
        file.take(MOST_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
    });
    match done {
        Err(_) => Err(Refused::new("unreadable", "This file cannot be read.")),
        Ok(size) if u64::try_from(size).is_ok_and(|size| size > MOST_BYTES) => Err(Refused::new(
            "size",
            "This file is too large for a program.",
        )),
        Ok(_) => Ok(bytes),
    }
}

fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(short) if !short.starts_with("UNC") => short.to_owned(),
        _ => text,
    }
}

pub(crate) fn inside(folder: &Path, written: &str) -> Result<PathBuf, Refused> {
    let outside = || {
        Refused::new(
            "outside_folder",
            format!(
                "Name a file inside the folder of this server, {}, with a path such as samples/list.csv. Hidden files are not read.",
                shown(folder)
            ),
        )
    };
    let path = Path::new(written);
    let is_plain = !written.contains(['\\', ':'])
        && path.components().next().is_some()
        && path.components().all(|part| {
            matches!(part, Component::Normal(name)
                if !name.to_string_lossy().starts_with('.'))
        });
    if !is_plain {
        return Err(outside());
    }
    let mut whole = folder.to_path_buf();
    whole.extend(path.components());
    let real = whole.canonicalize().map_err(|_| {
        Refused::new(
            "missing_file",
            format!("There is no {written} in the folder of this server."),
        )
    })?;
    if real.strip_prefix(folder).is_ok_and(|rest| {
        rest.components()
            .all(|part| !part.as_os_str().to_string_lossy().starts_with('.'))
    }) {
        Ok(real)
    } else {
        Err(outside())
    }
}
