use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use mandate_lang::canonical::{Digest, raw_digest};

use super::store::{storage, sync_folder};
use super::{Source, name, resolved};
use crate::Refused;

/// A folder that a run may put new files into.
#[derive(Clone, Debug)]
pub struct OutputFolder {
    path: PathBuf,
    name: String,
}

/// A file that will be written. The journal keeps it before the write, so that
/// a run that died can [`look`](OutputFolder::look) what became of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The name it will have, which was free when it was planned.
    pub name: String,
    /// The raw digest of its bytes.
    pub digest: Digest,
    /// Its size.
    pub bytes: u64,
}

/// A file that is there, was read back and has the planned bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// Where it lies.
    pub path: PathBuf,
    /// Its name.
    pub name: String,
    /// The raw digest of its bytes.
    pub digest: Digest,
    /// Its size.
    pub bytes: u64,
}

/// Why a write did not end well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unwritten {
    /// There is no new file under the planned name.
    Not(Refused),
    /// There may be one, or a part of one.
    Unknown(Refused),
}

/// What lies under a planned name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Nothing. The file was not written.
    Nothing,
    /// The planned file.
    Same,
    /// Something else, or a part of the file.
    Other,
}

fn part_name(plan: &Plan) -> String {
    let of = raw_digest(format!("{}\n{}", plan.name, plan.digest).as_bytes());
    let hex = of.as_str().trim_start_matches("sha256:");
    format!(".mandate-{}.part", hex.get(..32).unwrap_or(hex))
}

impl OutputFolder {
    /// Opens a folder that exists.
    ///
    /// # Errors
    ///
    /// `output_folder` or `link`.
    pub fn open(path: &Path) -> Result<OutputFolder, Refused> {
        let refused = || Refused::new("output_folder", path.display().to_string());
        let (path, name) = resolved(path).map_err(|_| refused())?;
        let folder = OutputFolder { path, name };
        folder.look_at_itself()?;
        Ok(folder)
    }

    fn look_at_itself(&self) -> Result<(), Refused> {
        let refused = |reason| Refused::new(reason, &self.name);
        match resolved(&self.path) {
            Ok((path, _)) if path == self.path => {}
            Ok(_) => return Err(refused("link")),
            Err(_) => return Err(refused("output_folder")),
        }
        let kind = self
            .path
            .symlink_metadata()
            .map_err(|_| refused("output_folder"))?
            .file_type();
        if kind.is_symlink() {
            Err(refused("link"))
        } else if !kind.is_dir() {
            Err(refused("output_folder"))
        } else {
            Ok(())
        }
    }

    /// Plans a new file under `name`, or under the first of `-v2`, `-v3` and
    /// so on that is free. `taken` are the names that the run has planned
    /// already. Nothing is written.
    ///
    /// # Errors
    ///
    /// `file_name`, `output_exists`, `output_folder`, `link` or `storage`.
    pub fn plan(
        &self,
        name: &str,
        bytes: &[u8],
        taken: &BTreeSet<String>,
    ) -> Result<Plan, Refused> {
        self.look_at_itself()?;
        let exists = |name: &str| match self.path.join(name).symlink_metadata() {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(storage(&error)),
        };
        Ok(Plan {
            name: name::free(name, taken, exists)?,
            digest: raw_digest(bytes),
            bytes: size(bytes),
        })
    }

    /// Writes a planned file and reads it back.
    ///
    /// # Errors
    ///
    /// Whether the file may be there, and why.
    pub fn write(&self, plan: &Plan, bytes: &[u8]) -> Result<Written, Unwritten> {
        name::check(&plan.name).map_err(Unwritten::Not)?;
        if raw_digest(bytes) != plan.digest || size(bytes) != plan.bytes {
            return Err(Unwritten::Not(Refused::new("output_changed", &plan.name)));
        }
        self.look_at_itself().map_err(Unwritten::Not)?;
        let place = self.path.join(&plan.name);
        self.put(plan, &place, bytes)?;
        let unsure = |error: Refused| Unwritten::Unknown(error);
        sync_folder(&self.path).map_err(|e| unsure(storage(&e)))?;
        if self.look(plan) != Found::Same {
            return Err(unsure(Refused::new("output_changed", &plan.name)));
        }
        Ok(Written {
            path: place,
            name: plan.name.clone(),
            digest: plan.digest.clone(),
            bytes: plan.bytes,
        })
    }

    /// A hard link fails when the name is taken, on every system. A disk that
    /// has none, such as exFAT, gets the file written in its place, which fails
    /// in the same way; a process that dies there leaves a part of the file.
    fn put(&self, plan: &Plan, place: &Path, bytes: &[u8]) -> Result<(), Unwritten> {
        let taken = || Refused::new("output_exists", &plan.name);
        let part = self.path.join(part_name(plan));
        let _ = std::fs::remove_file(&part);
        let made = write_new(&part, bytes);
        let linked = made.map(|()| std::fs::hard_link(&part, place));
        let _ = std::fs::remove_file(&part);
        match linked {
            Err(error) => return Err(Unwritten::Not(storage(&error))),
            Ok(Ok(())) => return Ok(()),
            Ok(Err(error)) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(Unwritten::Not(taken()));
            }
            Ok(Err(_)) => {}
        }
        write_new(place, bytes).map_err(|error| {
            if error.kind() == ErrorKind::AlreadyExists {
                Unwritten::Unknown(taken())
            } else if place.symlink_metadata().is_ok() {
                Unwritten::Unknown(storage(&error))
            } else {
                Unwritten::Not(storage(&error))
            }
        })
    }

    /// Looks what lies under the planned name, and removes the part that a
    /// dead process left. The answer proves whether a write that was cut off
    /// happened.
    #[must_use]
    pub fn look(&self, plan: &Plan) -> Found {
        if self.look_at_itself().is_err() {
            return Found::Other;
        }
        let place = self.path.join(&plan.name);
        let _ = std::fs::remove_file(self.path.join(part_name(plan)));
        match place.symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => return Found::Nothing,
            Err(_) => return Found::Other,
            Ok(_) => {}
        }
        let same = Source::open(&place).is_ok_and(|mut file| {
            file.size() == plan.bytes && file.digest().is_ok_and(|d| d == plan.digest)
        });
        if same { Found::Same } else { Found::Other }
    }
}

fn size(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
