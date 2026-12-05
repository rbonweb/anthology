//! The report: what `anthology helper report` reads from the record, the spend store and the Go
//! usage log.

use std::fs;
use std::path::Path;

use anthology_core::Env;
use anthology_helper::config::{Mode, helper_dir};
use anthology_helper::keyfile::key_dir;
use anthology_helper::record::{self, Entry, Outcome};
use anthology_helper::report::{self, ModelLine, Report};
use anthology_helper::spend;
use anthology_helper::store::Tokens;
use anthology_pycompat::json::{self, Value};

/// 2026-12-05T00:00:00Z.
const NOW: i64 = 1_796_428_800;
const DAY: i64 = 86_400;

fn env_in(dir: &Path) -> Env {
    Env::default()
        .with("CLAUDE_CONFIG_DIR", dir.to_str().unwrap())
        .with("HOME", dir.to_str().unwrap())
}

/// A finished Console job on the connection `main`, with a known cost.
fn entry(ts: i64, model: &str, mode: Mode, status: &str, outcome: Outcome) -> Entry {
    Entry {
        ts,
        engine: "claude-code".to_string(),
        model: model.to_string(),
        mode,
        repo: "0123456789abcdef".to_string(),
        outcome,
        status: status.to_string(),
        tokens: Tokens::default(),
        secs: 5,
        cost_usd: Some(0.01),
        connection: Some("main".to_string()),
        branch: None,
        commit: None,
    }
}

/// `first` jobs done on the first run and `failed` jobs that ran the model and failed.
fn add_jobs(env: &Env, model: &str, mode: Mode, first: u32, failed: u32) {
    for _ in 0..first {
        let e = entry(NOW - 100, model, mode, "done", Outcome::FirstRun);
        record::append(env, &e).unwrap();
    }
    for _ in 0..failed {
        let e = entry(NOW - 100, model, mode, "failed", Outcome::Failed);
        record::append(env, &e).unwrap();
    }
}

fn line<'a>(r: &'a Report, model: &str, mode: Mode) -> &'a ModelLine {
    r.models
        .iter()
        .find(|m| m.model == model && m.mode == mode)
        .unwrap_or_else(|| panic!("no line for {model}: {:?}", r.models))
}

fn write_usage(env: &Env, lines: &[String]) {
    let dir = helper_dir(env);
    fs::create_dir_all(&dir).unwrap();
    let mut text = lines.join("\n");
    text.push('\n');
    fs::write(dir.join("go-usage.jsonl"), text).unwrap();
}

fn usage(ts: i64, model: &str, output: u64, monthly: &str) -> String {
    format!(
        "{{\"ts\":{ts},\"model\":\"{model}\",\"tokens\":{{\"input\":10,\"cache_read\":20,\
         \"cache_write\":30,\"output\":{output}}},\"rolling_pct\":3,\"weekly_pct\":5,\
         \"monthly_pct\":{monthly}}}"
    )
}

