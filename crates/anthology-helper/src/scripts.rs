//! The per-run scripts: the `apiKeyHelper` script that prints the key, and the `run-tests`
//! wrapper the worker calls instead of Docker.
//!
//! Neither script holds the key value. The key helper holds the path of the key file and the
//! variable name; the wrapper holds the job folder, the Docker path and the image.

#![forbid(unsafe_code)]

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anthology_core::{Env, paths};

use crate::keyfile::valid_var;

/// `s` in single quotes, with each `'` written `'\''`.
pub fn sh_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.to_string())
}

fn utf8<'a>(p: &'a Path, what: &str) -> io::Result<&'a str> {
    p.to_str()
        .ok_or_else(|| invalid(&format!("the {what} path is not valid UTF-8")))
}

/// `^[A-Za-z0-9][A-Za-z0-9._-]*$`: a run id becomes a file name, so no `/` and no leading dot.
fn valid_run_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id.len() <= 100
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Create `dir` (and any missing parent) with mode 0700 and make sure it ends at 0700.
fn private_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// Write `body` to `path` as a new file of mode 0700; a file left from an earlier call is
/// replaced.
fn write_script(path: &Path, body: &str) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(path)?;
    f.write_all(body.as_bytes())?;
    f.flush()?;
    // The mode given at creation is cut by the umask; the script must be 0700 whatever it is.
    // Set on the handle, so it cannot reach a file the path was swapped to.
    f.set_permissions(fs::Permissions::from_mode(0o700))
}

/// `^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$`: a run id as a Docker label value. It holds every run id
/// `worktree::new_run_id` makes.
fn valid_label_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id.len() <= 64
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// `^[A-Za-z0-9][A-Za-z0-9._/:@-]*$`: an image reference. A leading `-` would be read as a Docker
/// flag.
fn valid_image(image: &str) -> bool {
    let mut bytes = image.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b':' | b'@' | b'-')
        })
}

/// `<ah>/helper/keyhelpers/<run_id>.sh` (folder 0700, file 0700): the script Claude Code runs as
/// `apiKeyHelper`. It prints the value of `var` from the key file at `key_path`, by the same line
/// rule as `keyfile::read_key`, and nothing else. It runs `/usr/bin/awk`.
pub fn write_key_helper(
    env: &Env,
    run_id: &str,
    key_path: &Path,
    var: &str,
) -> io::Result<PathBuf> {
    if !valid_run_id(run_id) {
        return Err(invalid(
            "the run id may hold only letters, digits and . _ -",
        ));
    }
    if !valid_var(var) {
        return Err(invalid("the key variable name is not valid"));
    }
    if !key_path.is_absolute() {
        return Err(invalid("the key file path must be absolute"));
    }
    let key = utf8(key_path, "key file")?;
    let dir = paths::anthology_home(env).join("helper").join("keyhelpers");
    private_dir(&dir)?;
    let path = dir.join(format!("{run_id}.sh"));
    // Awk: strip one trailing CR and a leading "export " plus spaces; the first line that starts
    // with VAR= wins; one pair of matching quotes (\042 is ", \047 is ') is removed. A missing or
    // empty value exits 1 with a message that does not hold the value.
    let body = format!(
        "#!/bin/sh\n\
         set -u\n\
         exec /usr/bin/awk -v v={var} '\n\
         BEGIN {{ st = 1 }}\n\
         {{ sub(/\\r$/, \"\"); sub(/^export +/, \"\") }}\n\
         index($0, v \"=\") == 1 {{\n\
         \x20 s = substr($0, length(v) + 2)\n\
         \x20 n = length(s)\n\
         \x20 if (n >= 2) {{ a = substr(s, 1, 1); if ((a == \"\\042\" || a == \"\\047\") && a == substr(s, n, 1)) s = substr(s, 2, n - 2) }}\n\
         \x20 if (s != \"\") {{ print s; st = 0 }}\n\
         \x20 exit\n\
         }}\n\
         END {{ if (st != 0) print \"key helper: the key variable is missing or empty in the key file\" > \"/dev/stderr\"; exit st }}\n\
         ' {file}\n",
        var = sh_quote(var),
        file = sh_quote(key),
    );
    write_script(&path, &body)?;
    Ok(path)
}

