//! What ends the processes of an adapter when the host dies.
//!
//! Windows does this itself: an adapter runs in a job object that closes with
//! the host. Linux and macOS have nothing like it, so a small program waits
//! beside each adapter. It is the first process of the group in which the
//! adapter runs, and it holds the other end of a pipe of the host. When the
//! pipe closes, for whatever reason, it ends the whole group.
//!
//! A process that leaves the group on purpose is not found. Stopping that
//! needs the isolation of a later release.

use std::path::PathBuf;

/// How to start the program that calls [`wait`]. Windows does not use it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guard {
    /// The program, by its full path.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
}

/// Waits until the host is gone and ends the group of this process, itself
/// included.
pub fn wait() {
    #[cfg(unix)]
    {
        use nix::sys::signal::{Signal, kill};
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        let _ = kill(nix::unistd::Pid::from_raw(0), Signal::SIGKILL);
    }
}
