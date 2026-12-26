use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use mandate_lang::check::{Checked, Shape};
use mandate_lang::ir::{Class, Program};
use mandate_runtime::{Json, Value};

use super::walk::{Eval, Halt};
use super::{answers, files};
use crate::seam::{Approval, Ask, Core, Ended, Infer, Judged, Proof, Read, Stop, Verdict};

/// A program may call through all of its definitions, each as deep as the
/// format allows. A thread of its own gives the walk the room for that. Only
/// what is used of it is ever taken from the computer.
const STACK: usize = 1 << 30;

/// What the walk asks the core for.
pub(super) enum Need {
    Read {
        command: String,
        adapter: &'static str,
        operation: String,
        params: Json,
        columns: Option<Json>,
        class: Class,
        fit: files::Reader,
    },
    Infer {
        command: String,
        step: String,
        prompt: String,
        schema: Json,
        give: Vec<Value>,
        class: Class,
        shape: Shape,
    },
    Ask(Vec<Ask>),
    Prove(String, Vec<Proof>),
    Approve(Approval),
    Judged(Vec<Judged>),
}

pub(super) enum Given {
    Value(Value),
    Values(Vec<Value>),
    Rows(Vec<Result<Value, String>>),
    Proved(Vec<String>),
    Verdict(Verdict),
    Heard,
}

/// The way from the thread of the walk to that of the core. One of them
/// always waits for the other.
pub(super) struct Line {
    needs: Sender<Need>,
    given: Receiver<Result<Given, Stop>>,
}

impl Line {
    pub(super) fn ask(&self, need: Need) -> Result<Given, Halt> {
        let lost = |_| Halt::from(Stop::fault("internal"));
        self.needs.send(need).map_err(|e| lost(e.to_string()))?;
        let given = self.given.recv().map_err(|e| lost(e.to_string()))?;
        given.map_err(Halt::from)
    }
}

fn builder() -> thread::Builder {
    thread::Builder::new()
        .name("mandate-eval".to_owned())
        .stack_size(STACK)
}

/// Does something with room for the deepest program; `None` when the computer
/// has no room for the thread.
pub(super) fn deep<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    thread::scope(|scope| {
        let worker = builder().spawn_scoped(scope, work).ok()?;
        match worker.join() {
            Ok(done) => Some(done),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// Walks in a thread with room, while this one serves it from the core.
pub(super) fn between(
    program: &Program,
    checked: &Checked,
    core: &mut dyn Core,
    walk: impl FnOnce(Line) -> Result<Ended, Stop> + Send,
) -> Result<Ended, Stop> {
    thread::scope(|scope| {
        let (needs, asked) = channel();
        let (give, given) = channel();
        let line = Line { needs, given };
        let Ok(worker) = builder().spawn_scoped(scope, move || walk(line)) else {
            return Err(Stop::fault("no_memory"));
        };
        while let Ok(need) = asked.recv() {
            if give.send(serve(program, checked, core, &need)).is_err() {
                break;
            }
        }
        drop(give);
        match worker.join() {
            Ok(ended) => ended,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

fn serve(
    program: &Program,
    checked: &Checked,
    core: &mut dyn Core,
    need: &Need,
) -> Result<Given, Stop> {
    let fitted = |work: &(dyn Fn(&mut Eval<'_>) -> Result<Value, String> + Sync)| {
        deep(|| work(&mut Eval::new(program, Some(checked), None)))
            .unwrap_or_else(|| Err("no_memory".to_owned()))
    };
    match need {
        Need::Read {
            command,
            adapter,
            operation,
            params,
            columns,
            class,
            fit,
        } => core
            .read(&Read {
                command,
                adapter,
                operation,
                params: params.clone(),
                columns: columns.as_ref(),
                class: *class,
                fit: &|bytes| fitted(&|eval| files::read(eval, fit, bytes)),
            })
            .map(Given::Value),
        Need::Infer {
            command,
            step,
            prompt,
            schema,
            give,
            class,
            shape,
        } => core
            .infer(&Infer {
                command,
                step,
                prompt,
                schema: schema.clone(),
                give: give.clone(),
                class: *class,
                fit: &|bytes| fitted(&|eval| answers::read(eval, shape, bytes)),
            })
            .map(Given::Rows),
        Need::Ask(asks) => core.ask(asks).map(Given::Values),
        Need::Prove(command, proofs) => core.prove(command, proofs).map(Given::Proved),
        Need::Approve(approval) => core.approve(approval).map(Given::Verdict),
        Need::Judged(pairs) => {
            core.judged(pairs);
            Ok(Given::Heard)
        }
    }
}
