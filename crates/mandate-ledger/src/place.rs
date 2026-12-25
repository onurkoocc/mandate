use std::path::Path;

use crate::Error;

const REMOTE: [&str; 17] = [
    "9p",
    "afpfs",
    "afs",
    "beegfs",
    "ceph",
    "cifs",
    "coda",
    "davfs",
    "gfs2",
    "glusterfs",
    "gpfs",
    "lustre",
    "ncpfs",
    "nfs",
    "ocfs2",
    "smb",
    "virtiofs",
];

fn is_remote(kind: &str) -> bool {
    kind.starts_with("fuse.") || kind == "macfuse" || kind == "webdav" || {
        let family = kind.trim_end_matches(|c: char| c.is_ascii_digit());
        REMOTE.contains(&kind) || REMOTE.contains(&family) || family == "smbfs"
    }
}

/// Refuses a folder on a network drive. The write-ahead log needs memory that
/// all processes share, so every process has to be on one machine.
pub(crate) fn refuse_network(folder: &Path) -> Result<(), Error> {
    let real = folder
        .canonicalize()
        .map_err(|error| Error::Storage(error.to_string()))?;
    match drive(&real) {
        Some(Drive::Local) => Ok(()),
        Some(Drive::Remote(kind)) => Err(Error::NetworkDrive(kind)),
        None => Err(Error::NetworkDrive("the drive is not known".to_owned())),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Drive {
    Local,
    Remote(String),
}

fn judge(kind: &str) -> Drive {
    if is_remote(kind) {
        Drive::Remote(kind.to_owned())
    } else {
        Drive::Local
    }
}

#[cfg(windows)]
fn drive(real: &Path) -> Option<Drive> {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = real.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => Some(Drive::Local),
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => Some(judge("smb")),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn drive(real: &Path) -> Option<Drive> {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    of_mountinfo(&mounts, real)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn drive(real: &Path) -> Option<Drive> {
    let mounts = std::process::Command::new("/sbin/mount").output().ok()?;
    of_mount(&String::from_utf8_lossy(&mounts.stdout), real)
}

#[cfg(any(test, target_os = "linux"))]
fn of_mountinfo(mounts: &str, real: &Path) -> Option<Drive> {
    let unescaped = |text: &str| {
        text.replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\")
    };
    let mounts = mounts.lines().filter_map(|line| {
        let (left, right) = line.split_once(" - ")?;
        let at = unescaped(left.split(' ').nth(4)?);
        Some((at, right.split(' ').next()?.to_owned()))
    });
    longest(mounts, real)
}

#[cfg(any(test, all(unix, not(target_os = "linux"))))]
fn of_mount(mounts: &str, real: &Path) -> Option<Drive> {
    let mounts = mounts.lines().filter_map(|line| {
        let (left, right) = line.rsplit_once(" (")?;
        let (_, at) = left.split_once(" on ")?;
        let kind = right.split([',', ')']).next()?;
        Some((at.to_owned(), kind.trim().to_owned()))
    });
    longest(mounts, real)
}

#[cfg(any(test, unix))]
fn longest(mounts: impl Iterator<Item = (String, String)>, real: &Path) -> Option<Drive> {
    let mut best: Option<(usize, String)> = None;
    for (at, kind) in mounts {
        let deep = Path::new(&at).components().count();
        if real.starts_with(&at) && best.as_ref().is_none_or(|(old, _)| deep >= *old) {
            best = Some((deep, kind));
        }
    }
    best.map(|(_, kind)| judge(&kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deepest_mount_says_what_a_folder_is_on() {
        let mounts = "1 0 0:1 / / rw - overlay overlay rw\n\
            2 1 0:2 / /home rw shared:1 - ext4 /dev/sda1 rw\n\
            3 2 0:3 / /home/a\\040b rw - nfs4 server:/share rw\n\
            4 1 0:4 / /mnt/c rw - 9p C: rw\n\
            5 1 0:5 / /mnt/s rw - fuse.sshfs host: rw\n";
        let at = |path: &str| of_mountinfo(mounts, Path::new(path));
        assert_eq!(at("/tmp"), Some(Drive::Local));
        assert_eq!(at("/home/x"), Some(Drive::Local));
        assert_eq!(at("/home/a b/x"), Some(Drive::Remote("nfs4".into())));
        assert_eq!(at("/home/a bc"), Some(Drive::Local));
        assert_eq!(at("/mnt/c/x"), Some(Drive::Remote("9p".into())));
        assert_eq!(at("/mnt/s"), Some(Drive::Remote("fuse.sshfs".into())));
        assert_eq!(of_mountinfo("", Path::new("/tmp")), None);
    }

    #[test]
    fn the_list_of_macos_is_read_too() {
        let mounts = "/dev/disk3s1 on / (apfs, sealed, local)\n\
            //made-up@server/share on /Volumes/My Share (smbfs, nodev, nosuid)\n";
        let at = |path: &str| of_mount(mounts, Path::new(path));
        assert_eq!(at("/Users/x"), Some(Drive::Local));
        assert_eq!(
            at("/Volumes/My Share/x"),
            Some(Drive::Remote("smbfs".into()))
        );
    }
}
