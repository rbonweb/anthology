//! A scripted engine for tests: it replays `(delay, line)` pairs, stdout lines through the real
//! stream parser and stderr lines as `Event::Other`, as the real engine does. Time is virtual: a
//! delay is compared with the window the driver asked for, and nothing sleeps, so a test can
//! script a 40 s gap and run in no time. Each test binary includes it with `#[path]`.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anthology_helper::config::EngineKind;
use anthology_helper::engine::{Engine, EngineJob, EngineRun, Event, Next};
use anthology_helper::stream::parse_line;

/// One scripted step.
#[derive(Clone, Debug)]
pub enum Step {
    /// A stdout line that arrives after `delay`.
    Line(Duration, String),
    /// A stderr line that arrives after `delay`.
    Stderr(Duration, String),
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
        .join("tests/data/stream/")
        .join(format!("{name}.stderr.txt"));
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct FakeEngine {
    steps: Vec<Step>,
}

impl FakeEngine {
    /// Every stdout line at once, then exit code 0.
    pub fn from_lines<S: AsRef<str>>(lines: &[S]) -> FakeEngine {
        let mut e = FakeEngine::default();
        for l in lines {
            e = e.line(Duration::ZERO, l.as_ref());
        }
        e.end(0)
    }

    /// A whole fixture, then exit code 0. The stderr lines come right after the `init` line.
    pub fn from_fixture(name: &str) -> FakeEngine {
        let mut e = FakeEngine::default();
        let stderr = stderr_lines(name);
        let mut put = false;
        for l in fixture_lines(name) {
            let is_init = l.contains(r#""subtype":"init""#);
            e = e.line(Duration::ZERO, &l);
            if is_init && !put {
                put = true;
                for s in &stderr {
                    e = e.stderr(Duration::ZERO, s);
                }
            }
        }
        assert!(
            put || stderr.is_empty(),
            "{name}: no init line to put stderr after"
        );
        e.end(0)
    }

    pub fn line(mut self, delay: Duration, line: &str) -> FakeEngine {
        self.steps.push(Step::Line(delay, line.to_string()));
        self
    }

    pub fn stderr(mut self, delay: Duration, line: &str) -> FakeEngine {
        self.steps.push(Step::Stderr(delay, line.to_string()));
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
            windows: Vec::new(),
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
    windows: Vec<Duration>,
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

    /// The window of every `next` call so far.
    pub fn windows(&self) -> &[Duration] {
        &self.windows
    }
}

impl EngineRun for FakeRun {
    fn next(&mut self, window: Duration) -> Next {
        self.windows.push(window);
        match self.steps.front().cloned() {
            None => Next::Ended(0),
            Some(Step::End(code)) => {
                self.steps.pop_front();
                Next::Ended(code)
            }
            Some(Step::Hang) => Next::Silent,
            Some(Step::Line(delay, line)) => {
                if delay > window {
                    return Next::Silent;
                }
                self.steps.pop_front();
                Next::Event(parse_line(&line))
            }
            Some(Step::Stderr(delay, _)) => {
                if delay > window {
                    return Next::Silent;
                }
                self.steps.pop_front();
                Next::Event(Event::Other)
            }
        }
    }

    fn stop(&mut self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
    }
}
