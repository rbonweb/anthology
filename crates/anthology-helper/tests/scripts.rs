//! The per-run scripts. The key helper is run for real with `sh`; the test wrapper is run with a
//! fake `docker` that writes its arguments. The key canary is built at run time and never printed.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use anthology_core::Env;
use anthology_helper::keyfile::{key_dir, read_key};
use anthology_helper::scripts::{sh_quote, write_key_helper, write_test_wrapper};

const VAR: &str = "OPENCODE_API_KEY";

fn canary() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    format!("{}-{}-{}", "canary", std::process::id(), nanos)
}

fn mode(p: &Path) -> u32 {
    fs::metadata(p).unwrap().permissions().mode() & 0o7777
}

fn run(cmd: &mut Command) -> Output {
    cmd.output().unwrap()
}

#[test]
fn sh_quote_wraps_in_single_quotes_and_escapes_them() {
    assert_eq!(sh_quote("abc"), "'abc'");
    assert_eq!(sh_quote(""), "''");
    assert_eq!(sh_quote("a'b"), "'a'\\''b'");
    assert_eq!(sh_quote("$(x) `y` \"z\""), "'$(x) `y` \"z\"'");
}

#[test]
fn the_key_helper_script_reads_what_read_key_reads() {
    let home = tempfile::tempdir().unwrap();
    let env = Env::default()
        .with_os("HOME", home.path())
        .with_os("CLAUDE_CONFIG_DIR", home.path().join(".claude"));
    let dir = key_dir(&env);
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let key_path = dir.join("k.env");
    let c = canary();
    let forms = [
        format!("{VAR}={c}\n"),
        format!("export {VAR}={c}\n"),
        format!("{VAR}=\"{c}\"\n"),
        format!("export  {VAR}='{c}'\n"),
        format!("{VAR}={c}\r\n"),
        format!("export {VAR}=\"{c}\"\r\n"),
        format!("# c\r\nOTHER=1\r\n{VAR}={c}\r\n{VAR}=later\r\n"),
        format!("{VAR}={c}"),
    ];
    for (i, body) in forms.iter().enumerate() {
        fs::write(&key_path, body).unwrap();
        fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600)).unwrap();
        let script = write_key_helper(&env, &format!("run{i}"), &key_path, VAR).unwrap();
        let out = run(Command::new("sh").arg(&script));
        assert!(out.status.success(), "form {i}: exit");
        let printed = String::from_utf8(out.stdout).unwrap();
        let expect = read_key(&env, "k.env", VAR).unwrap();
        assert!(printed.trim() == expect.expose(), "form {i}: value");
        assert!(expect.expose() == c, "form {i}: canary");
    }
}

#[test]
fn the_key_helper_script_holds_no_value_and_has_private_modes() {
    let home = tempfile::tempdir().unwrap();
    let env = Env::default()
        .with_os("HOME", home.path())
        .with_os("CLAUDE_CONFIG_DIR", home.path().join(".claude"));
    let key_path = key_dir(&env).join("k.env");
    let script = write_key_helper(&env, "run-a", &key_path, VAR).unwrap();
    let ah = anthology_core::paths::anthology_home(&env);
    assert_eq!(script, ah.join("helper/keyhelpers/run-a.sh"));
    assert_eq!(mode(&script), 0o700);
    assert_eq!(mode(script.parent().unwrap()), 0o700);
    let text = fs::read_to_string(&script).unwrap();
    assert!(text.contains("/usr/bin/awk"));
    assert!(text.contains(&sh_quote(&key_path.to_string_lossy())));
    // A second call for the same run id replaces the file.
    let again = write_key_helper(&env, "run-a", &key_path, VAR).unwrap();
    assert_eq!(again, script);
}

