//! A scripted engine for tests: it replays `(delay, line)` pairs through the real stream parser.
//! Each test binary includes it with `#[path]` and uses part of it.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anthology_helper::config::EngineKind;
use anthology_helper::engine::{Engine, EngineJob, EngineRun, Next};
use anthology_helper::stream::parse_line;

/// One scripted step.
#[derive(Clone, Debug)]
pub enum Step {
    /// A stream line that arrives after `delay`.
    Line(Duration, String),
    /// Nothing, for ever.
    Hang,
    /// The process ends with this exit code.
    End(i32),
}

/// The lines of a fixture under `tests/data/stream/`.
pub fn fixture_lines(name: &str) -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/stream")
        .join(format!("{name}.jsonl"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().map(str::to_string).collect()
}

/// The lines of a fixture's `.stderr.txt` (none when the file is empty).
pub fn stderr_lines(name: &str) -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/stream")
        .join(format!("{name}.stderr.txt"));
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// A fixture as the engine sees it: the stderr lines come right after the `init` line, on the
/// same pipe as the stream.
pub fn fixture_with_stderr(name: &str) -> Vec<String> {
    let mut lines = fixture_lines(name);
    let at = lines
        .iter()
        .position(|l| l.contains(r#""subtype":"init""#))
        .map_or(0, |i| i + 1);
    for (n, l) in stderr_lines(name).into_iter().enumerate() {
        lines.insert(at + n, l);
    }
    lines
}

#[derive(Clone, Debug, Default)]
pub struct FakeEngine {
    steps: Vec<Step>,
}

impl FakeEngine {
    /// Every line at once, then exit code 0.
    pub fn from_lines<S: AsRef<str>>(lines: &[S]) -> FakeEngine {
        let mut e = FakeEngine::default();
        for l in lines {
            e = e.line(Duration::ZERO, l.as_ref());
        }
        e.end(0)
    }

    /// A whole fixture with its stderr, then exit code 0.
    pub fn from_fixture(name: &str) -> FakeEngine {
        FakeEngine::from_lines(&fixture_with_stderr(name))
    }

    pub fn line(mut self, delay: Duration, line: &str) -> FakeEngine {
        self.steps.push(Step::Line(delay, line.to_string()));
        self
    }

    pub fn hang(mut self) -> FakeEngine {
        self.steps.push(Step::Hang);
        self
    }

    pub fn end(mut self, code: i32) -> FakeEngine {
        self.steps.push(Step::End(code));
        self
    }

    /// Drops a trailing `End`, so a script can go on with `hang` or `end`.
    pub fn without_end(mut self) -> FakeEngine {
        if matches!(self.steps.last(), Some(Step::End(_))) {
            self.steps.pop();
        }
        self
    }

    pub fn run(&self) -> FakeRun {
        FakeRun {
            steps: self.steps.iter().cloned().collect(),
            stops: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl Engine for FakeEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::ClaudeCode
    }

    fn start(&self, _job: &EngineJob) -> Result<Box<dyn EngineRun>, String> {
        Ok(Box::new(self.run()))
    }
}

pub struct FakeRun {
    steps: VecDeque<Step>,
    stops: Arc<AtomicUsize>,
}

impl FakeRun {
    /// How many steps the script still holds.
    pub fn remaining(&self) -> usize {
        self.steps.len()
    }

    /// How many times `stop` was called.
    pub fn stops(&self) -> usize {
        self.stops.load(Ordering::SeqCst)
    }
}

impl EngineRun for FakeRun {
    fn next(&mut self, window: Duration) -> Next {
        match self.steps.front().cloned() {
            None => Next::Ended(0),
            Some(Step::End(code)) => {
                self.steps.pop_front();
                Next::Ended(code)
            }
            Some(Step::Hang) => {
                std::thread::sleep(window);
                Next::Silent
            }
            Some(Step::Line(delay, line)) => {
                if delay > window {
                    std::thread::sleep(window);
                    return Next::Silent;
                }
                std::thread::sleep(delay);
                self.steps.pop_front();
                Next::Event(parse_line(&line))
            }
        }
    }

    fn stop(&mut self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
    }
}
