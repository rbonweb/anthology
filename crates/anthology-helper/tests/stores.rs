//! The local stores: record, spend and connection state, with file locking.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use anthology_core::Env;
use anthology_helper::config::Mode;
use anthology_helper::record::{self, Entry, Outcome};
use anthology_helper::spend;
use anthology_helper::status;
use anthology_helper::store::{self, Tokens};
use anthology_pycompat::json::Value;

fn env_in(dir: &Path) -> Env {
    Env::default().with("CLAUDE_CONFIG_DIR", dir.to_str().unwrap())
}

fn helper_folder(dir: &Path) -> PathBuf {
    dir.join("anthology").join("helper")
}

fn helper_file(dir: &Path, name: &str) -> PathBuf {
    helper_folder(dir).join(name)
}

fn entry(ts: i64, model: &str, mode: Mode) -> Entry {
    Entry {
        ts,
        engine: "claude-code".to_string(),
        model: model.to_string(),
        mode,
        repo: "0123456789abcdef".to_string(),
        outcome: Outcome::FirstRun,
        status: "done".to_string(),
        tokens: Tokens {
            input: 10,
            cache_read: 20,
            cache_write: 30,
            output: 40,
        },
        secs: 7,
        cost_usd: None,
        connection: None,
        branch: None,
        commit: None,
    }
}

#[test]
fn parallel_spend_adds_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let env = Arc::new(env_in(dir.path()));
    let workers: Vec<_> = (0..8)
        .map(|_| {
            let env = Arc::clone(&env);
            thread::spawn(move || {
                for _ in 0..25 {
                    spend::add(&env, "main", "2026-12", 0.5).unwrap();
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    let totals = spend::totals(&env);
    assert_eq!(
        totals,
        vec![("main".to_string(), "2026-12".to_string(), 100.0)]
    );
}

#[test]
fn the_record_keeps_fifty_per_model_and_mode() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    for ts in 0..60 {
        record::append(&env, &entry(ts, "haiku", Mode::Write)).unwrap();
    }
    for ts in 100..103 {
        record::append(&env, &entry(ts, "haiku", Mode::Read)).unwrap();
    }
    let all = record::load(&env);
    let writes: Vec<i64> = all
        .iter()
        .filter(|e| e.mode == Mode::Write)
        .map(|e| e.ts)
        .collect();
    let reads: Vec<i64> = all
        .iter()
        .filter(|e| e.mode == Mode::Read)
        .map(|e| e.ts)
        .collect();
    assert_eq!(record::KEEP, 50);
    assert_eq!(writes, (10..60).collect::<Vec<i64>>());
    assert_eq!(reads, vec![100, 101, 102]);
}

#[test]
fn quota_and_unavailable_entries_never_push_out_runs_of_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    // 30 runs (done and failed), then a long stretch on quota and with no service.
    for ts in 0..30 {
        let mut e = entry(ts, "haiku", Mode::Write);
        if ts % 3 == 0 {
            e.status = "failed".to_string();
            e.outcome = Outcome::Failed;
        }
        record::append(&env, &e).unwrap();
    }
    for ts in 100..180 {
        let mut e = entry(ts, "haiku", Mode::Write);
        e.status = if ts % 2 == 0 { "quota" } else { "unavailable" }.to_string();
        e.outcome = Outcome::Failed;
        record::append(&env, &e).unwrap();
    }
    let all = record::load(&env);
    let ran: Vec<i64> = all
        .iter()
        .filter(|e| e.status == "done" || e.status == "failed")
        .map(|e| e.ts)
        .collect();
    assert_eq!(ran, (0..30).collect::<Vec<i64>>(), "every run is kept");
    assert_eq!(
        all.len(),
        record::KEEP,
        "the rest of the room goes to the newest others"
    );
    let others: Vec<i64> = all
        .iter()
        .filter(|e| e.status == "quota" || e.status == "unavailable")
        .map(|e| e.ts)
        .collect();
    assert_eq!(others, (160..180).collect::<Vec<i64>>());

    // Fifty more runs push the older runs out, and the others with them.
    for ts in 200..250 {
        record::append(&env, &entry(ts, "haiku", Mode::Write)).unwrap();
    }
    let all = record::load(&env);
    assert_eq!(
        all.iter().map(|e| e.ts).collect::<Vec<_>>(),
        (200..250).collect::<Vec<i64>>()
    );
}

#[test]
fn another_model_does_not_push_out_a_models_entries() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    record::append(&env, &entry(1, "haiku", Mode::Write)).unwrap();
    for ts in 10..70 {
        record::append(&env, &entry(ts, "sonnet", Mode::Write)).unwrap();
    }
    let all = record::load(&env);
    assert_eq!(all.iter().filter(|e| e.model == "haiku").count(), 1);
    assert_eq!(all.iter().filter(|e| e.model == "sonnet").count(), 50);
}

#[test]
fn an_entry_round_trips_with_every_field() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let full = Entry {
        outcome: Outcome::AfterRetry,
        cost_usd: Some(0.0125),
        connection: Some("work".to_string()),
        branch: Some("helper/x".to_string()),
        commit: Some("abc123".to_string()),
        ..entry(5, "glm-5.3-flash", Mode::Read)
    };
    let failed = Entry {
        outcome: Outcome::Failed,
        ..entry(6, "glm-5.3-flash", Mode::Read)
    };
    record::append(&env, &full).unwrap();
    record::append(&env, &failed).unwrap();
    assert_eq!(record::load(&env), vec![full, failed]);
}

