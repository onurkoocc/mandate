use std::io;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use crate::guard::Guard;

/// An adapter with every process that it starts.
pub(super) struct Tree {
    #[cfg(unix)]
    adapter: std::process::Child,
    /// The first process of the group, until the group is ended. Its number is
    /// the group's, and is free for others once it is waited for.
    #[cfg(unix)]
    guard: Option<std::process::Child>,
    #[cfg(windows)]
    adapter: Box<dyn process_wrap::std::ChildWrapper>,
}

#[cfg(unix)]
impl Tree {
    pub(super) fn start(mut command: Command, guard: &Guard) -> io::Result<Tree> {
        use std::os::unix::process::CommandExt as _;
        let mut guard = Command::new(&guard.program)
            .args(&guard.args)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        let adapter = i32::try_from(guard.id())
            .map_err(io::Error::other)
            .and_then(|group| spawn(command.process_group(group)));
        match adapter {
            Ok(adapter) => Ok(Tree {
                adapter,
                guard: Some(guard),
            }),
            Err(error) => {
                let _ = guard.kill();
                let _ = guard.wait();
                Err(error)
            }
        }
    }

    pub(super) fn pipes(&mut self) -> Option<(ChildStdin, ChildStdout)> {
        Some((self.adapter.stdin.take()?, self.adapter.stdout.take()?))
    }

    pub(super) fn end(&mut self) {
        use nix::sys::signal::{Signal, killpg};
        let Some(mut guard) = self.guard.take() else {
            return;
        };
        if let Ok(group) = i32::try_from(guard.id()) {
            let _ = killpg(nix::unistd::Pid::from_raw(group), Signal::SIGKILL);
        }
        let _ = self.adapter.kill();
        let _ = guard.kill();
        let _ = self.adapter.wait();
        let _ = guard.wait();
    }
}

/// A program that was just written cannot be started while another thread's
/// new process still has a copy of the handle it was written with. That ends
/// within moments.
#[cfg(unix)]
fn spawn(command: &mut Command) -> io::Result<std::process::Child> {
    for _ in 0..50 {
        match command.spawn() {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            other => return other,
        }
    }
    command.spawn()
}

#[cfg(windows)]
impl Tree {
    pub(super) fn start(command: Command, _: &Guard) -> io::Result<Tree> {
        use process_wrap::std::{CommandWrap, CreationFlags, JobObject, KillOnDrop};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = CommandWrap::from(command);
        command
            .wrap(CreationFlags(CREATE_NO_WINDOW))
            .wrap(KillOnDrop)
            .wrap(JobObject);
        command.spawn().map(|adapter| Tree { adapter })
    }

    pub(super) fn pipes(&mut self) -> Option<(ChildStdin, ChildStdout)> {
        Some((self.adapter.stdin().take()?, self.adapter.stdout().take()?))
    }

    pub(super) fn end(&mut self) {
        let _ = self.adapter.start_kill();
        let _ = self.adapter.wait();
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        self.end();
    }
}

pub(super) fn piped(command: &mut Command) {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
}
