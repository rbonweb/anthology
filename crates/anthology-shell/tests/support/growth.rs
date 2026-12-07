//! Timing tests that hold on any runner (included with `#[path]`): see [`measure_growth`].
#![allow(dead_code, reason = "each test binary uses a different part")]

use std::time::{Duration, Instant};

/// The least one timing adds up to: a run shorter than this repeats, so a stall of a few milliseconds
/// cannot move the mean of a run that takes microseconds.
const SAMPLE_FLOOR: Duration = Duration::from_millis(100);

/// How many rounds (a small timing, then a large one, back to back) [`measure_growth`] takes at most.
/// The verdict is the round in the middle.
const ROUNDS: usize = 3;

/// A first round under this ratio ends the measurement: linear work costs 4 times as much, and a
/// blow-up never comes near it.
const CLEAR_RATIO: u32 = 6;

/// How many times more the large run may cost than the small one: linear work costs 4 times as much and
/// quadratic work 16 times, so the speed of the machine cancels out and a blow-up does not.
pub const LINEAR_LIMIT: u32 = 10;

/// The limit for an input whose size is capped by the code (a chain of at most 64 wrappers, say) and
/// whose cost is a polynomial of the size above 2, so 4 times the size costs more than 10 times as much
/// (a chain of 8 wrappers costs 14 to 23 microseconds, 32 cost 90 to 410: 6 to 18 times). 30 passes
/// that and fails a cubic cost (64 times, less the fixed work) and anything steeper, an exponential one
/// included. A test with this limit also needs an absolute bound on the capped size itself, which has a
/// known worst case.
pub const CAPPED_LIMIT: u32 = 30;

/// What [`measure_growth`] saw, in the round in the middle.
pub struct Growth {
    /// The size of the small run; the large one is four times it.
    pub n: usize,
    /// One small run, on average.
    pub small: Duration,
    /// How many small runs made up [`Growth::small`].
    pub runs: u32,
    /// One large run, on average.
    pub large: Duration,
    /// How many rounds were taken.
    pub rounds: usize,
    /// How many times more the large run may cost.
    pub limit: u32,
}

impl Growth {
    fn ratio(&self) -> f64 {
        self.large.as_secs_f64() / self.small.as_secs_f64()
    }

    /// The large run cost [`Growth::limit`] times the small one or more.
    pub fn is_slow(&self) -> bool {
        self.large >= self.limit * self.small
    }

    /// The numbers, for a failure message.
    pub fn describe(&self) -> String {
        format!(
            "size {} took {:?} (a run, of {}), size {} took {:?}; more than {} times (the middle of {} rounds)",
            self.n,
            self.small,
            self.runs,
            4 * self.n,
            self.large,
            self.limit,
            self.rounds
        )
    }
}

/// One run of `input`, on average, and how many runs that was: it repeats until the repeats add up
/// to [`SAMPLE_FLOOR`].
fn mean_run<T>(input: &T, run: &impl Fn(&T)) -> (Duration, u32) {
    let began = Instant::now();
    let mut runs = 0u32;
    while runs == 0 || began.elapsed() < SAMPLE_FLOOR {
        run(input);
        runs += 1;
    }
    (began.elapsed() / runs, runs)
}

/// Times the work of size `n` and of size `4 * n`, and [`Growth::is_slow`] says whether the cost grew
/// [`LINEAR_LIMIT`] times or more. An absolute bound fails on a slower runner and lets a regression
/// through when it has room for it; this bounds how much the cost grows instead (`assert_grows_slowly`
/// in `crates/anthology-guard/tests/support/gd.rs` does the same). `make` builds the input of a size (it
/// is not timed) and `run` is what is timed.
///
/// Noise is what fails such a test, not the code: other tests in the same binary start and stop on the
/// other threads, and a shared runner changes speed. So each timing repeats until it adds up to
/// [`SAMPLE_FLOOR`], and the small and the large timing run back to back, so both see the same machine.
/// A first round under [`CLEAR_RATIO`] is enough; otherwise two more rounds follow and the middle one
/// decides, so one round that met a burst of noise is outvoted.
pub fn measure_growth<T>(n: usize, make: impl Fn(usize) -> T, run: impl Fn(&T)) -> Growth {
    measure_growth_within(n, LINEAR_LIMIT, make, run)
}

/// [`measure_growth`] with the limit of the test: [`LINEAR_LIMIT`] or [`CAPPED_LIMIT`].
pub fn measure_growth_within<T>(
    n: usize,
    limit: u32,
    make: impl Fn(usize) -> T,
    run: impl Fn(&T),
) -> Growth {
    let (small_input, large_input) = (make(n), make(4 * n));
    let mut rounds = Vec::new();
    while rounds.len() < ROUNDS {
        let (small, runs) = mean_run(&small_input, &run);
        let (large, _) = mean_run(&large_input, &run);
        rounds.push(Growth {
            n,
            small,
            runs,
            large,
            rounds: 0,
            limit,
        });
        if rounds.len() == 1 && rounds[0].large < CLEAR_RATIO * rounds[0].small {
            break;
        }
    }
    rounds.sort_by(|a, b| a.ratio().total_cmp(&b.ratio()));
    let taken = rounds.len();
    let mut middle = rounds.swap_remove(taken / 2);
    middle.rounds = taken;
    middle
}

/// [`measure_growth`], failing the test when the cost grew [`LINEAR_LIMIT`] times or more.
pub fn assert_grows_slowly<T>(what: &str, n: usize, make: impl Fn(usize) -> T, run: impl Fn(&T)) {
    assert_grows_within(what, n, LINEAR_LIMIT, make, run);
}

/// [`measure_growth_within`], failing the test when the cost grew `limit` times or more.
pub fn assert_grows_within<T>(
    what: &str,
    n: usize,
    limit: u32,
    make: impl Fn(usize) -> T,
    run: impl Fn(&T),
) {
    let growth = measure_growth_within(n, limit, make, run);
    assert!(!growth.is_slow(), "{what}: {}", growth.describe());
}