#[test]
fn a_failed_mark_clears() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    assert!(status::failed(&env).is_empty());
    status::mark_failed(&env, "work", "quota exhausted", 1_000).unwrap();
    status::mark_failed(&env, "home", "bad key", 2_000).unwrap();
    let failed = status::failed(&env);
    assert_eq!(failed.len(), 2);
    assert_eq!(failed["work"], ("quota exhausted".to_string(), 1_000));
    status::clear(&env, "work").unwrap();
    let failed = status::failed(&env);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed["home"], ("bad key".to_string(), 2_000));
    status::clear(&env, "never-marked").unwrap();
    assert_eq!(status::failed(&env).len(), 1);
}

#[test]
fn only_a_mark_with_a_passed_reset_time_expires() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    status::mark_failed_until(&env, "past", "quota", 100, Some(1_000)).unwrap();
    status::mark_failed_until(&env, "now", "quota", 100, Some(2_000)).unwrap();
    status::mark_failed_until(&env, "future", "quota", 100, Some(3_000)).unwrap();
    status::mark_failed_until(&env, "open", "quota", 100, None).unwrap();
    status::mark_failed(&env, "credit", "credit", 100).unwrap();

    status::clear_expired(&env, 2_000).unwrap();
    let left: Vec<String> = status::failed(&env).into_keys().collect();
    assert_eq!(left, ["credit", "future", "open"]);
    // What stays keeps its reason and time.
    assert_eq!(status::failed(&env)["future"], ("quota".to_string(), 100));

    // A later clock clears the rest that has a time; the others stay for ever.
    status::clear_expired(&env, i64::MAX).unwrap();
    let left: Vec<String> = status::failed(&env).into_keys().collect();
    assert_eq!(left, ["credit", "open"]);
}

#[test]
fn a_second_mark_replaces_the_reset_time_of_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    status::mark_failed_until(&env, "a", "quota", 100, Some(1_000)).unwrap();
    status::mark_failed(&env, "a", "credit", 200).unwrap();
    status::clear_expired(&env, 5_000).unwrap();
    assert_eq!(status::failed(&env)["a"], ("credit".to_string(), 200));
}

#[test]
fn clearing_expired_marks_with_no_file_is_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    status::clear_expired(&env, 5_000).unwrap();
    assert!(status::failed(&env).is_empty());
}

#[test]
fn the_month_rolls_over() {
    // 2027-01-01T00:00:00Z is 1798761600.
    assert_eq!(spend::month_of(1_798_761_599), "2026-12");
    assert_eq!(spend::month_of(1_798_761_600), "2027-01");
    assert_eq!(spend::month_of(0), "1970-01");
    // 2024-02-29T00:00:00Z, a leap day.
    assert_eq!(spend::month_of(1_709_164_800), "2024-02");
}

#[test]
fn spend_is_kept_per_connection_and_month() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    spend::add(&env, "work", "2026-11", 1.0).unwrap();
    spend::add(&env, "work", "2026-12", 2.0).unwrap();
    spend::add(&env, "home", "2026-12", 4.0).unwrap();
    spend::add(&env, "work", "2026-12", 0.5).unwrap();
    let totals = spend::totals(&env);
    let want = |c: &str, m: &str, v: f64| (c.to_string(), m.to_string(), v);
    assert_eq!(totals.len(), 3);
    assert!(totals.contains(&want("work", "2026-11", 1.0)));
    assert!(totals.contains(&want("work", "2026-12", 2.5)));
    assert!(totals.contains(&want("home", "2026-12", 4.0)));
}

