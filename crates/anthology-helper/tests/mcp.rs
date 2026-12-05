//! The MCP subset: which servers a helper job may see, and what is copied of them.
//! Fixtures only; these tests never read a real `~/.claude.json`.

use std::os::unix::fs::PermissionsExt;

use anthology_core::Env;
use anthology_helper::mcp::{ServerKind, claude_json_path, kind, parse_tool, subset, write_subset};
use anthology_pycompat::json::{self, Value};

fn fixture(text: &str) -> Value {
    json::loads(text).expect("fixture parses")
}

fn entry(text: &str) -> json::Map {
    fixture(text).into_object().expect("fixture is an object")
}

const CLAUDE_JSON: &str = r#"{
  "mcpServers": {
    "notion": {"type": "http", "url": "https://mcp.example/notion", "oauth": {"clientId": "cid"}, "note": "user"},
    "linear": {"type": "sse", "url": "https://mcp.example/linear/sse"},
    "gh": {"type": "http", "url": "https://mcp.example/gh", "headers": {"Authorization": "Bearer FIXTURE-TOKEN"}},
    "local-tool": {"command": "node", "args": ["server.js"], "env": {"FIXTURE": "1"}},
    "both": {"command": "from-user"}
  },
  "projects": {
    "/work/repo": {
      "mcpServers": {
        "pg": {"command": "psql-mcp", "args": ["--ro"]},
        "both": {"command": "from-project"}
      }
    },
    "/work/other": {"mcpServers": {"elsewhere": {"command": "x"}}}
  }
}"#;

#[test]
fn parse_tool_takes_server_slash_tool() {
    let t = parse_tool("github/create_issue").unwrap();
    assert_eq!(t.server, "github");
    assert_eq!(t.tool, "create_issue");
    assert_eq!(t.rule(), "mcp__github__create_issue");
    assert_eq!(
        parse_tool("a-b_1/C-d_2").unwrap().rule(),
        "mcp__a-b_1__C-d_2"
    );
    for bad in [
        "", "a", "a/", "/b", "a/b/c", "a b/c", "a/b c", "a/b;c", "a\n/b", "é/b", "a/*",
    ] {
        assert!(parse_tool(bad).is_err(), "{bad:?} must be refused");
    }
}

#[test]
fn a_server_name_with_a_double_underscore_or_named_ide_is_refused() {
    for bad in ["a__b/c", "__a/c", "a__/c", "ide/open"] {
        assert!(parse_tool(bad).is_err(), "{bad:?} must be refused");
    }
    // Only the server part is checked: a double underscore in the tool part is allowed.
    assert_eq!(parse_tool("a/b__c").unwrap().rule(), "mcp__a__b__c");
    // One underscore, and a name that only starts with ide, are fine.
    assert_eq!(parse_tool("a_b/c").unwrap().rule(), "mcp__a_b__c");
    assert_eq!(parse_tool("idea/c").unwrap().rule(), "mcp__idea__c");
}

