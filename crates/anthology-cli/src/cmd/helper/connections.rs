//! `anthology helper connections`: list, add, remove, enable, disable and reorder the Console
//! connections, check them with one call each, and look for new provider ids.
//!
//! Every command prints one JSON object on stdout: exit 0 with `{"ok":true,…}`, or exit 1 with
//! `{"ok":false,"error":…}` (a bad argument is an error too). A change is saved only after
//! `config::validate` accepts the whole config.

use std::ffi::OsString;
use std::thread;

use anthology_core::{Env, clock};
use anthology_helper::config::{self, Connection, HelperConfig, Role};
use anthology_helper::failover::Failure;
use anthology_helper::http::{self, CheckResult, Endpoints};
use anthology_helper::keyfile;
use anthology_helper::pairing::Endpoint;
use anthology_helper::plugin_option;
use anthology_helper::session_check;
use anthology_helper::status;
use anthology_pycompat::json::{self, Int, Map, Value};

use super::config_lock::lock_config;
use crate::cmd::Output;

const USAGE: &str = "usage: anthology helper connections list | add <id> --label <label> | remove <id> | enable <id> | disable <id> | move <id> <position> | check [<id>] | discover [--add]";

/// The test console URL. Read only in debug builds, so a release binary never has the override.
#[cfg(debug_assertions)]
const TEST_CONSOLE: &str = "ANTHOLOGY_HELPER_TEST_CONSOLE";

pub fn run(args: &[OsString]) -> Output {
    run_with(args, &Env::from_process())
}

fn run_with(args: &[OsString], env: &Env) -> Output {
    let (code, doc) = match execute(args, env) {
        Ok(mut doc) => {
            doc.insert("ok".to_string(), Value::Bool(true));
            (0, doc)
        }
        Err(error) => {
            let mut doc = Map::new();
            doc.insert("ok".to_string(), Value::Bool(false));
            doc.insert("error".to_string(), Value::Str(error));
            (1, doc)
        }
    };
    let mut text = json::dumps(&Value::Object(doc), &json::PY_DEFAULT_UNICODE);
    text.push('\n');
    Output {
        stdout: text.into_bytes(),
        code,
        ..Output::default()
    }
}

/// What the user asked for.
enum Cmd {
    List,
    Add { id: String, label: String },
    Remove(String),
    Enable(String),
    Disable(String),
    Move { id: String, position: usize },
    Check(Option<String>),
    Discover { add: bool },
}

fn parse(args: &[OsString]) -> Result<Cmd, String> {
    let args: Vec<&str> = args
        .iter()
        .map(|a| a.to_str().ok_or("arguments must be UTF-8 text".to_string()))
        .collect::<Result<_, _>>()?;
    let Some((sub, rest)) = args.split_first() else {
        return Err(USAGE.to_string());
    };
    // A flag starts with two dashes; anything else is a value, so an id may start with one dash.
    let mut flags: Vec<&str> = Vec::new();
    let mut label: Option<&str> = None;
    let mut positional: Vec<&str> = Vec::new();
    let mut it = rest.iter();
    while let Some(&arg) = it.next() {
        match arg {
            "--label" if *sub == "add" => match it.next() {
                Some(&v) if label.is_none() => label = Some(v),
                _ => return Err("add needs exactly one --label <label>".to_string()),
            },
            "--add" if *sub == "discover" => flags.push(arg),
            _ if arg.starts_with("--") => return Err(format!("unknown flag {arg:?}\n{USAGE}")),
            _ => positional.push(arg),
        }
    }
    let count = |n: usize| -> Result<(), String> {
        if positional.len() == n {
            Ok(())
        } else {
            Err(format!("{sub} takes {n} argument(s) here\n{USAGE}"))
        }
    };
    let one = |i: usize| positional[i].to_string();
    match *sub {
        "list" => count(0).map(|()| Cmd::List),
        "add" => {
            count(1)?;
            let label = label.ok_or("add needs --label <label>")?;
            Ok(Cmd::Add {
                id: one(0),
                label: label.to_string(),
            })
        }
        "remove" => count(1).map(|()| Cmd::Remove(one(0))),
        "enable" => count(1).map(|()| Cmd::Enable(one(0))),
        "disable" => count(1).map(|()| Cmd::Disable(one(0))),
        "move" => {
            count(2)?;
            let position = positional[1]
                .parse::<usize>()
                .ok()
                .filter(|p| *p >= 1)
                .ok_or("the position must be a whole number, 1 or more")?;
            Ok(Cmd::Move {
                id: one(0),
                position,
            })
        }
        "check" => match positional.len() {
            0 => Ok(Cmd::Check(None)),
            1 => Ok(Cmd::Check(Some(one(0)))),
            _ => Err(format!("check takes at most one id\n{USAGE}")),
        },
        "discover" => count(0).map(|()| Cmd::Discover {
            add: !flags.is_empty(),
        }),
        other => Err(format!("unknown command: connections {other}\n{USAGE}")),
    }
}