#[test]
fn rates_bars_and_offers_follow_the_rulings() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    // 20 jobs, 18 on the first run: exactly 0.90. At the bar and at 20 jobs: offered.
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 18, 2);
    // 19 jobs, 17 on the first run: 0.8947, under the Claude bar; 19 jobs, so no offer.
    add_jobs(&env, "claude-sonnet-5-5", Mode::Write, 17, 2);
    // 19 jobs, all on the first run: over the bar, but one job short of the offer.
    add_jobs(&env, "claude-opus-5-5", Mode::Write, 19, 0);
    // 20 jobs, 17 on the first run: 0.85. Under the Claude bar, over the 0.80 bar of the others.
    add_jobs(&env, "claude-fable-5", Mode::Read, 17, 3);
    add_jobs(&env, "glm-5.3-flash", Mode::Read, 17, 3);
    // 20 jobs, 16 on the first run: exactly the 0.80 bar.
    add_jobs(&env, "kimi-k3", Mode::Read, 16, 4);
    // 20 jobs, 15 on the first run: 0.75, under the 0.80 bar.
    add_jobs(&env, "qwen-4", Mode::Read, 15, 5);

    let r = report::build(&env, NOW, 30);

    let haiku = line(&r, "claude-haiku-5-5", Mode::Write);
    assert_eq!(haiku.jobs, 20);
    assert_eq!(haiku.first_run_rate, 0.9);
    assert!(!haiku.under_bar);
    assert!(haiku.offer_harder);

    let sonnet = line(&r, "claude-sonnet-5-5", Mode::Write);
    assert_eq!(sonnet.jobs, 19);
    assert!((sonnet.first_run_rate - 17.0 / 19.0).abs() < 1e-12);
    assert!(sonnet.under_bar, "0.89 is under the 0.90 bar");
    assert!(!sonnet.offer_harder);

    let opus = line(&r, "claude-opus-5-5", Mode::Write);
    assert_eq!(opus.jobs, 19);
    assert!(!opus.under_bar);
    assert!(!opus.offer_harder, "19 jobs are one short of the offer");

    assert!(line(&r, "claude-fable-5", Mode::Read).under_bar);
    let glm = line(&r, "glm-5.3-flash", Mode::Read);
    assert_eq!(glm.first_run_rate, 0.85);
    assert!(
        !glm.under_bar,
        "0.85 clears the 0.80 bar of a non-Claude model"
    );
    assert!(!glm.offer_harder);
    assert!(
        !line(&r, "kimi-k3", Mode::Read).under_bar,
        "0.80 is at the bar"
    );
    assert!(line(&r, "qwen-4", Mode::Read).under_bar);
}

#[test]
fn a_model_has_one_line_per_mode() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 3, 0);
    add_jobs(&env, "claude-haiku-5-5", Mode::Read, 2, 1);

    let r = report::build(&env, NOW, 30);

    assert_eq!(r.models.len(), 2);
    assert_eq!(line(&r, "claude-haiku-5-5", Mode::Write).jobs, 3);
    assert_eq!(line(&r, "claude-haiku-5-5", Mode::Read).jobs, 3);
}

#[test]
fn quota_and_connection_failures_stay_out_of_the_pass_rate() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 9, 1);
    // An engine started, but the model never ran: the record stores these as `failed` outcomes.
    for status in ["quota", "unavailable", "quota", "unavailable"] {
        let e = entry(
            NOW - 50,
            "claude-haiku-5-5",
            Mode::Write,
            status,
            Outcome::Failed,
        );
        record::append(&env, &e).unwrap();
    }

    let r = report::build(&env, NOW, 30);

    let haiku = line(&r, "claude-haiku-5-5", Mode::Write);
    assert_eq!(haiku.jobs, 10);
    assert_eq!(haiku.first_run_rate, 0.9);
    assert!(!haiku.under_bar);
    // They still show in the status counts.
    assert_eq!(r.jobs_by_status["quota"], 2);
    assert_eq!(r.jobs_by_status["unavailable"], 2);
}

#[test]
fn a_done_job_after_a_retry_is_a_job_but_not_a_first_run() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 3, 0);
    let e = entry(
        NOW - 10,
        "claude-haiku-5-5",
        Mode::Write,
        "done",
        Outcome::AfterRetry,
    );
    record::append(&env, &e).unwrap();

    let r = report::build(&env, NOW, 30);

    let haiku = line(&r, "claude-haiku-5-5", Mode::Write);
    assert_eq!(haiku.jobs, 4);
    assert_eq!(haiku.first_run_rate, 0.75);
}

#[test]
fn the_rate_covers_the_last_50_jobs_whatever_the_period() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    // Old failures, then 50 clean jobs: the record keeps the last 50.
    for _ in 0..5 {
        let e = entry(
            NOW - 90 * DAY,
            "claude-haiku-5-5",
            Mode::Write,
            "failed",
            Outcome::Failed,
        );
        record::append(&env, &e).unwrap();
    }
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 50, 0);

    let r = report::build(&env, NOW, 7);

    let haiku = line(&r, "claude-haiku-5-5", Mode::Write);
    assert_eq!(haiku.jobs, 50);
    assert_eq!(haiku.first_run_rate, 1.0);
    assert!(haiku.offer_harder);
}