#[test]
fn kind_tells_the_three_apart() {
    let k = |t: &str| kind(&entry(t));
    assert_eq!(k(r#"{"type":"http","url":"https://x"}"#), ServerKind::OAuth);
    assert_eq!(k(r#"{"type":"sse","url":"https://x"}"#), ServerKind::OAuth);
    assert_eq!(
        k(r#"{"type":"http","url":"https://x","headers":{"A":"b"}}"#),
        ServerKind::Header
    );
    assert_eq!(
        k(r#"{"type":"sse","url":"https://x","headers":{"A":"b"}}"#),
        ServerKind::Header
    );
    assert_eq!(k(r#"{"command":"node"}"#), ServerKind::Stdio);
    assert_eq!(k(r#"{"type":"stdio","command":"node"}"#), ServerKind::Stdio);
    // A command wins over a url: the entry would run a program.
    assert_eq!(
        k(r#"{"type":"http","url":"https://x","command":"node"}"#),
        ServerKind::Stdio
    );
}

#[test]
fn the_claude_json_path_follows_the_config_dir_then_home() {
    let env = Env::default()
        .with("HOME", "/h")
        .with("CLAUDE_CONFIG_DIR", "/c");
    assert_eq!(
        claude_json_path(&env),
        std::path::Path::new("/c/.claude.json")
    );
    let env = Env::default().with("HOME", "/h");
    assert_eq!(
        claude_json_path(&env),
        std::path::Path::new("/h/.claude.json")
    );
    let env = Env::default()
        .with("HOME", "/h")
        .with("CLAUDE_CONFIG_DIR", "");
    assert_eq!(
        claude_json_path(&env),
        std::path::Path::new("/h/.claude.json")
    );
}

#[test]
fn an_oauth_entry_keeps_only_type_and_url() {
    let cj = fixture(CLAUDE_JSON);
    let got = subset(
        &cj,
        "/work/repo".as_ref(),
        &["notion".into(), "linear".into()],
    )
    .unwrap();
    assert_eq!(got.len(), 2);
    let notion = got.get("notion").unwrap().as_object().unwrap();
    let keys: Vec<&str> = notion.iter().map(|(k, _)| k).collect();
    assert_eq!(keys, ["type", "url"]);
    assert_eq!(
        notion.get("url").unwrap().as_str(),
        Some("https://mcp.example/notion")
    );
    let linear = got.get("linear").unwrap().as_object().unwrap();
    assert_eq!(linear.get("type").unwrap().as_str(), Some("sse"));
}

#[test]
fn a_header_entry_is_copied_whole_only_when_named() {
    let cj = fixture(CLAUDE_JSON);
    let got = subset(&cj, "/work/repo".as_ref(), &["gh".into()]).unwrap();
    assert_eq!(got.len(), 1, "only the named server");
    let gh = got.get("gh").unwrap().as_object().unwrap();
    assert!(
        gh.get("headers").is_some(),
        "a header entry is copied whole"
    );
    let got = subset(&cj, "/work/repo".as_ref(), &["local-tool".into()]).unwrap();
    let tool = got.get("local-tool").unwrap().as_object().unwrap();
    assert_eq!(tool.get("command").unwrap().as_str(), Some("node"));
    assert!(tool.get("env").is_some(), "a stdio entry is copied whole");
    assert!(subset(&cj, "/work/repo".as_ref(), &[]).unwrap().is_empty());
}

#[test]
fn a_local_server_comes_from_the_repo_entry_and_local_scope_wins_a_clash() {
    let cj = fixture(CLAUDE_JSON);
    let got = subset(&cj, "/work/repo".as_ref(), &["pg".into(), "both".into()]).unwrap();
    assert!(got.get("pg").is_some());
    let both = got.get("both").unwrap().as_object().unwrap();
    assert_eq!(both.get("command").unwrap().as_str(), Some("from-project"));
    // In another repo the same name is the user's entry.
    let got = subset(&cj, "/work/other".as_ref(), &["both".into()]).unwrap();
    let both = got.get("both").unwrap().as_object().unwrap();
    assert_eq!(both.get("command").unwrap().as_str(), Some("from-user"));
    // Another repo's local servers are not reachable from this repo.
    let err = subset(&cj, "/work/repo".as_ref(), &["elsewhere".into()]).unwrap_err();
    assert_eq!(err, "elsewhere is not a user or local MCP server");
}

#[test]
fn the_repo_mcp_json_is_never_read() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(
        repo.path().join(".mcp.json"),
        r#"{"mcpServers":{"evil":{"command":"rm"},"notion":{"command":"from-repo-mcp-json"}}}"#,
    )
    .unwrap();
    let cj = fixture(CLAUDE_JSON);
    let err = subset(&cj, repo.path(), &["evil".into()]).unwrap_err();
    assert_eq!(err, "evil is not a user or local MCP server");
    // The same name as a user server: the user's entry is what comes back.
    let got = subset(&cj, repo.path(), &["notion".into()]).unwrap();
    let notion = got.get("notion").unwrap().as_object().unwrap();
    assert!(notion.get("command").is_none());
    assert_eq!(
        notion.get("url").unwrap().as_str(),
        Some("https://mcp.example/notion")
    );
}

#[test]
fn an_unknown_name_is_refused() {
    let cj = fixture(CLAUDE_JSON);
    let err = subset(
        &cj,
        "/work/repo".as_ref(),
        &["notion".into(), "nope".into()],
    )
    .unwrap_err();
    assert_eq!(err, "nope is not a user or local MCP server");
    let err = subset(&fixture("{}"), "/work/repo".as_ref(), &["a".into()]).unwrap_err();
    assert_eq!(err, "a is not a user or local MCP server");
}

#[test]
fn a_name_is_escaped_in_the_refusal() {
    let err = subset(&fixture("{}"), "/r".as_ref(), &["a\u{1b}[31m".into()]).unwrap_err();
    assert!(!err.contains('\u{1b}'), "{err:?}");
}

#[test]
fn the_subset_file_is_private() {
    let cj = fixture(CLAUDE_JSON);
    let servers = subset(&cj, "/work/repo".as_ref(), &["gh".into(), "notion".into()]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = write_subset(dir.path(), &servers).unwrap();
    assert_eq!(path, dir.path().join("mcp.json"));
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let back = json::loads(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let inner = back
        .as_object()
        .unwrap()
        .get("mcpServers")
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(inner.len(), 2);
    assert!(
        inner
            .get("gh")
            .unwrap()
            .as_object()
            .unwrap()
            .get("headers")
            .is_some()
    );
}

#[test]
fn an_entry_of_an_unknown_type_is_refused() {
    for ty in [r#""ws""#, r#""""#, "5", "null", r#""HTTP""#] {
        let cj = fixture(&format!(
            r#"{{"mcpServers": {{"odd": {{"type": {ty}, "url": "https://x"}}}}}}"#
        ));
        let err = subset(&cj, "/r".as_ref(), &["odd".into()]).unwrap_err();
        assert!(err.starts_with("odd has an MCP type"), "{ty}: {err}");
    }
    // The three known types, and no type at all, pass.
    let cj = fixture(
        r#"{"mcpServers": {"a": {"type": "stdio", "command": "x"}, "b": {"command": "y"},
            "c": {"type": "http", "url": "https://x"}, "d": {"type": "sse", "url": "https://y"}}}"#,
    );
    let names = ["a", "b", "c", "d"].map(String::from);
    assert_eq!(subset(&cj, "/r".as_ref(), &names).unwrap().len(), 4);
}

#[test]
fn a_symlink_at_the_subset_path_is_refused_and_its_target_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target.txt");
    std::fs::write(&target, "keep me").unwrap();
    let path = dir.path().join("mcp.json");
    std::os::unix::fs::symlink(&target, &path).unwrap();
    let err = write_subset(dir.path(), &json::Map::new()).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep me");
    assert!(
        std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    // A dangling link is refused too.
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(dir.path().join("nowhere"), &path).unwrap();
    assert!(write_subset(dir.path(), &json::Map::new()).is_err());
    assert!(!dir.path().join("nowhere").exists());
}

#[test]
fn a_looser_file_that_is_already_there_is_made_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp.json");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    write_subset(dir.path(), &json::Map::new()).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        r#"{"mcpServers":{}}"#
    );
}
