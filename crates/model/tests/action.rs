use std::hash::{Hash, Hasher};

use raddle_model::{Action, FilePattern, FileSource};

#[derive(Default)]
struct Recorder(Vec<u8>);

impl Hasher for Recorder {
    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }

    fn finish(&self) -> u64 {
        0
    }
}

fn encoded(action: &Action) -> Vec<u8> {
    let mut recorder = Recorder::default();
    action.hash(&mut recorder);
    recorder.0
}

fn pattern(path: &str) -> FilePattern {
    FilePattern::try_from(path.to_owned()).expect("path is a valid pattern")
}

fn copy(from: &[&str], into: &str) -> Action {
    Action::Copy {
        from: from.iter().map(|path| FileSource::Pattern(pattern(path))).collect(),
        into: pattern(into),
    }
}

#[test]
fn action_encoding_is_prefix_free() {
    let longer = encoded(&copy(&["a", "b"], "b"));
    let shorter = encoded(&copy(&["a"], "b"));
    assert_ne!(longer, shorter);
    assert!(!longer.starts_with(&shorter));
}
