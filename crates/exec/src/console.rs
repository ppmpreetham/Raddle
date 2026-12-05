use std::{
    fmt,
    io::{self, Write},
    mem,
};

use crossbeam_channel::Sender;
use fixedbitset::FixedBitSet;
use raddle_model::Path;
use raddle_plan::NodeId;
use typed_index_collections::TiVec;

use super::{
    Outcome,
    action::{Chunk, Stream},
};

pub struct Console {
    quiet: bool,
    closed: bool,
    owner: Option<NodeId>,
    announced: FixedBitSet,
    buffered: TiVec<NodeId, Vec<Chunk>>,
    recycle: Sender<Vec<u8>>,
}

impl Console {
    pub fn new(quiet: bool, nodes: usize, recycle: Sender<Vec<u8>>) -> Self {
        Self {
            quiet,
            closed: false,
            owner: None,
            announced: FixedBitSet::with_capacity(nodes),
            buffered: (0..nodes).map(|_| Vec::new()).collect(),
            recycle,
        }
    }

    pub fn output(&mut self, chunk: Chunk, task: &Path, solo: bool) {
        let node = chunk.node;
        if self.owner == Some(node) || (self.owner.is_none() && solo) {
            self.owner = Some(node);
            self.announce(node, task, Outcome::Executed);
            self.flush(node);
            self.write(chunk);
        } else {
            self.buffered[node].push(chunk);
        }
    }

    pub fn finish(&mut self, node: NodeId, task: &Path, outcome: Outcome, report: Option<&str>) {
        if self.owner == Some(node) {
            self.owner = None;
        }
        self.announce(node, task, outcome);
        self.flush(node);
        if let Some(report) = report {
            self.attempt(|| io::stdout().lock().write_all(report.as_bytes()));
        }
    }

    pub fn warn(&mut self, message: fmt::Arguments<'_>) {
        if !self.quiet {
            self.attempt(|| writeln!(io::stdout().lock(), "{message}"));
        }
    }

    pub fn skipped(&mut self, task: &Path) {
        if !self.quiet {
            self.attempt(|| writeln!(io::stdout().lock(), "{task} {}", Outcome::Skipped));
        }
    }

    fn announce(&mut self, node: NodeId, task: &Path, outcome: Outcome) {
        if self.quiet || self.announced.put(node.into()) {
            return;
        }
        self.attempt(|| match outcome {
            Outcome::Executed => writeln!(io::stdout().lock(), "> Task {task}"),
            outcome => writeln!(io::stdout().lock(), "> Task {task} {outcome}"),
        });
    }

    fn flush(&mut self, node: NodeId) {
        let mut chunks = mem::take(&mut self.buffered[node]);
        chunks.drain(..).for_each(|chunk| self.write(chunk));
        self.buffered[node] = chunks;
    }

    fn write(&mut self, chunk: Chunk) {
        self.attempt(|| match chunk.stream {
            Stream::Out => io::stdout().lock().write_all(&chunk.bytes),
            Stream::Err => io::stderr().lock().write_all(&chunk.bytes),
        });
        self.recycle.try_send(chunk.bytes).unwrap_or_else(drop);
    }

    fn attempt(&mut self, write: impl FnOnce() -> io::Result<()>) {
        if !self.closed {
            self.closed = write().is_err();
        }
    }
}
