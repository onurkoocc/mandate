//! The Mandate compiler as a `wasm32-wasip1` command module, which the Node
//! runtime calls, in one of two modes, which the first bytes of standard
//! input choose.
//!
//! A door's call: a fresh instance for each call, given the request on
//! standard input, giving the answer on standard output. It reads standard
//! input to its end (at most one byte past
//! `mandate_doors::MAX_REQUEST_BYTES`, so that a longer request is answered
//! `too_large` without being read whole), gives the bytes to
//! `mandate_doors::answer_bytes`, writes the answer, and returns. It reads no
//! argument, environment variable, clock or file, and writes nothing to
//! standard error: everything it says is the answer. What a request and an
//! answer are is `mandate_doors`'s to say.
//!
//! A session, when standard input begins with the frame `mandate-session/1`
//! ([`session`]): the native command line, `mandate <args>`, run inside the
//! module, which reads and writes files, the standard streams and the clock
//! only by asking the host over the standard streams. It is what the Node
//! command line (`bridge/src/cli.ts`) runs for every command but those that
//! control a run.

mod session;

use std::io::{BufRead, Read, Write};
use std::process::ExitCode;

use mandate_doors::{ErrorKind, MAX_REQUEST_BYTES, Refusal, answer_bytes, written};

// The process's standard streams, which a session speaks to the host over.
// They are named in this file alone: a binary's `main.rs` is not library code
// to the ambient-authority scan (mandate-testkit, tests/authority.rs).

/// Standard input, from which a session reads the host's answers.
pub(crate) fn host_input() -> impl BufRead {
    std::io::stdin().lock()
}

/// Standard output, on which a session writes its requests to the host.
pub(crate) fn host_output() -> impl Write {
    std::io::stdout().lock()
}

/// Standard error, on which a session writes what the command says there.
pub(crate) fn host_errors() -> impl Write {
    std::io::stderr().lock()
}

/// Answers the request on standard input, or runs the session it starts;
/// a door's call fails only when the answer cannot be written.
fn main() -> ExitCode {
    let mut input = std::io::stdin().lock();
    if input
        .fill_buf()
        .is_ok_and(|first| first.starts_with(session::START))
    {
        drop(input);
        return ExitCode::from(session::run());
    }
    let most = u64::try_from(MAX_REQUEST_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut request = Vec::new();
    let answer = match input.take(most).read_to_end(&mut request) {
        Ok(_) => answer_bytes(&request),
        Err(_) => written(Err(Refusal::new(
            ErrorKind::BadRequest,
            "the request could not be read",
        ))),
    };
    let mut out = std::io::stdout().lock();
    match out.write_all(answer.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