#[test]
fn jobs_by_status_and_repo_cover_only_the_period() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let m = "claude-haiku-5-5";
    let mut recent = entry(NOW - 2 * DAY, m, Mode::Write, "done", Outcome::FirstRun);
    recent.repo = "aaaaaaaaaaaaaaaa".to_string();
    let mut also = entry(NOW - DAY, m, Mode::Write, "failed", Outcome::Failed);
    also.repo = "aaaaaaaaaaaaaaaa".to_string();
    let mut other = entry(NOW - DAY, m, Mode::Read, "done", Outcome::FirstRun);
    other.repo = "bbbbbbbbbbbbbbbb".to_string();
    let mut old = entry(NOW - 40 * DAY, m, Mode::Write, "done", Outcome::FirstRun);
    old.repo = "cccccccccccccccc".to_string();
    for e in [&old, &recent, &also, &other] {
        record::append(&env, e).unwrap();
    }

    let r = report::build(&env, NOW, 30);

    assert_eq!(r.days, 30);
    assert_eq!(r.jobs_by_status["done"], 2);
    assert_eq!(r.jobs_by_status["failed"], 1);
    assert_eq!(r.by_repo["aaaaaaaaaaaaaaaa"], 2);
    assert_eq!(r.by_repo["bbbbbbbbbbbbbbbb"], 1);
    assert!(!r.by_repo.contains_key("cccccccccccccccc"));
}

#[test]
fn spend_is_listed_per_connection_and_month() {
    assert_eq!(spend::month_of(NOW), "2026-12");
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    spend::add(&env, "other", "2026-12", 0.25).unwrap();
    spend::add(&env, "main", "2026-12", 2.0).unwrap();
    spend::add(&env, "main", "2026-11", 1.5).unwrap();
    spend::add(&env, "main", "2026-08", 9.0).unwrap();

    let r = report::build(&env, NOW, 30);

    let expected = vec![
        ("main".to_string(), "2026-11".to_string(), 1.5),
        ("main".to_string(), "2026-12".to_string(), 2.0),
        ("other".to_string(), "2026-12".to_string(), 0.25),
    ];
    assert_eq!(
        r.spend, expected,
        "the month of August is before the period"
    );
    let text = report::render_text(&r);
    assert!(text.contains("main 2026-11"), "{text}");
    assert!(text.contains("main 2026-12"), "{text}");
    assert!(text.contains("other 2026-12"), "{text}");
}

#[test]
fn an_unknown_console_cost_is_counted_and_never_shown_as_zero() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let m = "claude-haiku-5-5";
    let mut unknown = entry(NOW - 10, m, Mode::Write, "done", Outcome::FirstRun);
    unknown.cost_usd = None;
    let known = entry(NOW - 10, m, Mode::Write, "done", Outcome::FirstRun);
    // A quota run never ran the model: no cost to report either way.
    let mut quota = entry(NOW - 10, m, Mode::Write, "quota", Outcome::Failed);
    quota.cost_usd = None;
    // A Go run has no cost; its tokens are the measure. Its result cost is ignored (R8).
    let mut go = entry(
        NOW - 10,
        "glm-5.3-flash",
        Mode::Write,
        "done",
        Outcome::FirstRun,
    );
    go.connection = None;
    go.cost_usd = Some(9.87);
    for e in [&unknown, &known, &quota, &go] {
        record::append(&env, e).unwrap();
    }

    let r = report::build(&env, NOW, 30);

    assert_eq!(r.unknown_cost_jobs, 1);
    assert!(r.spend.is_empty(), "the spend store is empty");
    let text = report::render_text(&r);
    assert!(text.contains("unknown cost"), "{text}");
    assert!(!text.contains("9.87"), "{text}");
    assert!(!text.contains("$0.00"), "{text}");
}

#[test]
fn go_points_come_from_the_usage_log() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    write_usage(
        &env,
        &[
            // Before the period: not the first figure.
            usage(NOW - 60 * DAY, "glm-5.3-flash", 1, "10"),
            usage(NOW - 20 * DAY, "glm-5.3-flash", 1, "40"),
            // No monthly figure: skipped for the points.
            usage(NOW - 10 * DAY, "glm-5.3-flash", 1, "null"),
            "this line is not JSON".to_string(),
            usage(NOW - DAY, "glm-5.3-flash", 1, "47"),
        ],
    );

    let r = report::build(&env, NOW, 30);

    assert_eq!(r.go_monthly_points, Some(7.0));
    let text = report::render_text(&r);
    assert!(text.contains("+7"), "{text}");
}

