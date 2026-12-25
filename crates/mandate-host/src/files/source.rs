use std::fs::{File, Metadata, OpenOptions};
use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom, Write};
use std::path::Path;

use mandate_lang::canonical::Digest;
use sha2::{Digest as _, Sha256};

use super::resolved;
use crate::Refused;

/// A file that was looked at and is held open.
pub(crate) struct Source {
    file: File,
    name: String,
    before: Stamp,
    #[cfg(windows)]
    _held: File,
}

#[derive(PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    changed: (i64, i64),
}

impl Stamp {
    fn of(metadata: &Metadata) -> Stamp {
        Stamp {
            size: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            changed: {
                use std::os::unix::fs::MetadataExt as _;
                (metadata.ctime(), metadata.ctime_nsec())
            },
        }
    }
}

fn look(metadata: &Metadata, name: &str) -> Result<(), Refused> {
    let kind = metadata.file_type();
    let reason = if kind.is_symlink() {
        "link"
    } else if kind.is_dir() {
        "wrong_input"
    } else if !kind.is_file() {
        "device"
    } else {
        return Ok(());
    };
    Err(Refused::new(reason, name))
}

fn failed(error: &std::io::Error, name: &str) -> Refused {
    let reason = match (error.kind(), error.raw_os_error()) {
        (ErrorKind::NotFound, _) => "missing_input",
        #[cfg(unix)]
        (_, Some(nix::libc::ELOOP)) => "link",
        #[cfg(windows)]
        (_, Some(32 | 33)) => "input_in_use",
        _ => "unreadable",
    };
    Refused::new(reason, name)
}

#[cfg(unix)]
fn open_plain(path: &Path) -> std::io::Result<File> {
    use nix::libc::{O_NOCTTY, O_NOFOLLOW, O_NONBLOCK};
    use std::os::unix::fs::OpenOptionsExt as _;
    OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK | O_NOCTTY)
        .open(path)
}

#[cfg(windows)]
fn open_plain(path: &Path, itself: bool) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(if itself {
            FILE_FLAG_OPEN_REPARSE_POINT
        } else {
            0
        })
        .open(path)
}

impl Source {
    pub(crate) fn open(path: &Path) -> Result<Source, Refused> {
        let (real, name) = resolved(path)?;
        #[cfg(windows)]
        if super::name::is_device(&name) || name.contains(':') {
            return Err(Refused::new("device", name));
        }
        let failed = |error: std::io::Error| failed(&error, &name);
        look(&real.symlink_metadata().map_err(failed)?, &name)?;

        #[cfg(unix)]
        let file = open_plain(&real).map_err(failed)?;
        #[cfg(windows)]
        let (file, held) = {
            let held = open_plain(&real, true).map_err(failed)?;
            look(&held.metadata().map_err(failed)?, &name)?;
            (open_plain(&real, false).map_err(failed)?, held)
        };

        let metadata = file.metadata().map_err(failed)?;
        look(&metadata, &name)?;
        Ok(Source {
            file,
            before: Stamp::of(&metadata),
            name,
            #[cfg(windows)]
            _held: held,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn size(&self) -> u64 {
        self.before.size
    }

    /// Copies the file into `out`, and reads it a second time to see that
    /// nobody changed it meanwhile.
    pub(crate) fn copy(&mut self, out: &mut impl Write) -> Result<Digest, Refused> {
        let first = self.pass(out)?;
        let again = self
            .file
            .seek(SeekFrom::Start(0))
            .map_err(|e| failed(&e, &self.name))
            .and_then(|_| self.pass(&mut std::io::sink()))?;
        let after = self.file.metadata().map_err(|e| failed(&e, &self.name))?;
        if first != again || Stamp::of(&after) != self.before {
            return Err(self.changed());
        }
        Ok(first)
    }

    /// The digest of the file, and its bytes.
    pub(crate) fn read(&mut self) -> Result<(Digest, Vec<u8>), Refused> {
        let mut bytes = Vec::new();
        let digest = self.pass(&mut bytes)?;
        Ok((digest, bytes))
    }

    /// The digest of the file.
    pub(crate) fn digest(&mut self) -> Result<Digest, Refused> {
        self.pass(&mut std::io::sink())
    }

    fn changed(&self) -> Refused {
        Refused::new("input_changed", &self.name)
    }

    fn pass(&mut self, out: &mut impl Write) -> Result<Digest, Refused> {
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 1 << 16];
        let mut left = self.before.size;
        loop {
            let n = match self.file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(failed(&error, &self.name)),
            };
            let bytes = buffer.get(..n).unwrap_or_default();
            left = u64::try_from(n)
                .ok()
                .and_then(|n| left.checked_sub(n))
                .ok_or_else(|| self.changed())?;
            hash.update(bytes);
            out.write_all(bytes)
                .map_err(|e| Refused::new("storage", e.to_string()))?;
        }
        if left > 0 {
            return Err(self.changed());
        }
        digest(hash).ok_or_else(|| self.changed())
    }
}

fn digest(hash: Sha256) -> Option<Digest> {
    let mut text = String::from("sha256:");
    for byte in hash.finalize() {
        for half in [byte >> 4, byte & 15] {
            text.extend(char::from_digit(u32::from(half), 16));
        }
    }
    Digest::parse(&text)
}
