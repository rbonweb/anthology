//! `skill-packs` (no model): `anthology skills` attaches, lists, asks for confirmation and
//! detaches against the real `claude plugin` CLI. The fixture marketplace of the runtime tests
//! (`skill-fixtures`: `fixture-pack` with one skill, `hooked-pack` with a hook and an MCP server)
//! is added to a scratch config folder; a scratch git repo is the project. The seeded binary runs
//! with `CLAUDE_BIN` set to the claude under test, so the real output shapes of `plugin list`,
//! `install` and `uninstall` are what it parses.

use std::path::Path;

use anthology_pycompat::json::{self, Value};

use crate::smoke::runner::*;

const FIXTURE: &str = "crates/anthology-runtime/tests/data/skill-packs";
const FIXTURE_PACK: &str = "fixture-pack@skill-fixtures";
const HOOKED_PACK: &str = "hooked-pack@skill-fixtures";

/// One `anthology skills <args> --json` in the project: its exit code and the JSON it printed.
fn skills(ctx: &Ctx, tmp: &Path, repo: &Path, args: &[&str]) -> Res<(i32, Value)> {
    let bin = ctx.anthology_bin()?;
    let mut argv = vec![bin.to_string_lossy().into_owned(), "skills".to_string()];
    argv.extend(args.iter().map(|a| (*a).to_string()));
    argv.push("--json".to_string());
    let extra = EnvMap::from([("CLAUDE_BIN".to_string(), ctx.claude.clone())]);
    let env = without_auth(build_env(&ctx.env, tmp, Some(&extra)));
    let p = ctx.run(&argv, repo, &env, 400, None);
    let value = json::loads(p.out.trim()).map_err(|_| {
        format!(
            "ValueError: skills {} printed no JSON (exit {}): {}",
            args.join(" "),
            p.code,
            ctx.snippet(&p.text(), 160)
        )
    })?;
    Ok((p.code, value))
}

/// The attached packs in a `skills list` result: (id, skill names).
fn attached(list: &Value) -> Vec<(String, Vec<String>)> {
    let packs = field(list, "packs").and_then(Value::as_array);
    packs
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|pack| {
            let id = field(pack, "id").map(py_str).unwrap_or_default();
            let skills = field(pack, "skills")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter_map(|s| field(s, "name").and_then(Value::as_str))
                .map(str::to_string)
                .collect();
            (id, skills)
        })
        .collect()
}

fn flag(v: &Value, key: &str) -> bool {
    field(v, key).and_then(Value::as_bool) == Some(true)
}

pub fn run(ctx: &Ctx) -> Res<Outcome> {
    let tmp = scratch()?;
    let repo = ctx.make_repo(&tmp)?;
    let fixture = ctx.root()?.join(FIXTURE);
    let at = ClaudeOpts::at(&repo, 120);
    let version = ctx.claude_run(&tmp, &sv(["--version"]), &at);
    let version = version
        .out
        .split_whitespace()
        .next()
        .unwrap_or("unknown")
        .to_string();
    let args = sv(["plugin", "marketplace", "add", &fixture.to_string_lossy()]);
    let added = ctx.claude_run(&tmp, &args, &at);
    if added.code != 0 {
        return Ok((
            Status::Fail,
            format!(
                "marketplace add of the fixture exited {}: {}",
                added.code,
                ctx.snippet(&added.text(), 160)
            ),
        ));
    }
    let mut problems: Vec<String> = Vec::new();
    let ids = |list: &Value| {
        attached(list)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    };

    let (code, out) = skills(ctx, &tmp, &repo, &["attach", FIXTURE_PACK])?;
    // `verified` is true only when the installed copy was re-hashed and matched the marketplace's.
    if code != 0
        || field(&out, "attached").map(py_str).as_deref() != Some(FIXTURE_PACK)
        || !flag(&out, "verified")
    {
        problems.push(format!(
            "attach of {FIXTURE_PACK} exited {code}, verified not true: {}",
            ctx.snippet(&dumps(&out), 200)
        ));
    }
    let (_, list) = skills(ctx, &tmp, &repo, &["list"])?;
    let want = ("fixture-pack", "fixture-greeting");
    if !attached(&list)
        .iter()
        .any(|(id, s)| id.starts_with(want.0) && s.iter().any(|n| n == want.1))
    {
        problems.push(format!(
            "list does not hold {} with skill {}",
            want.0, want.1
        ));
    }

    let (code, out) = skills(ctx, &tmp, &repo, &["attach", HOOKED_PACK])?;
    let digest = field(&out, "digest").map(py_str).unwrap_or_default();
    if code != 3 || !flag(&out, "hooks") || !flag(&out, "mcp_servers") || digest.is_empty() {
        problems.push(format!(
            "attach of {HOOKED_PACK} did not ask for confirmation (exit {code})"
        ));
    }
    let (_, list) = skills(ctx, &tmp, &repo, &["list"])?;
    if ids(&list).iter().any(|id| id.starts_with("hooked-pack")) {
        problems.push("hooked-pack was installed before it was confirmed".to_string());
    }
    // A well-formed digest of something else: refused with exit 3, nothing installed.
    let (code, _) = skills(
        ctx,
        &tmp,
        &repo,
        &["attach", HOOKED_PACK, "--confirm", &"0".repeat(64)],
    )?;
    let (_, list) = skills(ctx, &tmp, &repo, &["list"])?;
    if code != 3 || ids(&list).iter().any(|id| id.starts_with("hooked-pack")) {
        problems.push(format!(
            "a wrong --confirm digest did not exit 3 without installing (exit {code})"
        ));
    }
    let (code, out) = skills(
        ctx,
        &tmp,
        &repo,
        &["attach", HOOKED_PACK, "--confirm", &digest],
    )?;
    let (_, list) = skills(ctx, &tmp, &repo, &["list"])?;
    if code != 0
        || !flag(&out, "verified")
        || !ids(&list).iter().any(|id| id.starts_with("hooked-pack"))
    {
        problems.push(format!(
            "the confirmed attach of hooked-pack exited {code}, verified not true: {}",
            ctx.snippet(&dumps(&out), 200)
        ));
    }

    for pack in ["hooked-pack", "fixture-pack"] {
        let (code, _) = skills(ctx, &tmp, &repo, &["detach", pack])?;
        if code != 0 {
            problems.push(format!("detach of {pack} exited {code}"));
        }
    }
    let (_, list) = skills(ctx, &tmp, &repo, &["list"])?;
    if !attached(&list).is_empty() {
        problems.push(format!("list is not empty after detach: {:?}", ids(&list)));
    }

    Ok(if problems.is_empty() {
        (
            Status::Pass,
            format!("attach, list, confirm and detach work against claude {version}"),
        )
    } else {
        (Status::Fail, problems.join("; "))
    })
}