/// `<run_dir>/run-tests` (mode 0700): the only way the worker runs tests. It refuses to run
/// outside the job folder, refuses an argument with any character outside `A-Za-z0-9_./:=,-`,
/// and starts the test command in a container with no network, no capabilities, the given
/// user, a limit on processes and memory, and only the job folder mounted at `/w`. It passes no
/// socket. Docker runs under `env -i` with only `PATH=/usr/bin:/bin` and `HOME`, so a caller's
/// `DOCKER_HOST`, `DOCKER_CONFIG` or `PATH` cannot redirect it. `folder` is written in its
/// canonical form, so a job folder reached through a link works. A relative or odd image name, a
/// folder named `/` or holding `:` or `,` (they would change the mount), or a Docker path that is
/// not absolute is refused.
///
/// The wrapper owns the Docker variables. `docker_host` and `docker_context` are the values the
/// caller read from its own environment; each one that is given and not empty is written into the
/// `env -i` line as `DOCKER_HOST=` or `DOCKER_CONTEXT=`, shell-quoted. A value with a newline or
/// a NUL is refused. `docker run` gets `--label anthology-helper-run=<run_id>`, so the runner
/// can find the job's containers by label.
#[allow(clippy::too_many_arguments)] // one value per line of the script; a struct adds nothing
pub fn write_test_wrapper(
    run_dir: &Path,
    folder: &Path,
    docker: &Path,
    image: &str,
    test_cmd: &str,
    uid: u32,
    gid: u32,
    run_id: &str,
    docker_host: Option<&str>,
    docker_context: Option<&str>,
) -> io::Result<PathBuf> {
    if !valid_image(image) {
        return Err(invalid("the image name is not valid"));
    }
    if !valid_label_id(run_id) {
        return Err(invalid("the run id may hold only letters, digits, _ and -"));
    }
    let mut docker_env = String::new();
    for (name, value) in [
        ("DOCKER_HOST", docker_host),
        ("DOCKER_CONTEXT", docker_context),
    ] {
        let Some(v) = value.filter(|v| !v.is_empty()) else {
            continue;
        };
        if v.contains(['\n', '\0']) {
            return Err(invalid(
                "a Docker host or context may not hold a newline or NUL",
            ));
        }
        docker_env.push_str(&format!("{name}={} ", sh_quote(v)));
    }
    if !docker.is_absolute() {
        return Err(invalid("the docker path must be absolute"));
    }
    let canonical = fs::canonicalize(folder)?;
    let folder = utf8(&canonical, "job folder")?;
    if folder == "/" || folder.contains([':', ',']) {
        return Err(invalid("the job folder may not be / or hold : or ,"));
    }
    let folder = sh_quote(folder);
    let docker = sh_quote(utf8(docker, "docker")?);
    let image = sh_quote(image);
    let cmd = sh_quote(&format!("{test_cmd} \"$@\""));
    let body = format!(
        "#!/bin/sh\n\
         set -u\n\
         LC_ALL=C\n\
         export LC_ALL\n\
         folder={folder}\n\
         here=$(pwd -P)\n\
         case \"$here\" in \"$folder\"|\"$folder\"/*) ;; *) echo \"refused: run this only from the job folder (current folder: $here)\" >&2; exit 2 ;; esac\n\
         for a in \"$@\"; do case \"$a\" in *[!A-Za-z0-9_./:=,-]*) echo \"refused argument: only letters, digits and _ . / : = , - are allowed\" >&2; exit 2 ;; esac; done\n\
         exec /usr/bin/env -i PATH=/usr/bin:/bin HOME=\"${{HOME:-/}}\" {docker_env}{docker} run --rm --network none --user {uid}:{gid} --cap-drop ALL --security-opt no-new-privileges --pids-limit 512 --memory 2g --label anthology-helper-run={run_id} -v \"$folder\":/w -w /w {image} sh -c {cmd} sh \"$@\"\n"
    );
    let path = run_dir.join("run-tests");
    write_script(&path, &body)?;
    Ok(path)
}
