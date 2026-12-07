//! Lane GD's test support for anthology-guard (included with `#[path]`).
#![allow(dead_code, reason = "each test binary uses a different part")]

use std::time::{Duration, Instant};

use anthology_guard::{TOO_COMPLEX_ID, Verdict, check};
use anthology_pycompat::json::{Map, Value};

/// The Python tests' `HOME`.
pub const HOME: &str = "/home/tester";

/// `bash(command)`: `("Bash", {"command": command})`.
pub fn bash(command: &str) -> (Value, Value) {
    (
        Value::Str("Bash".into()),
        obj(&[("command", Value::Str(command.into()))]),
    )
}

/// `bash(command)` as a row's `case` value: `["Bash", {"command": command}]`.
pub fn bash_case(command: &str) -> Value {
    let (tool, input) = bash(command);
    Value::Array(vec![tool, input])
}

/// A JSON object with these entries, in order.
pub fn obj(entries: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (k, v) in entries {
        map.insert((*k).to_string(), v.clone());
    }
    Value::Object(map)
}

/// A GitHub token shape, assembled so the repository never holds one.
pub fn gh_token() -> String {
    ["gh", "p_", "abc123"].concat()
}

/// The id a verdict shows (`G1`..`G7`, `G0` for too complex), or `None` for an allow;
/// `internal` for the limit block.
pub fn verdict_id(v: Verdict) -> Option<String> {
    match v {
        Verdict::Allow => None,
        Verdict::Block(rule) => Some(rule.id().to_string()),
        Verdict::Incomplete => Some("internal".to_string()),
        Verdict::TooComplex => Some(TOO_COMPLEX_ID.to_string()),
    }
}

/// `rule_of(case)` for a row's `case` (`[tool, input]`), with the Python tests' `HOME`.
pub fn rule_of(case: &Value) -> Option<String> {
    let items = match case {
        Value::Array(items) if items.len() == 2 => items,
        other => panic!("a case is [tool, input], got {other:?}"),
    };
    verdict_id(check(&items[0], &items[1], HOME))
}

/// The least the small run of [`assert_grows_slowly`] adds up to: shorter runs repeat.
const BASELINE_FLOOR: Duration = Duration::from_millis(50);

/// A timing test that holds on any runner: the work of size `4 * n` must cost under 10 times
/// the work of size `n`. Linear work costs 4 times as much and quadratic work 16 times, so the
/// speed of the machine cancels out and a blow-up does not; an absolute bound does the opposite
/// (a slower runner fails it, and a regression the bound has room for passes it). `make` builds
/// the input of a size (it is not timed) and `run` is what is timed. The small run repeats
/// until the repeats add up to [`BASELINE_FLOOR`], so noise on a run of a few milliseconds
/// cannot fail the test.
pub fn assert_grows_slowly<T>(what: &str, n: usize, make: impl Fn(usize) -> T, run: impl Fn(&T)) {
    let small_input = make(n);
    let began = Instant::now();
    let mut runs = 0u32;
    while runs == 0 || began.elapsed() < BASELINE_FLOOR {
        run(&small_input);
        runs += 1;
    }
    let small = began.elapsed() / runs;
    let large_input = make(4 * n);
    let began = Instant::now();
    run(&large_input);
    let large = began.elapsed();
    assert!(
        large < 10 * small,
        "{what}: size {n} took {small:?} (a run, of {runs}), size {} took {large:?}; more than 10 times",
        4 * n
    );
}
