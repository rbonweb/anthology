//! `anthology helper report`: a summary of the record, the spend store and the Go usage log.
//!
//! It shows numbers. It knows no budget and no cap, and it never warns against one. It reads only
//! `<ah>/helper/{record.json,spend.json,go-usage.jsonl}`: never the key folder, and it prints no
//! field it does not know.
//!
//! - Pass rates count a job when it ran the model: result status `done` or `failed`. A job that
//!   ended `quota` or `unavailable` (the record stores both as a failed outcome) is left out, so a
//!   dead connection never lowers a model's rate. The window is the last [`record::KEEP`] such
//!   jobs per model and mode, whatever the period.
//! - Spend is what the spend store holds, whole months. A Console job with no cost (the engine did
//!   not report one) is counted in `unknown_cost_jobs` and never added as 0.
//! - Go has no price: its tokens come from the usage log, and the points are what the monthly
//!   meter rose by across the readings of the period. A drop between two readings is the meter's
//!   monthly reset: the new reading counts as use since the reset. The cost in a Go job's result
//!   is not read.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anthology_core::{Env, fsx};
use anthology_pycompat::json::{self, DumpOpts, Int, Map, Value};

use crate::config::{Mode, helper_dir};
use crate::pairing::is_claude;
use crate::record::{self, Entry, KEEP, Outcome};
use crate::result::Status;
use crate::spend;
use crate::store::Tokens;

const DAY: i64 = 86_400;
/// The pass bar of a Claude model, in whole percent.
const CLAUDE_BAR: u64 = 90;
/// The pass bar of any other model, in whole percent.
const OTHER_BAR: u64 = 80;
/// The rate, in whole percent, from which a model is offered harder jobs.
const OFFER_RATE: u64 = 90;
/// The jobs a model needs before it is offered harder ones.
const OFFER_JOBS: u64 = 20;

/// What the report found.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub days: u32,
    /// Every job of the period that started a worker, by its result status.
    pub jobs_by_status: BTreeMap<String, u64>,
    pub models: Vec<ModelLine>,
    /// `(connection, month, usd)` for each month the period touches, ordered by connection and
    /// month.
    pub spend: Vec<(String, String, f64)>,
    /// Console jobs of the period that ran and have no cost: unknown, not zero.
    pub unknown_cost_jobs: u64,
    /// Go tokens of the period by model.
    pub go_tokens: BTreeMap<String, Tokens>,
    /// How far the monthly meter rose in the period, resets counted (see the module note), to one
    /// decimal; `None` with fewer than two figures.
    pub go_monthly_points: Option<f64>,
    /// Jobs of the period by repo hash.
    pub by_repo: BTreeMap<String, u64>,
}

/// One model in one mode.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelLine {
    pub model: String,
    pub mode: Mode,
    /// Jobs that ran the model, among the last 50.
    pub jobs: u64,
    /// The share of those jobs that were done on the first run.
    pub first_run_rate: f64,
    pub under_bar: bool,
    pub offer_harder: bool,
}

/// The pass bar of a model: 0.90 for a Claude model, 0.80 for any other.
pub fn bar_for(model: &str) -> f64 {
    bar_percent(model) as f64 / 100.0
}

fn bar_percent(model: &str) -> u64 {
    if is_claude(model) {
        CLAUDE_BAR
    } else {
        OTHER_BAR
    }
}

/// Whether the job ran the model (`done` or `failed`; a `quota` or `unavailable` job did not) and
/// names it.
fn ran_model(e: &Entry) -> bool {
    record::ran_model(e) && !e.model.is_empty()
}

fn model_lines(all: &[Entry]) -> Vec<ModelLine> {
    let mut groups: BTreeMap<(String, Mode), Vec<&Entry>> = BTreeMap::new();
    for e in all.iter().filter(|e| ran_model(e)) {
        groups.entry((e.model.clone(), e.mode)).or_default().push(e);
    }
    groups
        .into_iter()
        .map(|((model, mode), jobs)| {
            let last = &jobs[jobs.len().saturating_sub(KEEP)..];
            let n = last.len() as u64;
            let first = last
                .iter()
                .filter(|e| e.outcome == Outcome::FirstRun && e.status == Status::Done.name())
                .count() as u64;
            // Whole-percent arithmetic: 18 of 20 is at the 90 bar, with no float rounding.
            ModelLine {
                under_bar: first * 100 < n * bar_percent(&model),
                offer_harder: n >= OFFER_JOBS && first * 100 >= n * OFFER_RATE,
                first_run_rate: first as f64 / n as f64,
                jobs: n,
                model,
                mode,
            }
        })
        .collect()
}

