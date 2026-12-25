use std::io::{Read as _, Write as _};
use std::process::{ChildStdin, ChildStdout, Command};
use std::sync::mpsc::{
    Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, channel, sync_channel,
};
use std::time::{Duration, Instant};

use mandate_runtime::Json;

use super::tree::Tree;
use crate::guard::Guard;

const GRACE: Duration = Duration::from_secs(2);
const CHUNK: usize = 8 * 1024;
const WAITING_CHUNKS: usize = 16;

enum Event {
    Read(Vec<u8>),
    ReadEnd,
    Wrote,
    WriteFailed { some_left: bool },
}

/// Why no answer came, and whether a byte of the request may have left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Broken {
    pub(super) some_left: bool,
    pub(super) reason: &'static str,
}

/// The lines between the host and one process. After a [`Broken`] the process
/// is ended, and nothing is sent any more.
pub(super) struct Wire {
    tree: Tree,
    lines: Option<Sender<Vec<u8>>>,
    events: Receiver<Event>,
    open: bool,
}

fn write(mut to: ChildStdin, lines: &Receiver<Vec<u8>>, events: &SyncSender<Event>) {
    for line in lines {
        let mut some_left = false;
        let first = line.len().min(1);
        let (head, tail) = line.split_at_checked(first).unwrap_or_default();
        let written = to
            .write_all(head)
            .and_then(|()| {
                some_left = true;
                to.write_all(tail)
            })
            .and_then(|()| to.flush());
        let event = match written {
            Ok(()) => Event::Wrote,
            Err(_) => Event::WriteFailed { some_left },
        };
        let failed = !matches!(event, Event::Wrote);
        if events.send(event).is_err() || failed {
            return;
        }
    }
}

fn read(mut from: ChildStdout, events: &SyncSender<Event>) {
    let mut buffer = [0u8; CHUNK];
    loop {
        let event = match from.read(&mut buffer) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Ok(n) if n > 0 => Event::Read(buffer.get(..n).unwrap_or_default().to_vec()),
            _ => Event::ReadEnd,
        };
        let end = matches!(event, Event::ReadEnd);
        if events.send(event).is_err() || end {
            return;
        }
    }
}

impl Wire {
    pub(super) fn start(mut command: Command, guard: &Guard) -> std::io::Result<Wire> {
        super::tree::piped(&mut command);
        let mut tree = Tree::start(command, guard)?;
        let (to, from) = tree
            .pipes()
            .ok_or_else(|| std::io::Error::other("no pipes"))?;
        let (lines, waiting) = channel();
        let (events, received) = sync_channel(WAITING_CHUNKS);
        let answers = events.clone();
        let threads = std::thread::Builder::new();
        threads.spawn(move || write(to, &waiting, &events))?;
        std::thread::Builder::new().spawn(move || read(from, &answers))?;
        Ok(Wire {
            tree,
            lines: Some(lines),
            events: received,
            open: true,
        })
    }

    /// Sends one line and waits for the message that `answer` accepts. It gets
    /// each message, and gives `None` for one that is not the answer.
    pub(super) fn ask<T>(
        &mut self,
        line: Vec<u8>,
        time: Duration,
        most_bytes: u64,
        answer: impl Fn(Json) -> Result<Option<T>, &'static str>,
    ) -> Result<T, Broken> {
        let not_sent = |reason| Broken {
            some_left: false,
            reason,
        };
        if !self.open {
            return Err(not_sent("adapter_closed"));
        }
        match self.events.try_recv() {
            Err(TryRecvError::Empty) => {}
            Ok(Event::Read(_)) => return Err(self.close(not_sent("adapter_protocol"))),
            _ => return Err(self.close(not_sent("adapter_closed"))),
        }
        let sent = self.lines.as_ref().is_some_and(|to| to.send(line).is_ok());
        if !sent {
            return Err(self.close(not_sent("adapter_closed")));
        }

        let end = Instant::now().checked_add(time);
        let mut wrote = false;
        let mut found = None;
        let mut held = Vec::new();
        let mut left = most_bytes;
        let reason = loop {
            if wrote && let Some(found) = found.take() {
                if held.is_empty() {
                    return Ok(found);
                }
                break "adapter_protocol";
            }
            let wait = end.map_or(time, |end| end.saturating_duration_since(Instant::now()));
            if wait.is_zero() {
                break "adapter_time";
            }
            match self.events.recv_timeout(wait) {
                Ok(Event::Wrote) => wrote = true,
                Ok(Event::WriteFailed { some_left }) => {
                    return Err(self.close(Broken {
                        some_left,
                        reason: "adapter_closed",
                    }));
                }
                Ok(Event::ReadEnd) if found.is_some() && !wrote => self.open = false,
                Ok(Event::ReadEnd) | Err(RecvTimeoutError::Disconnected) => break "adapter_closed",
                Err(RecvTimeoutError::Timeout) => break "adapter_time",
                Ok(Event::Read(bytes)) => {
                    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                    match left.checked_sub(size) {
                        Some(rest) => left = rest,
                        None => break "adapter_output",
                    }
                    match messages(&mut held, &bytes, &answer, &mut found) {
                        Ok(()) => {}
                        Err(reason) => break reason,
                    }
                }
            }
        };
        let some_left = wrote || self.end_of_write();
        Err(self.close(Broken { some_left, reason }))
    }

    /// Ends the process and hears from the writer how far it came. When it
    /// does not say, a byte may have left.
    fn end_of_write(&mut self) -> bool {
        self.tree.end();
        let end = Instant::now().checked_add(GRACE);
        loop {
            let wait = end.map_or(GRACE, |end| end.saturating_duration_since(Instant::now()));
            match self.events.recv_timeout(wait) {
                Ok(Event::WriteFailed { some_left }) => return some_left,
                Ok(Event::Read(_) | Event::ReadEnd) if !wait.is_zero() => {}
                _ => return true,
            }
        }
    }

    fn close(&mut self, broken: Broken) -> Broken {
        self.open = false;
        self.lines = None;
        self.tree.end();
        broken
    }
}

/// Takes in `bytes`, which follow the unfinished line in `held`.
pub(super) fn messages<T>(
    held: &mut Vec<u8>,
    mut bytes: &[u8],
    answer: impl Fn(Json) -> Result<Option<T>, &'static str>,
    found: &mut Option<T>,
) -> Result<(), &'static str> {
    while let Some(end) = bytes.iter().position(|b| *b == b'\n') {
        let (last, rest) = bytes.split_at_checked(end).unwrap_or_default();
        held.extend_from_slice(last);
        bytes = rest.strip_prefix(b"\n").unwrap_or_default();
        let line = std::mem::take(held);
        let json = Json::read_outside(line.trim_ascii()).map_err(|_| "adapter_protocol")?;
        if let Some(one) = answer(json)? {
            if found.is_some() {
                return Err("adapter_protocol");
            }
            *found = Some(one);
        }
    }
    held.extend_from_slice(bytes);
    Ok(())
}

impl Drop for Wire {
    /// Closes the adapter's input, waits a moment for its end, and ends
    /// whatever is left of it.
    fn drop(&mut self) {
        self.lines = None;
        if self.open {
            let end = Instant::now().checked_add(GRACE);
            loop {
                let wait = end.map_or(GRACE, |end| end.saturating_duration_since(Instant::now()));
                match self.events.recv_timeout(wait) {
                    Ok(Event::Read(_)) if !wait.is_zero() => {}
                    _ => break,
                }
            }
        }
        self.tree.end();
    }
}
