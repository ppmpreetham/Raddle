use std::{
    io::{self, ErrorKind, Read},
    path::Path,
    process::{Command as Process, ExitStatus, Stdio},
    thread::{self, ScopedJoinHandle},
    time::Duration,
};

use blake3::Hash;
use command_group::CommandGroup;
use crossbeam_channel::{Receiver, Sender};
use parking_lot::Mutex;
use raddle_deps::Session;
use raddle_model::{Action, Build, Command, Path as TaskPath, TaskId, TaskSpec};
use raddle_plan::NodeId;
use wait_timeout::ChildExt;

use super::{
    ActionError, Outcome, TaskFailure, cache,
    config::BUFFER,
    fingerprint,
    history::{Entry, Files, Record},
    operations,
};

#[derive(Clone, Copy)]
pub struct Job<'a> {
    pub(super) node: NodeId,
    pub(super) task: TaskId,
    pub(super) action: &'a Action,
    pub(super) previous: Option<&'a Record>,
    pub(super) rerun: bool,
}

#[derive(Clone, Copy)]
pub struct Shared<'p, 'a> {
    pub(super) messages: &'p Sender<Message<'a>>,
    pub(super) recycled: &'p Receiver<Vec<u8>>,
    pub(super) files: &'p Mutex<Files>,
    pub(super) session: &'p Session,
    pub(super) cache: Option<&'p Path>,
    pub(super) state: &'p Path,
}

pub enum Message<'a> {
    Output(Chunk),
    Timeout(NodeId),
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
    pub(super) entry: Entry,
}

enum Check {
    NoSource,
    UpToDate,
    Stale(Hash),
}

struct TaskRun<'a> {
    node: NodeId,
    task: &'a TaskPath,
    dir: &'a Path,
    spec: &'a TaskSpec,
    action: &'a Action,
    build: &'a Build,
    session: &'a Session,
}