fn execute(args: &[OsString], env: &Env) -> Result<Map, String> {
    let cmd = parse(args)?;
    // While the plugin option holds ids it is the list: these commands would only be undone by
    // the next session start.
    let edits_list = matches!(
        cmd,
        Cmd::Add { .. } | Cmd::Remove(_) | Cmd::Move { .. } | Cmd::Discover { add: true }
    );
    if edits_list && plugin_option::controls_list(env) {
        return Err(format!(
            "the plugin option {} of the Anthology plugin controls the connection list (its ids and their order); change it {}. To manage the list with this command instead, clear the option the same way, then start a new session. enable, disable and check still work",
            plugin_option::OPTION_KEY,
            plugin_option::WHERE_TO_SET
        ));
    }
    // A change reads, edits and writes the config under one lock, so two at once lose nothing.
    let changes = !matches!(
        cmd,
        Cmd::List | Cmd::Check(_) | Cmd::Discover { add: false }
    );
    let _lock = if changes { lock_config(env)? } else { None };
    let mut cfg = config::load(env)?
        .ok_or("no helper config yet; run anthology helper setup first".to_string())?;
    match cmd {
        Cmd::List => Ok(listing(env, &cfg)),
        Cmd::Add { id, label } => {
            if cfg.connections.iter().any(|c| c.id == id) {
                return Err(format!("connection {id:?} is already listed"));
            }
            cfg.connections.push(Connection {
                id,
                label,
                enabled: true,
            });
            save(env, &cfg)?;
            Ok(listing(env, &cfg))
        }
        Cmd::Remove(id) => {
            let at = position_of(&cfg, &id)?;
            cfg.connections.remove(at);
            save(env, &cfg)?;
            // A mark left behind would reappear if the id were added again.
            let _ = status::clear(env, &id);
            Ok(listing(env, &cfg))
        }
        Cmd::Enable(id) => set_enabled(env, &mut cfg, &id, true),
        Cmd::Disable(id) => set_enabled(env, &mut cfg, &id, false),
        Cmd::Move { id, position } => {
            let at = position_of(&cfg, &id)?;
            if position > cfg.connections.len() {
                return Err(format!(
                    "the position must be 1 to {}",
                    cfg.connections.len()
                ));
            }
            let conn = cfg.connections.remove(at);
            cfg.connections.insert(position - 1, conn);
            save(env, &cfg)?;
            Ok(listing(env, &cfg))
        }
        Cmd::Check(only) => check(env, &cfg, only.as_deref()),
        Cmd::Discover { add } => {
            // The listing makes no call, so it needs no key and the key file is not read.
            let listed = http::list_provider_ids(&endpoints(env));
            discover_with(env, &mut cfg, listed, add)
        }
    }
}

fn position_of(cfg: &HelperConfig, id: &str) -> Result<usize, String> {
    cfg.connections
        .iter()
        .position(|c| c.id == id)
        .ok_or_else(|| format!("connection {id:?} is not listed"))
}

fn set_enabled(env: &Env, cfg: &mut HelperConfig, id: &str, enabled: bool) -> Result<Map, String> {
    let at = position_of(cfg, id)?;
    cfg.connections[at].enabled = enabled;
    save(env, cfg)?;
    Ok(listing(env, cfg))
}

/// Saves the config when `config::validate` finds nothing wrong with it.
fn save(env: &Env, cfg: &HelperConfig) -> Result<(), String> {
    let problems = config::validate(cfg);
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    config::save(env, cfg)
}

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

