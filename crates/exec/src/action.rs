use std::{
    io::{self, ErrorKind, Read},
    path::Path,
    process::{Command as Process, ExitStatus, Stdio},
    thread,
};

use blake3::Hash;
use crossbeam_channel::{Receiver, Sender};
use raddle_model::{Build, Command, TaskId, TaskSpec};
use raddle_plan::NodeId;

use super::{ActionError, Outcome, TaskFailure, fingerprint, history::Record};

const BUFFER: usize = 8192;

#[derive(Clone, Copy)]
pub struct Job<'a> {
    pub(super) node: NodeId,
    pub(super) task: TaskId,
    pub(super) command: &'a Command,
    pub(super) previous: Option<Record>,
    pub(super) rerun: bool,
}

#[derive(Clone, Copy)]
pub struct Pipes<'p, 'a> {
    pub(super) messages: &'p Sender<Message<'a>>,
    pub(super) recycled: &'p Receiver<Vec<u8>>,
}

pub enum Message<'a> {
    Output(Chunk),
    Done(Done<'a>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
}

pub struct Chunk {
    pub(super) node: NodeId,
    pub(super) stream: Stream,
    pub(super) bytes: Vec<u8>,
}

pub struct Done<'a> {
    pub(super) node: NodeId,
    pub(super) result: Result<Execution, TaskFailure<'a>>,
}

pub struct Execution {
    pub(super) outcome: Outcome,
    pub(super) record: Record,
}

enum Check {
    UpToDate(Record),
    Stale(Hash),
}

pub fn run<'a>(build: &'a Build, job: Job, pipes: Pipes<'_, 'a>) -> Done<'a> {
    let Job {
        node,
        task,
        command,
        previous,
        rerun,
    } = job;
    let spec = build.tasks().spec(task);
    let dir = build.projects().dir(build.tasks().project(task));
    let result = check(dir, spec, command, previous.filter(|_| !rerun))
        .and_then(|check| match check {
            Check::UpToDate(record) => Ok(Execution {
                outcome: Outcome::UpToDate,
                record,
            }),
            Check::Stale(inputs) => {
                spawn(dir, command, node, pipes).and_then(|status| record(dir, spec, command, inputs, status))
            }
        })
        .map_err(|cause| TaskFailure {
            task: build.tasks().path(task),
            cause,
        });
    Done { node, result }
}

pub fn panicked<'a>(build: &'a Build, job: Job) -> Done<'a> {
    Done {
        node: job.node,
        result: Err(TaskFailure {
            task: build.tasks().path(job.task),
            cause: ActionError::Panic,
        }),
    }
}

fn check(dir: &Path, spec: &TaskSpec, command: &Command, previous: Option<Record>) -> Result<Check, ActionError> {
    let inputs = fingerprint::inputs(dir, spec, command)?;
    Ok(match previous {
        Some(record)
            if !spec.outputs().is_empty()
                && record.inputs == *inputs.as_bytes()
                && record.outputs == *fingerprint::outputs(dir, spec)?.as_bytes() =>
        {
            Check::UpToDate(record)
        }
        _ => Check::Stale(inputs),
    })
}

fn spawn(dir: &Path, command: &Command, node: NodeId, pipes: Pipes<'_, '_>) -> Result<ExitStatus, ActionError> {
    let program = || command.to_string();
    let mut child = Process::from(command)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| ActionError::Start {
            program: program(),
            source,
        })?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    thread::scope(|scope| {
        let stdout = stdout.map(|reader| scope.spawn(move || pump(reader, Stream::Out, node, pipes)));
        let stderr = stderr.map(|reader| scope.spawn(move || pump(reader, Stream::Err, node, pipes)));
        [stdout, stderr]
            .into_iter()
            .flatten()
            .try_for_each(|pump| pump.join().unwrap_or_else(|_| Err(ErrorKind::BrokenPipe.into())))
    })
    .and_then(|()| child.wait())
    .map_err(|source| ActionError::Output {
        program: program(),
        source,
    })
}

fn pump(mut reader: impl Read, stream: Stream, node: NodeId, pipes: Pipes<'_, '_>) -> io::Result<()> {
    loop {
        let mut bytes = pipes.recycled.try_recv().unwrap_or_else(|_| Vec::with_capacity(BUFFER));
        bytes.resize(BUFFER, 0);
        let read = read(&mut reader, &mut bytes)?;
        if read == 0 {
            return Ok(());
        }
        bytes.truncate(read);
        if pipes
            .messages
            .send(Message::Output(Chunk { node, stream, bytes }))
            .is_err()
        {
            return Ok(());
        }
    }
}

fn read(reader: &mut impl Read, bytes: &mut [u8]) -> io::Result<usize> {
    loop {
        match reader.read(bytes) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            read => return read,
        }
    }
}

fn record(
    dir: &Path,
    spec: &TaskSpec,
    command: &Command,
    inputs: Hash,
    status: ExitStatus,
) -> Result<Execution, ActionError> {
    if !status.success() {
        return Err(ActionError::Exit {
            program: command.to_string(),
            code: status.code().unwrap_or(-1),
        });
    }
    Ok(Execution {
        outcome: Outcome::Executed,
        record: Record {
            inputs: *inputs.as_bytes(),
            outputs: *fingerprint::outputs(dir, spec)?.as_bytes(),
        },
    })
}
