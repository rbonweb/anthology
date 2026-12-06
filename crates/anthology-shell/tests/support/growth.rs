//! Timing tests that hold on any runner (included with `#[path]`): see [`measure_growth`].
#![allow(dead_code, reason = "each test binary uses a different part")]

use std::time::{Duration, Instant};

/// The least a timing adds up to: a run shorter than this repeats, so a stall of a few milliseconds
/// on a loaded runner cannot fail a test whose runs take microseconds.
const BASELINE_FLOOR: Duration = Duration::from_millis(50);

/// How many times the large size may be timed: a stall on a loaded runner hits one timing, a blow-up
/// every one.
const LARGE_ATTEMPTS: usize = 3;

/// What [`measure_growth`] saw.
pub struct Growth {
    /// The size of the small run; the large one is four times it.
    pub n: usize,
    /// One small run, on average.
    pub small: Duration,
    /// How many small runs made up [`Growth::small`].
    pub runs: u32,
    /// One large run, on average, in the fastest of the timings.
    pub large: Duration,
}

impl Growth {
    /// The large run cost 10 times the small one or more. Linear work costs 4 times as much and
    /// quadratic work 16 times, so the speed of the machine cancels out and a blow-up does not.
    pub fn is_slow(&self) -> bool {
        self.large >= 10 * self.small
    }

    /// The numbers, for a failure message.
    pub fn describe(&self) -> String {
        format!(
            "size {} took {:?} (a run, of {}), size {} took {:?}; more than 10 times",
            self.n,
            self.small,
            self.runs,
            4 * self.n,
            self.large
        )
    }
}

/// One run of `input`, on average, and how many runs that was: it repeats until the repeats add up
/// to [`BASELINE_FLOOR`].
fn mean_run<T>(input: &T, run: &impl Fn(&T)) -> (Duration, u32) {
    let began = Instant::now();
    let mut runs = 0u32;
    while runs == 0 || began.elapsed() < BASELINE_FLOOR {
        run(input);
        runs += 1;
    }
    (began.elapsed() / runs, runs)
}

/// Times the work of size `n` and of size `4 * n`. An absolute bound fails on a slower runner and lets
/// a regression through when it has room for it; this bounds how much the cost grows instead
/// (`assert_grows_slowly` in `crates/anthology-guard/tests/support/gd.rs` does the same). `make` builds
/// the input of a size (it is not timed) and `run` is what is timed. Each size repeats until the
/// repeats add up to [`BASELINE_FLOOR`], so noise on a run of a few milliseconds cannot fail the test;
/// the large size is timed up to [`LARGE_ATTEMPTS`] times and stops at the first timing that is not slow.
pub fn measure_growth<T>(n: usize, make: impl Fn(usize) -> T, run: impl Fn(&T)) -> Growth {
    let (small, runs) = mean_run(&make(n), &run);
    let large_input = make(4 * n);
    let mut growth = Growth {
        n,
        small,
        runs,
        large: Duration::MAX,
    };
    for _ in 0..LARGE_ATTEMPTS {
        growth.large = growth.large.min(mean_run(&large_input, &run).0);
        if !growth.is_slow() {
            break;
        }
    }
    growth
}

/// [`measure_growth`], failing the test when the cost grew 10 times or more.
pub fn assert_grows_slowly<T>(what: &str, n: usize, make: impl Fn(usize) -> T, run: impl Fn(&T)) {
    let growth = measure_growth(n, make, run);
    assert!(!growth.is_slow(), "{what}: {}", growth.describe());
}