/// `{"connections": [{id, label, enabled, failed}]}`: `failed` is `{reason, ts}` or null.
fn listing(env: &Env, cfg: &HelperConfig) -> Map {
    let failed = status::failed(env);
    let rows = cfg
        .connections
        .iter()
        .map(|c| {
            let mark = match failed.get(&c.id) {
                Some((reason, ts)) => {
                    let mut m = Map::new();
                    m.insert("reason".to_string(), text(reason));
                    m.insert("ts".to_string(), Value::Int(Int::Small(*ts)));
                    Value::Object(m)
                }
                None => Value::Null,
            };
            let mut m = Map::new();
            m.insert("id".to_string(), text(&c.id));
            m.insert("label".to_string(), text(&c.label));
            m.insert("enabled".to_string(), Value::Bool(c.enabled));
            m.insert("failed".to_string(), mark);
            Value::Object(m)
        })
        .collect();
    let mut doc = Map::new();
    doc.insert("connections".to_string(), Value::Array(rows));
    doc
}

/// The key. The error names the file, never the value.
fn key_of(env: &Env, cfg: &HelperConfig) -> Result<keyfile::Secret, String> {
    keyfile::read_key(env, &cfg.key_file, &cfg.key_var)
        .map_err(|e| format!("cannot use the key file {}: {e}", cfg.key_file))
}

/// The proxy of this process: `HTTPS_PROXY`, else `https_proxy`; `None` when both are unset or
/// empty. The URL may hold credentials, so nothing here prints it.
fn proxy_of(env: &Env) -> Option<String> {
    ["HTTPS_PROXY", "https_proxy"]
        .into_iter()
        .filter_map(|name| env.get(name))
        .find(|value| !value.is_empty())
        .map(str::to_string)
}

fn endpoints(env: &Env) -> Endpoints {
    with_test_console(
        Endpoints {
            proxy: proxy_of(env),
            ..Endpoints::default()
        },
        env,
    )
}

#[cfg(debug_assertions)]
fn with_test_console(mut ep: Endpoints, env: &Env) -> Endpoints {
    if let Some(url) = env.get(TEST_CONSOLE) {
        ep.console = url.to_string();
    }
    ep
}

#[cfg(not(debug_assertions))]
fn with_test_console(ep: Endpoints, _env: &Env) -> Endpoints {
    ep
}

fn failure_word(f: &Failure) -> &'static str {
    match f {
        Failure::Credit => "credit",
        Failure::Auth => "auth",
        Failure::Access => "access",
        Failure::Quota { .. } => "quota",
        Failure::Down => "down",
    }
}

/// One check call per connection, each on its own thread: a call can take 30 seconds, so a
/// loop would take that long for every connection. Results come back in config order. A pass
/// clears the connection's failed mark; a credit, auth, access or quota failure sets it (the
/// bare word is stored); a `down` result is only reported and leaves the marks as they were.
fn check(env: &Env, cfg: &HelperConfig, only: Option<&str>) -> Result<Map, String> {
    let spec = cfg
        .roles
        .get(&Role::Default)
        .ok_or("there is no default role to check the connections with")?;
    if spec.endpoint != Endpoint::Console {
        return Err("the default role is not on the Console endpoint, so it cannot check a Console connection".to_string());
    }
    let targets: Vec<&Connection> = match only {
        Some(id) => vec![&cfg.connections[position_of(cfg, id)?]],
        None => cfg.connections.iter().filter(|c| c.enabled).collect(),
    };
    let key = key_of(env, cfg)?;
    let ep = endpoints(env);
    // This check is a fresher answer than the session-start one: the next session asks again.
    session_check::clear_cache(env);
    let outcomes: Vec<CheckResult> = thread::scope(|scope| {
        let calls: Vec<_> = targets
            .iter()
            .map(|c| scope.spawn(|| http::console_check(&ep, &key, &c.id, &spec.model)))
            .collect();
        calls
            .into_iter()
            .map(|call| {
                call.join().unwrap_or_else(|_| CheckResult::Failed {
                    failure: Failure::Down,
                    detail: "the check call stopped unexpectedly".to_string(),
                })
            })
            .collect()
    });
    let now = clock::now_epoch().floor() as i64;
    let mut results = Vec::new();
    for (conn, outcome) in targets.iter().zip(outcomes) {
        let mut row = Map::new();
        row.insert("id".to_string(), text(&conn.id));
        match outcome {
            CheckResult::Ok => {
                status::clear(env, &conn.id)?;
                row.insert("ok".to_string(), Value::Bool(true));
            }
            CheckResult::Failed { failure, detail } => {
                let word = failure_word(&failure);
                // As the runner does: only a failure the user must act on sets a mark. Being
                // offline, a timeout or a 5xx says nothing about the connection, and a mark
                // would leave `helper run` with no candidates.
                if !matches!(failure, Failure::Down) {
                    status::mark_failed(env, &conn.id, word, now)?;
                }
                row.insert("ok".to_string(), Value::Bool(false));
                row.insert("reason".to_string(), text(word));
                row.insert("detail".to_string(), Value::Str(detail));
            }
        }
        results.push(Value::Object(row));
    }
    let mut doc = Map::new();
    doc.insert("results".to_string(), Value::Array(results));
    Ok(doc)
}

