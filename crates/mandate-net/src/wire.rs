use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustls::{ClientConnection, StreamOwned};
use ureq::Error;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport,
};

use crate::outcome::{Kind, Trace};

pub(crate) type Stop = (Kind, &'static str);

pub(crate) fn refused(name: &'static str) -> Stop {
    (Kind::Refused, name)
}

pub(crate) fn lost(name: &'static str) -> Stop {
    (Kind::Lost, name)
}

const YEAR: Duration = Duration::from_secs(365 * 24 * 60 * 60);

pub(crate) fn after(time: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(time.min(YEAR)).unwrap_or(now)
}

#[derive(Debug, Default)]
pub(crate) struct Tally {
    sent: AtomicBool,
    late: AtomicBool,
    out: AtomicU64,
    back: AtomicU64,
}

impl Tally {
    pub(crate) fn is_sent(&self) -> bool {
        self.sent.load(Relaxed)
    }

    pub(crate) fn is_late(&self) -> bool {
        self.late.load(Relaxed)
    }

    pub(crate) fn tell(&self, trace: &mut Trace) {
        trace.sent = self.is_sent();
        trace.bytes_out = self.out.load(Relaxed);
        trace.bytes_in = self.back.load(Relaxed);
    }
}

fn count(sum: &AtomicU64, amount: usize) {
    let _ = sum.fetch_add(u64::try_from(amount).unwrap_or(u64::MAX), Relaxed);
}

#[derive(Debug)]
pub(crate) struct Timed {
    tcp: TcpStream,
    until: Instant,
    tally: Arc<Tally>,
}

impl Timed {
    pub(crate) fn new(tcp: TcpStream, until: Instant, tally: Arc<Tally>) -> Timed {
        Timed { tcp, until, tally }
    }

    fn left(&self) -> io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(self.late());
        }
        Ok(left)
    }

    fn late(&self) -> io::Error {
        self.tally.late.store(true, Relaxed);
        ErrorKind::TimedOut.into()
    }

    fn within(
        &mut self,
        mut act: impl FnMut(&mut TcpStream, Duration) -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            let left = self.left()?;
            match act(&mut self.tcp, left) {
                Err(error) => match error.kind() {
                    ErrorKind::Interrupted => {}
                    ErrorKind::WouldBlock | ErrorKind::TimedOut => return Err(self.late()),
                    _ => return Err(error),
                },
                done => return done,
            }
        }
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let amount = self.within(|tcp, left| {
            tcp.set_read_timeout(Some(left))?;
            tcp.read(buf)
        })?;
        count(&self.tally.back, amount);
        Ok(amount)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let amount = self.within(|tcp, left| {
            tcp.set_write_timeout(Some(left))?;
            tcp.write(buf)
        })?;
        count(&self.tally.out, amount);
        Ok(amount)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

#[derive(Debug)]
pub(crate) enum Line {
    Plain(Timed),
    Tls(Box<StreamOwned<ClientConnection, Timed>>),
}

impl Line {
    fn timed(&mut self) -> &mut Timed {
        match self {
            Line::Plain(timed) => timed,
            Line::Tls(tls) => &mut tls.sock,
        }
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Line::Plain(timed) => timed.write_all(bytes),
            Line::Tls(tls) => {
                tls.write_all(bytes)?;
                tls.flush()
            }
        }
    }

    fn get(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Line::Plain(timed) => timed.read(buf),
            Line::Tls(tls) => tls.read(buf),
        }
    }
}

pub(crate) struct Wire {
    line: Line,
    buffers: LazyBuffers,
    tally: Arc<Tally>,
}

const BUFFER: usize = 128 * 1024;

impl Wire {
    pub(crate) fn new(mut line: Line, until: Instant, tally: Arc<Tally>) -> Wire {
        line.timed().until = until;
        Wire {
            line,
            buffers: LazyBuffers::new(BUFFER, BUFFER),
            tally,
        }
    }
}

impl std::fmt::Debug for Wire {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Wire")
    }
}

fn broken(_: io::Error) -> Error {
    io::Error::other("the connection broke").into()
}

impl Transport for Wire {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, _: NextTimeout) -> Result<(), Error> {
        let bytes = self.buffers.output().get(..amount).unwrap_or_default();
        if !bytes.is_empty() {
            self.tally.sent.store(true, Relaxed);
            self.line.put(bytes).map_err(broken)?;
        }
        Ok(())
    }

    fn await_input(&mut self, _: NextTimeout) -> Result<bool, Error> {
        let space = self.buffers.input_append_buf();
        let amount = self.line.get(space).map_err(broken)?;
        self.buffers.input_appended(amount);
        Ok(amount > 0)
    }

    fn is_open(&mut self) -> bool {
        true
    }

    fn is_tls(&self) -> bool {
        matches!(self.line, Line::Tls(_))
    }
}

#[derive(Debug)]
pub(crate) struct Once(Mutex<Option<Wire>>);

impl Once {
    pub(crate) fn of(wire: Wire) -> Once {
        Once(Mutex::new(Some(wire)))
    }
}

impl Connector for Once {
    type Out = Wire;

    fn connect(&self, _: &ConnectionDetails, _: Option<()>) -> Result<Option<Wire>, Error> {
        let mut wire = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        wire.take().map(Some).ok_or(Error::ConnectionFailed)
    }
}

#[derive(Debug)]
pub(crate) struct Nowhere;

impl Resolver for Nowhere {
    fn resolve(&self, _: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        Ok(self.empty())
    }
}