pub fn run<'a>(build: &'a Build, job: Job, shared: Shared<'_, 'a>) -> Done<'a> {
    let Job {
        node,
        task,
        action,
        previous,
        rerun,
    } = job;
    let tasks = build.tasks();
    let run = TaskRun {
        node,
        task: tasks.path(task),
        dir: build.projects().dir(tasks.project(task)),
        spec: tasks.spec(task),
        action,
        build,
        session: shared.session,
    };
    let result = check(&run, previous.filter(|_| !rerun), shared.files)
        .and_then(|check| match check {
            Check::NoSource => fingerprint::clean(run.dir, previous).map(|cleaned| Execution {
                outcome: if cleaned { Outcome::Executed } else { Outcome::NoSource },
                entry: Entry::Forgotten,
            }),
            Check::UpToDate => Ok(Execution {
                outcome: Outcome::UpToDate,
                entry: Entry::Kept,
            }),
            Check::Stale(inputs) => stale(&run, inputs, rerun, shared),
        })
        .map_err(|cause| TaskFailure {
            task: tasks.path(task),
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

fn check(run: &TaskRun, previous: Option<&Record>, files: &Mutex<Files>) -> Result<Check, ActionError> {
    let TaskRun {
        dir,
        spec,
        action,
        build,
        session,
        ..
    } = *run;
    if spec.sources().next().is_some()
        && fingerprint::is_empty(fingerprint::roots((build, session), dir, spec.sources())?)?
    {
        return Ok(Check::NoSource);
    }
    let inputs = fingerprint::inputs((build, session), dir, spec, action, files)?;
    Ok(match previous {
        Some(record)
            if spec.outputs().next().is_some()
                && record.inputs == *inputs.as_bytes()
                && record.outputs == *fingerprint::outputs(dir, spec, files)?.hash.as_bytes() =>
        {
            Check::UpToDate
        }
        _ => Check::Stale(inputs),
    })
}

fn stale(run: &TaskRun, inputs: Hash, rerun: bool, shared: Shared<'_, '_>) -> Result<Execution, ActionError> {
    let TaskRun {
        task,
        dir,
        spec,
        build,
        session,
        ..
    } = *run;
    let cache = shared
        .cache
        .filter(|_| spec.cacheable() && spec.outputs().next().is_some());
    let key = cache::key(inputs);
    if let Some(cache) = cache
        && !rerun
        && cache::load(cache, key, shared.state, dir, spec.outputs(), task)?
    {
        return record(run, inputs, Outcome::FromCache, shared.files);
    }
    let did_work = match run.action {
        Action::Exec(command) => succeeded(command, spawn(dir, command, spec.timeout(), run.node, shared)?)?,
        Action::Delete(paths) => operations::delete(dir, paths)?,
        Action::Clean(target) => operations::delete(dir, build.tasks().spec(*target).outputs())?,
        Action::Copy { from, into } => operations::copy(dir, fingerprint::roots((build, session), dir, from)?, into)?,
        Action::Zip { from, archive } => {
            operations::zip(dir, fingerprint::roots((build, session), dir, from)?, archive)?
        }
    };
    let outcome = if did_work { Outcome::Executed } else { Outcome::UpToDate };
    let execution = record(run, inputs, outcome, shared.files)?;
    if let (Some(cache), Entry::Stored(record)) = (cache, &execution.entry) {
        cache::store(cache, key, dir, &record.produced, task)?;
    }
    Ok(execution)
}

fn spawn(
    dir: &Path,
    command: &Command,
    timeout: Option<Duration>,
    node: NodeId,
    shared: Shared<'_, '_>,
) -> Result<ExitStatus, ActionError> {
    let program = || command.to_string();
    let mut child = Process::from(command)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .group_spawn()
        .map_err(|source| ActionError::Start {
            program: program(),
            source,
        })?;
    let (stdout, stderr) = (child.inner().stdout.take(), child.inner().stderr.take());
    let status = thread::scope(|scope| {
        let stderr = stderr.map(|reader| scope.spawn(move || pump(reader, Stream::Err, node, shared)));
        let status = match timeout {
            None => stdout
                .map_or(Ok(()), |reader| pump(reader, Stream::Out, node, shared))
                .and_then(|()| child.wait())
                .map(Some),
            Some(limit) => {
                let stdout = stdout.map(|reader| scope.spawn(move || pump(reader, Stream::Out, node, shared)));
                let status = match child.inner().wait_timeout(limit) {
                    Ok(None) => {
                        shared.messages.send(Message::Timeout(node)).unwrap_or_else(drop);
                        child.kill().and_then(|()| child.wait()).map(|_| None)
                    }
                    status => status,
                };
                status.and_then(|status| join(stdout).map(|()| status))
            }
        };
        status.and_then(|status| join(stderr).map(|()| status))
    })
    .map_err(|source| ActionError::Output {
        program: program(),
        source,
    })?;
    status.ok_or(ActionError::Timeout)
}

fn join(pump: Option<ScopedJoinHandle<'_, io::Result<()>>>) -> io::Result<()> {
    pump.map_or(Ok(()), |pump| {
        pump.join().unwrap_or_else(|_| Err(ErrorKind::BrokenPipe.into()))
    })
}

fn pump(mut reader: impl Read, stream: Stream, node: NodeId, pipes: Shared<'_, '_>) -> io::Result<()> {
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

fn succeeded(command: &Command, status: ExitStatus) -> Result<bool, ActionError> {
    if status.success() {
        return Ok(true);
    }
    Err(ActionError::Exit {
        program: command.to_string(),
        code: status.code().unwrap_or(-1),
    })
}

fn record(run: &TaskRun, inputs: Hash, outcome: Outcome, files: &Mutex<Files>) -> Result<Execution, ActionError> {
    let outputs = fingerprint::outputs(run.dir, run.spec, files)?;
    Ok(Execution {
        outcome,
        entry: Entry::Stored(Record {
            inputs: *inputs.as_bytes(),
            outputs: *outputs.hash.as_bytes(),
            produced: outputs.files,
        }),
    })
}