/// The ids the Console listed that are not connections yet; with `add` they are saved, each with
/// its id as the label. When the Console lists nothing, the error says so and nothing changes.
fn discover_with(
    env: &Env,
    cfg: &mut HelperConfig,
    listed: Result<Vec<String>, String>,
    add: bool,
) -> Result<Map, String> {
    let found = listed?;
    let mut new: Vec<String> = Vec::new();
    for id in &found {
        if !cfg.connections.iter().any(|c| &c.id == id) && !new.contains(id) {
            new.push(id.clone());
        }
    }
    let added = add && !new.is_empty();
    if added {
        cfg.connections.extend(new.iter().map(|id| Connection {
            id: id.clone(),
            label: id.clone(),
            enabled: true,
        }));
        save(env, cfg)?;
    }
    let names = |ids: &[String]| Value::Array(ids.iter().map(|i| text(i)).collect());
    let mut doc = Map::new();
    doc.insert("found".to_string(), names(&found));
    doc.insert("new".to_string(), names(&new));
    doc.insert("added".to_string(), Value::Bool(added));
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Env, HelperConfig) {
        let dir = tempfile::tempdir().expect("tmp");
        let env = Env::default().with_os("HOME", dir.path());
        let cfg = config::defaults(
            "test.env",
            "OPENCODE_KEY",
            vec![Connection {
                id: "a".to_string(),
                label: "A".to_string(),
                enabled: true,
            }],
            false,
        );
        config::save(&env, &cfg).expect("save");
        (dir, env, cfg)
    }

    fn strings(doc: &Map, key: &str) -> Vec<String> {
        doc.get(key)
            .and_then(Value::as_array)
            .expect("array")
            .iter()
            .map(|v| v.as_str().expect("string").to_string())
            .collect()
    }

    fn ids(env: &Env) -> Vec<(String, String)> {
        config::load(env)
            .expect("load")
            .expect("config")
            .connections
            .into_iter()
            .map(|c| (c.id, c.label))
            .collect()
    }

    #[test]
    fn discover_lists_new_ids_and_adds_only_with_add() {
        let (_dir, env, mut cfg) = setup();
        let listed = || Ok(vec!["a".to_string(), "b".to_string(), "b".to_string()]);

        let doc = discover_with(&env, &mut cfg, listed(), false).expect("discover");
        assert_eq!(strings(&doc, "new"), ["b"]);
        assert_eq!(strings(&doc, "found"), ["a", "b", "b"]);
        assert_eq!(doc.get("added").and_then(Value::as_bool), Some(false));
        assert_eq!(ids(&env), [("a".to_string(), "A".to_string())]);

        let doc = discover_with(&env, &mut cfg, listed(), true).expect("discover");
        assert_eq!(doc.get("added").and_then(Value::as_bool), Some(true));
        assert_eq!(
            ids(&env),
            [
                ("a".to_string(), "A".to_string()),
                ("b".to_string(), "b".to_string())
            ]
        );

        // Nothing is new the second time, so nothing is added.
        let doc = discover_with(&env, &mut cfg, listed(), true).expect("discover");
        assert!(strings(&doc, "new").is_empty());
        assert_eq!(doc.get("added").and_then(Value::as_bool), Some(false));
        assert_eq!(ids(&env).len(), 2);
    }

    #[test]
    fn the_proxy_comes_from_the_process_env() {
        let url = "http://user:pw@proxy.invalid:3128";
        let lower = "http://lower.invalid:3128";
        let ep = |env: Env| endpoints(&env).proxy;
        assert_eq!(ep(Env::default()), None);
        assert_eq!(
            ep(Env::default().with("HTTPS_PROXY", url)),
            Some(url.into())
        );
        assert_eq!(
            ep(Env::default().with("https_proxy", lower)),
            Some(lower.into())
        );
        // The upper-case name wins; an empty one falls through to the lower-case name.
        let both = Env::default()
            .with("HTTPS_PROXY", url)
            .with("https_proxy", lower);
        assert_eq!(ep(both), Some(url.into()));
        let empty_upper = Env::default()
            .with("HTTPS_PROXY", "")
            .with("https_proxy", lower);
        assert_eq!(ep(empty_upper), Some(lower.into()));
        let both_empty = Env::default()
            .with("HTTPS_PROXY", "")
            .with("https_proxy", "");
        assert_eq!(ep(both_empty), None);
        // The URL may hold credentials: the endpoints' Debug text must not show it.
        let shown = format!("{:?}", endpoints(&Env::default().with("HTTPS_PROXY", url)));
        assert!(
            !shown.contains("pw") && !shown.contains("proxy.invalid"),
            "{shown}"
        );
    }

    #[test]
    fn discover_refuses_a_listed_id_that_fails_validation() {
        let (_dir, env, mut cfg) = setup();
        let listed = Ok(vec!["has space".to_string()]);
        let err = discover_with(&env, &mut cfg, listed, true).expect_err("refused");
        assert!(err.contains("connection id"), "{err}");
        assert_eq!(ids(&env).len(), 1);
    }

    fn call(env: &Env, args: &[&str]) -> (i32, String) {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out = run_with(&args, env);
        (out.code, String::from_utf8(out.stdout).expect("utf-8"))
    }

    #[test]
    fn add_remove_move_and_discover_add_refuse_while_the_plugin_option_controls_the_list() {
        let (dir, env, _cfg) = setup();
        let settings = dir.path().join(".claude/settings.json");
        std::fs::create_dir_all(settings.parent().expect("parent")).expect("mkdir");
        std::fs::write(&settings, "{\"theme\": \"dark\"}\n").expect("write");
        let option = env.clone().with(plugin_option::OPTION_ENV, "a,b");
        plugin_option::sync(&option).expect("sync");
        let before = std::fs::read(config::config_path(&env)).expect("read");
        for args in [
            &["add", "c", "--label", "C"][..],
            &["remove", "a"],
            &["move", "b", "1"],
            &["discover", "--add"],
        ] {
            let (code, out) = call(&env, args);
            assert_eq!(code, 1, "{args:?}: {out}");
            assert!(out.contains("console_provider_ids"), "{args:?}: {out}");
            assert!(out.contains("plugin settings"), "{args:?}: {out}");
            assert!(out.contains("Configure options"), "{args:?}: {out}");
            assert!(out.contains("start a new session"), "{args:?}: {out}");
        }
        assert_eq!(
            std::fs::read(config::config_path(&env)).expect("read"),
            before
        );
        assert_eq!(
            std::fs::read_to_string(&settings).expect("read"),
            "{\"theme\": \"dark\"}\n"
        );
        // Turning a connection on or off, and listing, still work.
        let (code, out) = call(&env, &["disable", "b"]);
        assert_eq!(code, 0, "{out}");
        let (code, out) = call(&env, &["enable", "b"]);
        assert_eq!(code, 0, "{out}");
        let (code, out) = call(&env, &["list"]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("\"id\": \"b\""), "{out}");
    }

    #[test]
    fn the_commands_work_as_before_without_the_option() {
        let (_dir, env, _cfg) = setup();
        let (code, out) = call(&env, &["add", "c", "--label", "C"]);
        assert_eq!(code, 0, "{out}");
        let (code, out) = call(&env, &["move", "c", "1"]);
        assert_eq!(code, 0, "{out}");
        let (code, out) = call(&env, &["remove", "a"]);
        assert_eq!(code, 0, "{out}");
        assert_eq!(ids(&env), [("c".to_string(), "C".to_string())]);
    }

    #[test]
    fn discover_passes_the_listing_error_through() {
        let (_dir, env, mut cfg) = setup();
        let err =
            discover_with(&env, &mut cfg, Err("no listing".to_string()), true).expect_err("error");
        assert_eq!(err, "no listing");
        assert_eq!(ids(&env).len(), 1);
    }
}