#[test]
fn the_key_helper_exits_1_when_the_variable_is_missing_or_empty() {
    let home = tempfile::tempdir().unwrap();
    let env = Env::default()
        .with_os("HOME", home.path())
        .with_os("CLAUDE_CONFIG_DIR", home.path().join(".claude"));
    let key_path = home.path().join("k.env");
    let c = canary();
    let bodies = [
        format!("OTHER={c}\n"),
        format!("{VAR}=\n"),
        format!("export {VAR}=\"\"\r\nOTHER={c}\r\n"),
        format!("{VAR}=''\nX={c}"),
        String::new(),
    ];
    for (i, body) in bodies.iter().enumerate() {
        fs::write(&key_path, body).unwrap();
        let script = write_key_helper(&env, &format!("miss{i}"), &key_path, VAR).unwrap();
        let out = run(Command::new("sh").arg(&script));
        assert_eq!(out.status.code(), Some(1), "form {i}");
        assert!(out.stdout.is_empty(), "form {i}: stdout");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("missing or empty"), "form {i}: message");
        assert!(!err.contains("canary"), "form {i}: value in message");
    }
}

#[test]
fn the_key_helper_refuses_odd_run_ids_and_variable_names() {
    let home = tempfile::tempdir().unwrap();
    let env = Env::default()
        .with_os("HOME", home.path())
        .with_os("CLAUDE_CONFIG_DIR", home.path().join(".claude"));
    let key_path = key_dir(&env).join("k.env");
    for id in ["", "../x", "a/b", "a b", "a;b"] {
        assert!(
            write_key_helper(&env, id, &key_path, VAR).is_err(),
            "{id:?}"
        );
    }
    assert!(write_key_helper(&env, "ok", Path::new("k.env"), VAR).is_err());
    assert!(write_key_helper(&env, "ok", Path::new("../k.env"), VAR).is_err());
    for var in ["", "a b", "X'Y", "x"] {
        assert!(
            write_key_helper(&env, "ok", &key_path, var).is_err(),
            "{var:?}"
        );
    }
}

/// A fake `docker` that writes its arguments, one per line, to `<dir>/argv`.
struct Rig {
    _tmp: tempfile::TempDir,
    folder: PathBuf,
    run_dir: PathBuf,
    argv: PathBuf,
    envf: PathBuf,
    wrapper: PathBuf,
}

const RUN_ID: &str = "20261205T120000-4321-ab12";

fn rig(test_cmd: &str) -> Rig {
    rig_with(test_cmd, None, None)
}

fn rig_with(test_cmd: &str, host: Option<&str>, context: Option<&str>) -> Rig {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let folder = root.join("job folder");
    let run_dir = root.join("run");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(&run_dir).unwrap();
    let argv = root.join("argv");
    let envf = root.join("envout");
    let docker = root.join("docker");
    fs::write(
        &docker,
        format!(
            "#!/bin/sh\nenv > {}\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > {}\n",
            sh_quote(&envf.to_string_lossy()),
            sh_quote(&argv.to_string_lossy())
        ),
    )
    .unwrap();
    fs::set_permissions(&docker, fs::Permissions::from_mode(0o755)).unwrap();
    let wrapper = write_test_wrapper(
        &run_dir,
        &folder,
        &docker,
        "rust:1.100-slim",
        test_cmd,
        1234,
        5678,
        RUN_ID,
        host,
        context,
    )
    .unwrap();
    Rig {
        _tmp: tmp,
        folder,
        run_dir,
        argv,
        envf,
        wrapper,
    }
}

fn wrapper_in(r: &Rig, cwd: &Path, args: &[&str]) -> Output {
    run(Command::new("sh")
        .arg(&r.wrapper)
        .args(args)
        .current_dir(cwd))
}

#[test]
fn the_wrapper_has_the_run_folder_and_a_private_mode() {
    let r = rig("pytest -q");
    assert_eq!(r.wrapper, r.run_dir.join("run-tests"));
    assert_eq!(mode(&r.wrapper), 0o700);
}