/// One line of `go-usage.jsonl`.
struct GoLine {
    ts: i64,
    model: String,
    tokens: Tokens,
    monthly: Option<f64>,
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) if f.is_finite() => Some(*f),
        Value::Int(Int::Small(i)) => Some(*i as f64),
        _ => None,
    }
}

fn count(m: &Map, key: &str) -> Option<u64> {
    m.get(key)
        .and_then(Value::as_i64)
        .and_then(|n| u64::try_from(n).ok())
}

fn go_line(text: &str) -> Option<GoLine> {
    let v = json::loads(text).ok()?;
    let m = v.as_object()?;
    let t = m.get("tokens")?.as_object()?;
    Some(GoLine {
        ts: m.get("ts")?.as_i64()?,
        model: m.get("model")?.as_str()?.to_string(),
        tokens: Tokens {
            input: count(t, "input")?,
            cache_read: count(t, "cache_read")?,
            cache_write: count(t, "cache_write")?,
            output: count(t, "output")?,
        },
        monthly: m.get("monthly_pct").and_then(number),
    })
}

/// The usage log, oldest first. A missing file, and a line that does not parse, give nothing.
fn go_lines(env: &Env) -> Vec<GoLine> {
    let path: PathBuf = helper_dir(env).join("go-usage.jsonl");
    let Ok(bytes) = fsx::read_regular(&path, None) else {
        return Vec::new();
    };
    let mut lines: Vec<GoLine> = String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(go_line)
        .collect();
    lines.sort_by_key(|l| l.ts);
    lines
}

fn add_tokens(total: &mut Tokens, t: Tokens) {
    total.input = total.input.saturating_add(t.input);
    total.cache_read = total.cache_read.saturating_add(t.cache_read);
    total.cache_write = total.cache_write.saturating_add(t.cache_write);
    total.output = total.output.saturating_add(t.output);
}

/// The report for the last `days` days up to `now` (epoch seconds).
pub fn build(env: &Env, now: i64, days: u32) -> Report {
    let cutoff = now.saturating_sub(i64::from(days).saturating_mul(DAY));
    let all = record::load(env);
    let in_period = || all.iter().filter(|e| e.ts >= cutoff);

    let mut jobs_by_status: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_repo: BTreeMap<String, u64> = BTreeMap::new();
    for e in in_period() {
        *jobs_by_status.entry(e.status.clone()).or_insert(0) += 1;
        *by_repo.entry(e.repo.clone()).or_insert(0) += 1;
    }
    // A Console job has a connection; a Go job has none and no cost to report.
    let unknown_cost_jobs = in_period()
        .filter(|e| ran_model(e) && e.connection.is_some() && e.cost_usd.is_none())
        .count() as u64;

    let first_month = spend::month_of(cutoff);
    let mut spend_rows: Vec<(String, String, f64)> = spend::totals(env)
        .into_iter()
        .filter(|(_, month, _)| *month >= first_month)
        .collect();
    spend_rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));

    let go: Vec<GoLine> = go_lines(env)
        .into_iter()
        .filter(|l| l.ts >= cutoff)
        .collect();
    let mut go_tokens: BTreeMap<String, Tokens> = BTreeMap::new();
    for l in &go {
        add_tokens(go_tokens.entry(l.model.clone()).or_default(), l.tokens);
    }
    let figures: Vec<f64> = go.iter().filter_map(|l| l.monthly).collect();
    let go_monthly_points = (figures.len() >= 2).then(|| {
        let rise: f64 = figures
            .windows(2)
            .map(|w| if w[1] >= w[0] { w[1] - w[0] } else { w[1] })
            .sum();
        (rise * 10.0).round() / 10.0
    });

    Report {
        days,
        jobs_by_status,
        models: model_lines(&all),
        spend: spend_rows,
        unknown_cost_jobs,
        go_tokens,
        go_monthly_points,
        by_repo,
    }
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn percent(rate: f64) -> String {
    format!("{:.1}%", rate * 100.0)
}