#[test]
fn a_meter_reset_inside_the_period_adds_the_new_month_and_never_goes_negative() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    // 40 to 47 and 47 to 80 rise by 40; 80 to 20 is a reset, so the 20 is new use; 20 to 30 rises
    // by 10. The last minus the first would be -10.
    write_usage(
        &env,
        &[
            usage(NOW - 6 * DAY, "glm-5.3-flash", 1, "40"),
            usage(NOW - 5 * DAY, "glm-5.3-flash", 1, "47"),
            usage(NOW - 4 * DAY, "glm-5.3-flash", 1, "80"),
            usage(NOW - 3 * DAY, "glm-5.3-flash", 1, "20"),
            usage(NOW - 2 * DAY, "glm-5.3-flash", 1, "30"),
        ],
    );

    let r = report::build(&env, NOW, 7);

    assert_eq!(r.go_monthly_points, Some(70.0));
    assert!(report::render_text(&r).contains("+70"));
}

#[test]
fn go_points_are_rounded_to_one_decimal() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    write_usage(
        &env,
        &[
            usage(NOW - 2 * DAY, "glm-5.3-flash", 1, "12.34"),
            usage(NOW - DAY, "glm-5.3-flash", 1, "20.01"),
        ],
    );

    let r = report::build(&env, NOW, 7);

    assert_eq!(r.go_monthly_points, Some(7.7));
}

#[test]
fn a_long_stretch_on_quota_does_not_push_real_runs_out_of_the_rate() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 18, 2);
    for i in 0..80 {
        let status = if i % 2 == 0 { "quota" } else { "unavailable" };
        let e = entry(
            NOW - 10,
            "claude-haiku-5-5",
            Mode::Write,
            status,
            Outcome::Failed,
        );
        record::append(&env, &e).unwrap();
    }

    let r = report::build(&env, NOW, 7);

    let haiku = line(&r, "claude-haiku-5-5", Mode::Write);
    assert_eq!(haiku.jobs, 20);
    assert_eq!(haiku.first_run_rate, 0.9);
    assert!(haiku.offer_harder);
}

#[test]
fn the_text_counts_jobs_that_started_a_worker() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 2, 1);

    let text = report::render_text(&report::build(&env, NOW, 7));

    assert!(
        text.contains("Jobs that started a worker: 3 (done 2, failed 1)"),
        "{text}"
    );
}

#[test]
fn go_points_are_unknown_without_two_readings() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    assert_eq!(report::build(&env, NOW, 30).go_monthly_points, None);

    write_usage(&env, &[usage(NOW - DAY, "glm-5.3-flash", 1, "47")]);
    let r = report::build(&env, NOW, 30);
    assert_eq!(r.go_monthly_points, None);
    let text = report::render_text(&r);
    assert!(text.contains("unknown"), "{text}");
}

#[test]
fn go_tokens_add_up_per_model_in_the_period() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    write_usage(
        &env,
        &[
            usage(NOW - 60 * DAY, "glm-5.3-flash", 1000, "1"),
            usage(NOW - 2 * DAY, "glm-5.3-flash", 4, "2"),
            usage(NOW - DAY, "glm-5.3-flash", 5, "3"),
            usage(NOW - DAY, "kimi-k3", 7, "3"),
        ],
    );

    let r = report::build(&env, NOW, 30);

    assert_eq!(
        r.go_tokens["glm-5.3-flash"],
        Tokens {
            input: 20,
            cache_read: 40,
            cache_write: 60,
            output: 9
        }
    );
    assert_eq!(r.go_tokens["kimi-k3"].output, 7);
    assert_eq!(r.go_tokens.len(), 2);
}

