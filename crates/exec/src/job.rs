use std::path::Path;

use crossbeam_channel::{Receiver, Sender};
use parking_lot::Mutex;
use raddle_deps::Session;
use raddle_model::{Action, TaskId};
use raddle_plan::NodeId;

use super::{
    Outcome, TaskFailure,
    history::{Entry, Files, Record},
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