#[test]
fn an_unreadable_store_starts_empty_and_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    for garbage in [&b"{not json"[..], b"\xff\xfe\x00", b"[1, 2]", b""] {
        let path = helper_file(dir.path(), "spend.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, garbage).unwrap();
        assert!(spend::totals(&env).is_empty());
        spend::add(&env, "main", "2026-12", 3.0).unwrap();
        assert_eq!(
            spend::totals(&env),
            vec![("main".to_string(), "2026-12".to_string(), 3.0)]
        );
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn a_missing_store_reads_as_an_empty_object() {
    let dir = tempfile::tempdir().unwrap();
    let v = store::read_json(&dir.path().join("none.json"));
    assert!(v.as_object().is_some_and(|m| m.is_empty()));
}

#[test]
fn update_json_writes_a_private_file_and_leaves_a_lock_beside_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deep").join("x.json");
    store::update_json(&path, |v| {
        if let Some(m) = v.as_object_mut() {
            m.insert("k".to_string(), Value::Bool(true));
        }
    })
    .unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(dir.path().join("deep").join("x.json.lock").exists());
    let v = store::read_json(&path);
    assert_eq!(v.as_object().unwrap().get("k"), Some(&Value::Bool(true)));
}

#[test]
fn repo_hash_is_sixteen_hex_characters_of_the_canonical_path() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let h = record::repo_hash(&a);
    assert_eq!(h.len(), 16);
    assert!(h.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    assert_eq!(h, record::repo_hash(&a));
    assert_ne!(h, record::repo_hash(&b));
    // A path with a dot segment canonicalizes to the same hash.
    assert_eq!(h, record::repo_hash(&a.join("..").join("a")));
}

// Store and spend hardening (Task 12 fix-up).

#[test]
fn spend_add_rejects_a_value_that_is_not_a_finite_amount_of_at_least_zero() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01] {
        let err = spend::add(&env, "main", "2026-12", bad).unwrap_err();
        assert!(err.contains("usd"), "{err}");
    }
    assert!(spend::totals(&env).is_empty());
    spend::add(&env, "main", "2026-12", 0.0).unwrap();
    assert_eq!(
        spend::totals(&env),
        vec![("main".to_string(), "2026-12".to_string(), 0.0)]
    );
}

#[test]
fn spend_totals_come_back_sorted_by_connection_then_month() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    // The store is written sorted, but a hand-edited file need not be.
    let path = helper_file(dir.path(), "spend.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        br#"{"zeta": {"2026-12": 1.0, "2026-02": 4.0}, "alpha": {"2026-12": 2.0, "2026-01": 3.0}}"#,
    )
    .unwrap();
    let keys: Vec<(String, String)> = spend::totals(&env)
        .into_iter()
        .map(|(c, m, _)| (c, m))
        .collect();
    let want: Vec<(String, String)> = [
        ("alpha", "2026-01"),
        ("alpha", "2026-12"),
        ("zeta", "2026-02"),
        ("zeta", "2026-12"),
    ]
    .iter()
    .map(|(c, m)| (c.to_string(), m.to_string()))
    .collect();
    assert_eq!(keys, want);
}

#[test]
fn the_helper_folder_is_created_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    spend::add(&env, "main", "2026-12", 1.0).unwrap();
    let folder = helper_folder(dir.path());
    let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn a_lock_that_is_a_link_is_refused_and_its_target_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let store_path = helper_file(dir.path(), "spend.json");
    std::fs::create_dir_all(store_path.parent().unwrap()).unwrap();
    let target = dir.path().join("precious.txt");
    std::fs::write(&target, b"keep me").unwrap();
    std::os::unix::fs::symlink(&target, helper_file(dir.path(), "spend.json.lock")).unwrap();
    assert!(spend::add(&env, "main", "2026-12", 1.0).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"keep me");
    assert!(!store_path.exists());
}

#[test]
fn a_lock_that_is_not_a_regular_file_is_refused_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let lock = helper_file(dir.path(), "spend.json.lock");
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    // A named pipe with no reader would block a plain write open forever.
    let made = std::process::Command::new("mkfifo").arg(&lock).status();
    assert!(made.unwrap().success());
    assert!(spend::add(&env, "main", "2026-12", 1.0).is_err());
}

#[test]
fn a_helper_folder_that_is_a_link_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::create_dir_all(dir.path().join("anthology")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, helper_folder(dir.path())).unwrap();
    let err = spend::add(&env, "main", "2026-12", 1.0).unwrap_err();
    assert!(err.contains("not a folder"), "{err}");
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn an_unreadable_store_is_kept_as_a_private_bad_copy_before_it_is_reset() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let path = helper_file(dir.path(), "spend.json");
    let bad = helper_file(dir.path(), "spend.json.bad");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // A good store leaves no copy.
    spend::add(&env, "main", "2026-12", 1.0).unwrap();
    assert!(!bad.exists());
    for garbage in [&b"{not json"[..], b"\xff\xfe\x00", b"[1, 2]"] {
        std::fs::write(&path, garbage).unwrap();
        spend::add(&env, "main", "2026-12", 3.0).unwrap();
        assert_eq!(std::fs::read(&bad).unwrap(), garbage);
        assert_eq!(
            std::fs::metadata(&bad).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            spend::totals(&env),
            vec![("main".to_string(), "2026-12".to_string(), 3.0)]
        );
    }
}

#[test]
fn an_empty_store_file_leaves_no_bad_copy() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path());
    let path = helper_file(dir.path(), "spend.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"").unwrap();
    spend::add(&env, "main", "2026-12", 1.0).unwrap();
    assert!(!helper_file(dir.path(), "spend.json.bad").exists());
}
