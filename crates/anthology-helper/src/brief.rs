//! The brief the worker gets on its standard input: the spec, then the standing lines.
//!
//! The standing lines are fixed text. The spec is the lead's own file; the test output in a retry
//! brief is the worker's own output, and it goes in after a line that says what it is.

use std::path::Path;

use crate::config::Mode;
use crate::scope::Scope;

const NO_CD: &str = "Never use cd. Shell commands already start in the job folder.";
const READ_ONLY: &str = "You have read and search tools only. Cite every claim as path:line.";
const CLOSING: &str = "When finished, reply with a short summary: the files you changed and whether the full test suite passes (say honestly if anything fails).";
const RETRY_HEAD: &str = "The test command failed. Its output ends with:";
const RETRY_FOOT: &str =
    "Fix the code, not the tests unless the task asks for tests, and run the tests again.";

/// The brief for one run. `wrapper` is the test command a write job may run; `retry_tail` is the
/// end of the output of a failed test run, for the second run of the same job.
pub fn brief(
    mode: Mode,
    spec_text: &str,
    scope: &Scope,
    wrapper: Option<&Path>,
    retry_tail: Option<&str>,
) -> String {
    let mut lines: Vec<String> = vec![
        NO_CD.to_string(),
        format!("Stay inside the scope: {}.", scope.entries().join(", ")),
    ];
    match (mode, wrapper) {
        (Mode::Read, _) => lines.push(READ_ONLY.to_string()),
        (Mode::Write, Some(wrapper)) => lines.push(format!(
            "The only shell command you may run is `{} [test file or test name ...]`; it runs the project's tests in a container. git and every other command are not available. Run only the test file you changed first, and the whole suite once at the end.",
            wrapper.display()
        )),
        (Mode::Write, None) => {}
    }
    if let Some(tail) = retry_tail {
        lines.push(format!("{RETRY_HEAD}\n{}\n{RETRY_FOOT}", tail.trim_end()));
    }
    lines.push(CLOSING.to_string());
    format!("{}\n\n{}\n", spec_text.trim_end(), lines.join("\n"))
}