#[test]
fn an_empty_home_gives_an_empty_report() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());

    let r = report::build(&env, NOW, 30);

    assert!(r.jobs_by_status.is_empty());
    assert!(r.models.is_empty());
    assert!(r.spend.is_empty());
    assert!(r.go_tokens.is_empty());
    assert_eq!(r.go_monthly_points, None);
    assert!(r.by_repo.is_empty());
    assert_eq!(r.unknown_cost_jobs, 0);
    let text = report::render_text(&r);
    assert!(text.contains("30 days"), "{text}");
}

#[test]
fn the_text_shows_numbers_and_never_warns_against_a_limit() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 18, 2);
    add_jobs(&env, "kimi-k3", Mode::Read, 10, 10);
    spend::add(&env, "main", "2026-12", 100.0).unwrap();
    write_usage(
        &env,
        &[
            usage(NOW - 2 * DAY, "kimi-k3", 4, "20"),
            usage(NOW - DAY, "kimi-k3", 4, "99"),
        ],
    );

    let text = report::render_text(&report::build(&env, NOW, 30));

    let lower = text.to_lowercase();
    for word in ["limit", "budget", "warn", "exceed", "cap "] {
        assert!(!lower.contains(word), "{word} in:\n{text}");
    }
    assert!(
        text.contains("under the"),
        "a model under its bar is said so:\n{text}"
    );
}

#[test]
fn the_json_has_every_field_and_a_null_for_unknown_points() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 18, 2);
    spend::add(&env, "main", "2026-12", 2.5).unwrap();

    let text = report::render_json(&report::build(&env, NOW, 30));

    let v = json::loads(&text).unwrap();
    let o = v.as_object().unwrap();
    assert_eq!(o.get("days").and_then(Value::as_i64), Some(30));
    assert!(o.get("go_monthly_points").unwrap().is_null());
    assert_eq!(o.get("unknown_cost_jobs").and_then(Value::as_i64), Some(0));
    let model = o.get("models").unwrap().as_array().unwrap()[0]
        .as_object()
        .unwrap();
    assert_eq!(
        model.get("model").and_then(Value::as_str),
        Some("claude-haiku-5-5")
    );
    assert_eq!(model.get("mode").and_then(Value::as_str), Some("write"));
    assert_eq!(
        model.get("offer_harder").and_then(Value::as_bool),
        Some(true)
    );
    let spend = o.get("spend").unwrap().as_array().unwrap()[0]
        .as_object()
        .unwrap();
    assert_eq!(
        spend.get("connection").and_then(Value::as_str),
        Some("main")
    );
    assert_eq!(spend.get("month").and_then(Value::as_str), Some("2026-12"));
    assert!(o.get("jobs_by_status").unwrap().as_object().is_some());
    assert!(o.get("go_tokens").unwrap().as_object().is_some());
    assert!(o.get("by_repo").unwrap().as_object().is_some());
}

/// Canary: a key sits in the key folder, and in extra fields of the files the report reads. The
/// report neither reads the key folder nor echoes fields it does not know.
#[test]
fn the_report_never_names_a_key() {
    const CANARY: &str = "sk-canary-0a1b2c3d4e5f";
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    fs::create_dir_all(key_dir(&env)).unwrap();
    fs::write(
        key_dir(&env).join("opencode.env"),
        format!("OPENCODE_API_KEY={CANARY}\n"),
    )
    .unwrap();
    add_jobs(&env, "claude-haiku-5-5", Mode::Write, 18, 2);
    spend::add(&env, "main", "2026-12", 2.5).unwrap();
    let extra = format!(
        "{{\"ts\":{},\"model\":\"kimi-k3\",\"api_key\":\"{CANARY}\",\"tokens\":{{\"input\":1,\
         \"cache_read\":2,\"cache_write\":3,\"output\":4}},\"rolling_pct\":1,\"weekly_pct\":1,\
         \"monthly_pct\":5,\"authorization\":\"Bearer {CANARY}\"}}",
        NOW - DAY
    );
    write_usage(&env, &[extra]);

    let r = report::build(&env, NOW, 30);

    for text in [report::render_text(&r), report::render_json(&r)] {
        assert!(!text.contains(CANARY), "{text}");
        assert!(!text.contains("api_key"), "{text}");
        assert!(!text.contains("Bearer"), "{text}");
    }
}
