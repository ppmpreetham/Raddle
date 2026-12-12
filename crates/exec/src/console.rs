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
    job::{Chunk, Stream},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug,
    Info,
    Lifecycle,
    Warn,
    Quiet,
}

impl LogLevel {
    pub const ALL: [Self; 5] = [Self::Debug, Self::Info, Self::Lifecycle, Self::Warn, Self::Quiet];

    #[must_use]
    pub fn shows(self, level: Self) -> bool {
        self <= level
    }
}

struct Header<'t> {
    task: &'t Path,
    outcome: Outcome,
}

impl fmt::Display for Header<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.outcome {
            Outcome::Executed => write!(f, "> Task {}", self.task),
            outcome => write!(f, "> Task {} {outcome}", self.task),
        }
    }
}

struct Skipping<'t> {
    task: &'t Path,
    reason: &'t str,
}

impl fmt::Display for Skipping<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "Skipping task '{}' as task onlyIf '{}' is false.",
            self.task, self.reason
        )
    }
}

pub struct Console {
    level: LogLevel,
    closed: bool,
    separate: bool,
    owner: Option<NodeId>,
    announced: FixedBitSet,
    buffered: TiVec<NodeId, Vec<Chunk>>,
    recycle: Sender<Vec<u8>>,
}

impl Console {
    pub fn new(level: LogLevel, nodes: usize, recycle: Sender<Vec<u8>>) -> Self {
        Self {
            level,
            closed: false,
            separate: false,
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
            self.announce(node, task, Outcome::Executed, true);
            self.separate = true;
            self.flush(node);
            self.write(chunk);
        } else {
            self.buffered[node].push(chunk);
        }
    }

    pub fn finish(&mut self, node: NodeId, task: &Path, outcome: Outcome, report: Option<&str>) {
        self.complete(node, task, outcome, report);
    }

    pub fn skip(&mut self, node: NodeId, task: &Path, reason: &str) {
        let skipping = self.level.shows(LogLevel::Info).then_some(Skipping { task, reason });
        self.complete(node, task, Outcome::Skipped, skipping);
    }

    pub fn warn(&mut self, message: fmt::Arguments<'_>) {
        if self.level.shows(LogLevel::Lifecycle) {
            self.attempt(|| writeln!(io::stdout().lock(), "{message}"));
        }
    }

    pub fn skipped(&mut self, task: &Path) {
        if self.level.shows(LogLevel::Lifecycle) {
            self.attempt(|| writeln!(io::stdout().lock(), "{task} {}", Outcome::Skipped));
        }
    }

    fn complete(&mut self, node: NodeId, task: &Path, outcome: Outcome, report: Option<impl fmt::Display>) {
        if self.owner == Some(node) {
            self.owner = None;
        }
        let content = report.is_some() || !self.buffered[node].is_empty();
        if self.announce(node, task, outcome, content) {
            self.separate = content;
        }
        self.flush(node);
        if let Some(report) = report {
            self.attempt(|| write!(io::stdout().lock(), "{report}"));
        }
    }

    fn announce(&mut self, node: NodeId, task: &Path, outcome: Outcome, content: bool) -> bool {
        if !self.level.shows(LogLevel::Lifecycle) || self.announced.put(node.into()) {
            return false;
        }
        let spacer = if self.separate || content { "\n" } else { "" };
        self.attempt(|| writeln!(io::stdout().lock(), "{spacer}{}", Header { task, outcome }));
        true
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

#[cfg(test)]
mod tests {
    use raddle_model::Path;

    use super::{Header, Outcome, Skipping};

    #[test]
    fn skipped_tasks_print_gradle_headers_and_info_lines() {
        let task = Path::parse(":x").expect("task path parses");
        let header = Header {
            task: &task,
            outcome: Outcome::Skipped,
        };
        let skipping = Skipping {
            task: &task,
            reason: "Task is enabled",
        };
        assert_eq!(header.to_string(), "> Task :x SKIPPED");
        assert_eq!(
            skipping.to_string(),
            "Skipping task ':x' as task onlyIf 'Task is enabled' is false.\n"
        );
    }
}