/// The report as text for a terminal.
pub fn render_text(r: &Report) -> String {
    let mut out = format!(
        "Helper report: the last {}\n",
        plural(u64::from(r.days), "day", "days")
    );

    out.push('\n');
    let total: u64 = r.jobs_by_status.values().sum();
    if total == 0 {
        out.push_str("Jobs that started a worker: none\n");
    } else {
        let parts: Vec<String> = r
            .jobs_by_status
            .iter()
            .map(|(status, n)| format!("{status} {n}"))
            .collect();
        out.push_str(&format!(
            "Jobs that started a worker: {total} ({})\n",
            parts.join(", ")
        ));
    }

    if !r.models.is_empty() {
        out.push_str("\nFirst-run rate per model and mode, over the last 50 jobs that ran it:\n");
        for m in &r.models {
            let mut text = format!(
                "  {} ({}): {}, {} on the first run, bar {}",
                m.model,
                m.mode.name(),
                plural(m.jobs, "job", "jobs"),
                percent(m.first_run_rate),
                percent(bar_for(&m.model)),
            );
            if m.under_bar {
                text.push_str(", under the bar");
            }
            if m.offer_harder {
                text.push_str(", ready for harder jobs");
            }
            out.push_str(&text);
            out.push('\n');
        }
    }

    if !r.spend.is_empty() || r.unknown_cost_jobs > 0 {
        out.push_str("\nSpend on the Console, whole months:\n");
        for (connection, month, usd) in &r.spend {
            out.push_str(&format!("  {connection} {month}: ${usd:.4}\n"));
        }
        if r.unknown_cost_jobs > 0 {
            out.push_str(&format!(
                "  {} with unknown cost, not in the sums\n",
                plural(r.unknown_cost_jobs, "Console job", "Console jobs"),
            ));
        }
    }

    if !r.go_tokens.is_empty() || r.go_monthly_points.is_some() {
        out.push_str("\nGo, in tokens (Go has no price):\n");
        for (model, t) in &r.go_tokens {
            out.push_str(&format!(
                "  {model}: input {}, cache read {}, cache write {}, output {}\n",
                t.input, t.cache_read, t.cache_write, t.output
            ));
        }
        match r.go_monthly_points {
            Some(points) => out.push_str(&format!("  Monthly meter: {points:+} points\n")),
            None => out.push_str("  Monthly meter: unknown (fewer than two readings)\n"),
        }
    }

    if !r.by_repo.is_empty() {
        out.push_str("\nJobs per repo (hash of its path):\n");
        for (repo, n) in &r.by_repo {
            out.push_str(&format!("  {repo}: {n}\n"));
        }
    }
    out
}

/// One line per field, keys in the order of [`Report`].
const PRETTY: DumpOpts = json::INDENT2;

fn int(n: u64) -> Value {
    Value::Int(Int::Small(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn object(fields: Vec<(&str, Value)>) -> Value {
    let mut m = Map::new();
    for (key, value) in fields {
        m.insert(key.to_string(), value);
    }
    Value::Object(m)
}

/// The report as JSON, with the same figures as the text.
pub fn render_json(r: &Report) -> String {
    let by_status = object(
        r.jobs_by_status
            .iter()
            .map(|(k, n)| (k.as_str(), int(*n)))
            .collect(),
    );
    let models = r
        .models
        .iter()
        .map(|m| {
            object(vec![
                ("model", text(&m.model)),
                ("mode", text(m.mode.name())),
                ("jobs", int(m.jobs)),
                ("first_run_rate", Value::Float(m.first_run_rate)),
                ("under_bar", Value::Bool(m.under_bar)),
                ("offer_harder", Value::Bool(m.offer_harder)),
            ])
        })
        .collect();
    let spend = r
        .spend
        .iter()
        .map(|(connection, month, usd)| {
            object(vec![
                ("connection", text(connection)),
                ("month", text(month)),
                ("usd", Value::Float(*usd)),
            ])
        })
        .collect();
    let go_tokens = object(
        r.go_tokens
            .iter()
            .map(|(model, t)| {
                let tokens = object(vec![
                    ("input", int(t.input)),
                    ("cache_read", int(t.cache_read)),
                    ("cache_write", int(t.cache_write)),
                    ("output", int(t.output)),
                ]);
                (model.as_str(), tokens)
            })
            .collect(),
    );
    let by_repo = object(
        r.by_repo
            .iter()
            .map(|(k, n)| (k.as_str(), int(*n)))
            .collect(),
    );
    let doc = object(vec![
        ("days", int(u64::from(r.days))),
        ("jobs_by_status", by_status),
        ("models", Value::Array(models)),
        ("spend", Value::Array(spend)),
        ("unknown_cost_jobs", int(r.unknown_cost_jobs)),
        ("go_tokens", go_tokens),
        (
            "go_monthly_points",
            r.go_monthly_points.map_or(Value::Null, Value::Float),
        ),
        ("by_repo", by_repo),
    ]);
    let mut out = json::dumps(&doc, &PRETTY);
    out.push('\n');
    out
}