#[test]
fn the_wrapper_runs_only_inside_the_folder() {
    let r = rig("pytest -q");
    let elsewhere = tempfile::tempdir().unwrap();
    let out = wrapper_in(&r, elsewhere.path(), &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("refused: run this only from the job folder")
    );
    assert!(!r.argv.exists(), "docker must not run");
    // The folder itself and a subfolder both work.
    assert_eq!(wrapper_in(&r, &r.folder, &[]).status.code(), Some(0));
    let sub = r.folder.join("tests");
    fs::create_dir(&sub).unwrap();
    assert_eq!(wrapper_in(&r, &sub, &[]).status.code(), Some(0));
}

#[test]
fn the_wrapper_does_not_accept_a_sibling_with_the_same_prefix() {
    let r = rig("pytest -q");
    let sibling = PathBuf::from(format!("{}-other", r.folder.display()));
    fs::create_dir(&sibling).unwrap();
    let out = wrapper_in(&r, &sibling, &[]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn the_wrapper_refuses_odd_arguments() {
    let r = rig("pytest -q");
    for bad in [
        "a;b",
        "$(echo tmp)",
        "x y",
        "a`b`",
        "a|b",
        "a&b",
        "a'b",
        "a\"b",
        "a*b",
        "a\nb",
    ] {
        let out = wrapper_in(&r, &r.folder, &["ok", bad]);
        assert_eq!(out.status.code(), Some(2), "{bad:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("refused argument"));
        assert!(!r.argv.exists(), "docker must not run for {bad:?}");
    }
    for good in [
        vec!["tests/test_a.py"],
        vec!["-k=name"],
        vec!["a,b", "x:y", "-q", "./t/a_b-c.py"],
    ] {
        let out = wrapper_in(&r, &r.folder, &good);
        assert_eq!(out.status.code(), Some(0), "{good:?}");
        assert!(r.argv.exists());
        fs::remove_file(&r.argv).unwrap();
    }
}

#[test]
fn the_wrapper_accepts_the_real_path_behind_a_link() {
    let r = rig("pytest -q");
    let link = r.run_dir.join("link");
    symlink(&r.folder, &link).unwrap();
    let out = wrapper_in(&r, &link, &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn the_wrapper_passes_no_socket_and_no_env() {
    let r = rig("pytest -q");
    let out = wrapper_in(&r, &r.folder, &["tests/test_a.py", "-k=name"]);
    assert_eq!(out.status.code(), Some(0));
    let argv = fs::read_to_string(&r.argv).unwrap();
    let args: Vec<&str> = argv.lines().collect();
    let joined = args.join(" ");
    assert!(joined.contains("--network none"), "{joined}");
    assert!(joined.contains("--cap-drop ALL"), "{joined}");
    assert!(
        joined.contains("--security-opt no-new-privileges"),
        "{joined}"
    );
    assert!(joined.contains("--pids-limit 512"), "{joined}");
    assert!(joined.contains("--memory 2g"), "{joined}");
    assert!(joined.contains("--user 1234:5678"), "{joined}");
    assert!(!joined.contains("docker.sock"), "{joined}");
    assert!(!args.contains(&"-e") && !args.contains(&"--env") && !args.contains(&"--env-file"));
    assert_eq!(args[0], "run");
    assert!(args.contains(&"--rm"));
    // Only the job folder is mounted, at /w, and the workdir is /w.
    let mounts: Vec<&&str> = args.iter().filter(|a| a.contains(":/w")).collect();
    assert_eq!(mounts.len(), 1);
    assert_eq!(*mounts[0], format!("{}:/w", r.folder.display()));
    let at = args.iter().position(|a| *a == "rust:1.100-slim").unwrap();
    // image, sh -c <test cmd with "$@"> sh <args>
    assert_eq!(
        &args[at..],
        [
            "rust:1.100-slim",
            "sh",
            "-c",
            "pytest -q \"$@\"",
            "sh",
            "tests/test_a.py",
            "-k=name"
        ]
    );
}

#[test]
fn the_wrapper_gives_docker_a_clean_environment() {
    let r = rig("pytest -q");
    let out = run(Command::new("sh")
        .arg(&r.wrapper)
        .current_dir(&r.folder)
        .env("DOCKER_CONFIG", "/nowhere")
        .env("DOCKER_HOST", "tcp://nowhere:1")
        .env("DOCKER_CONTEXT", "x")
        .env("ANTHROPIC_AUTH_TOKEN", "x")
        .env("PATH", "/nowhere:/usr/bin:/bin")
        .env("HOME", "/home/someone"));
    assert_eq!(out.status.code(), Some(0));
    let seen = fs::read_to_string(&r.envf).unwrap();
    let names: Vec<&str> = seen
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, _)| k))
        .collect();
    for gone in [
        "DOCKER_CONFIG",
        "DOCKER_HOST",
        "DOCKER_CONTEXT",
        "ANTHROPIC_AUTH_TOKEN",
        "LC_ALL",
    ] {
        assert!(!names.contains(&gone), "{gone} reached docker");
    }
    assert!(seen.lines().any(|l| l == "PATH=/usr/bin:/bin"));
    assert!(seen.lines().any(|l| l == "HOME=/home/someone"));
}

#[test]
fn the_wrapper_keeps_flag_like_arguments_after_the_image() {
    let r = rig("pytest -q");
    let out = wrapper_in(&r, &r.folder, &["--privileged", "-v=x", "--"]);
    assert_eq!(out.status.code(), Some(0));
    let argv = fs::read_to_string(&r.argv).unwrap();
    let args: Vec<&str> = argv.lines().collect();
    let image = args.iter().position(|a| *a == "rust:1.100-slim").unwrap();
    for flag in ["--privileged", "-v=x", "--"] {
        let at = args.iter().position(|a| *a == flag).unwrap();
        assert!(at > image, "{flag} is before the image");
        assert_eq!(args.iter().filter(|a| **a == flag).count(), 1, "{flag}");
    }
    assert_eq!(&args[image + 4..], ["sh", "--privileged", "-v=x", "--"]);
}

#[test]
fn the_wrapper_is_refused_for_an_odd_image_folder_or_docker_path() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let docker = root.join("docker");
    let good = root.join("good");
    fs::create_dir(&good).unwrap();
    let make = |folder: &Path, docker: &Path, image: &str| {
        write(&root, folder, docker, image, RUN_ID, None, None)
    };
    // The run id becomes a Docker label value.
    let with_id = |id: &str| write(&root, &good, &docker, "rust", id, None, None);
    assert!(with_id("20261205T120000-4321-ab12").is_ok());
    for id in ["", "-a", "a b", "a/b", "a;b", "a=b", &"x".repeat(65)] {
        assert!(with_id(id).is_err(), "{id:?}");
    }
    assert!(with_id(&"x".repeat(64)).is_ok());
    assert!(make(&good, &docker, "rust:1.100-slim").is_ok());
    assert!(make(&good, &docker, "ghcr.io/a/b@sha256:ab12").is_ok());
    for image in ["", "-v", "--privileged", "a b", "x;y", "a'b", "a\nb", "a$b"] {
        assert!(make(&good, &docker, image).is_err(), "{image:?}");
    }
    assert!(make(&good, Path::new("docker"), "rust").is_err());
    assert!(make(Path::new("/"), &docker, "rust").is_err());
    for odd in ["a:b", "a,b"] {
        let f = root.join(odd);
        fs::create_dir(&f).unwrap();
        assert!(make(&f, &docker, "rust").is_err(), "{odd}");
    }
}

/// `write_test_wrapper` with the fixed values these tests do not vary.
fn write(
    run_dir: &Path,
    folder: &Path,
    docker: &Path,
    image: &str,
    run_id: &str,
    host: Option<&str>,
    context: Option<&str>,
) -> std::io::Result<PathBuf> {
    write_test_wrapper(
        run_dir,
        folder,
        docker,
        image,
        "pytest -q",
        1234,
        5678,
        run_id,
        host,
        context,
    )
}

#[test]
fn the_wrapper_pins_the_docker_host_and_context_the_caller_gave() {
    let host = "tcp://build-host:2376";
    let context = "it's a context";
    let r = rig_with("pytest -q", Some(host), Some(context));
    // The caller's own environment has neither, and one wrong value of each kind.
    let out = run(Command::new("sh")
        .arg(&r.wrapper)
        .current_dir(&r.folder)
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_CONTEXT")
        .env("DOCKER_CONFIG", "/nowhere"));
    assert_eq!(out.status.code(), Some(0));
    let seen = fs::read_to_string(&r.envf).unwrap();
    assert!(seen.lines().any(|l| l == format!("DOCKER_HOST={host}")));
    assert!(
        seen.lines()
            .any(|l| l == format!("DOCKER_CONTEXT={context}"))
    );
    assert!(!seen.contains("DOCKER_CONFIG"));
    // A caller's value cannot replace the pinned one.
    let out = run(Command::new("sh")
        .arg(&r.wrapper)
        .current_dir(&r.folder)
        .env("DOCKER_HOST", "tcp://elsewhere:1"));
    assert_eq!(out.status.code(), Some(0));
    let seen = fs::read_to_string(&r.envf).unwrap();
    assert!(seen.lines().any(|l| l == format!("DOCKER_HOST={host}")));
    assert!(!seen.contains("elsewhere"));
}

#[test]
fn only_the_values_given_are_pinned() {
    let r = rig_with("pytest -q", Some("unix:///run/x.sock"), Some(""));
    let out = wrapper_in(&r, &r.folder, &[]);
    assert_eq!(out.status.code(), Some(0));
    let seen = fs::read_to_string(&r.envf).unwrap();
    assert!(seen.lines().any(|l| l == "DOCKER_HOST=unix:///run/x.sock"));
    assert!(!seen.contains("DOCKER_CONTEXT"));
}

#[test]
fn a_newline_or_nul_in_a_docker_value_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let docker = root.join("docker");
    for bad in ["tcp://a\nb", "a\0b", "\n"] {
        let h = write(&root, &root, &docker, "rust", RUN_ID, Some(bad), None);
        assert!(h.is_err(), "host {bad:?}");
        let c = write(&root, &root, &docker, "rust", RUN_ID, None, Some(bad));
        assert!(c.is_err(), "context {bad:?}");
    }
    assert!(!root.join("run-tests").exists());
}

#[test]
fn the_run_label_is_present_once_and_before_the_image() {
    let r = rig("pytest -q");
    let out = wrapper_in(&r, &r.folder, &["--label=x"]);
    assert_eq!(out.status.code(), Some(0));
    let argv = fs::read_to_string(&r.argv).unwrap();
    let args: Vec<&str> = argv.lines().collect();
    let image = args.iter().position(|a| *a == "rust:1.100-slim").unwrap();
    let label = format!("anthology-helper-run={RUN_ID}");
    let at: Vec<usize> = (0..args.len()).filter(|&i| args[i] == label).collect();
    assert_eq!(at.len(), 1, "{args:?}");
    assert!(at[0] < image);
    assert_eq!(args[at[0] - 1], "--label");
}

#[test]
fn the_wrapper_quotes_a_test_command_with_odd_characters() {
    let r = rig("python -m pytest -k 'a b' && echo $HOME");
    let out = wrapper_in(&r, &r.folder, &[]);
    assert_eq!(out.status.code(), Some(0));
    let argv = fs::read_to_string(&r.argv).unwrap();
    assert!(
        argv.contains("python -m pytest -k 'a b' && echo $HOME \"$@\"\n"),
        "{argv}"
    );
}
