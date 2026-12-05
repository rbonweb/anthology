//! The helper's key file: `~/.config/anthology-helper/<name>.env`, folder 700, file 600.
//!
//! The key value is read here and nowhere else in this crate. It is held in a [`Secret`], which
//! prints as `[redacted]`, and no error in this module carries it. The per-run `apiKeyHelper`
//! script (`scripts::write_key_helper`) reads the same file with the same line rule.

#![forbid(unsafe_code)]

use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anthology_core::{Env, paths};

/// A key file is read up to this many bytes. An env file holding a key is far smaller.
const MAX_READ: u64 = 64 * 1024;

/// `<home>/.config/anthology-helper`.
pub fn key_dir(env: &Env) -> PathBuf {
    paths::home(env).join(".config").join("anthology-helper")
}

/// What a key file check found: where it is, and whether its folder is mode 700. A check that
/// returns this has refused every other folder mode, so `dir_mode_ok` is always true here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFileInfo {
    pub path: PathBuf,
    pub dir_mode_ok: bool,
}

/// Why a key file was refused. None of the messages holds the key value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyFileError {
    BadName,
    Missing,
    NotRegular,
    BadMode(u32),
    VarMissing(String),
    /// The key folder is not mode 700; the mode found.
    BadDirMode(u32),
    /// The key file, the key folder, or a folder above it below the home folder is a link.
    Link,
}

impl fmt::Display for KeyFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyFileError::BadName => f.write_str(
                "the key file name must be letters, digits, . _ - and end in .env, with no folder part",
            ),
            KeyFileError::Missing => f.write_str("the key file does not exist"),
            KeyFileError::NotRegular => {
                f.write_str("the key file is not a regular file that can be read (a link or a folder is refused)")
            }
            KeyFileError::BadMode(m) => {
                write!(f, "the key file has mode {m:o}; it must be 600 (chmod 600 on it)")
            }
            KeyFileError::VarMissing(v) => {
                write!(f, "the key file has no non-empty {v} line (or {v} is not a valid variable name)")
            }
            KeyFileError::BadDirMode(m) => {
                write!(f, "the key folder has mode {m:o}; it must be 700 (chmod 700 on it)")
            }
            KeyFileError::Link => f.write_str(
                "the key file, the key folder or a folder above it (below your home folder) is a link; links are refused",
            ),
        }
    }
}

impl std::error::Error for KeyFileError {}

/// A key value. It prints as `[redacted]` in `Debug` and `Display`; only [`Secret::expose`]
/// returns the text.
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// `^[A-Za-z0-9._-]+\.env$`.
pub(crate) fn valid_file_name(name: &str) -> bool {
    name.strip_suffix(".env").is_some_and(|stem| {
        !stem.is_empty()
            && stem.len() <= 200
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

/// `^[A-Z_][A-Z0-9_]*$`.
pub(crate) fn valid_var(var: &str) -> bool {
    let mut bytes = var.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_uppercase() || b == b'_')
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Strip a leading `export` and the spaces after it (the same as awk `sub(/^export +/, "")`).
fn strip_export(line: &str) -> &str {
    match line.strip_prefix("export ") {
        Some(rest) => rest.trim_start_matches(' '),
        None => line,
    }
}

/// The lines of an env file, each without a trailing `\r` and without a leading `export `.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .map(|l| strip_export(l.strip_suffix('\r').unwrap_or(l)))
}

/// One pair of matching `"` or `'` around the value is removed.
fn unquote(v: &str) -> &str {
    let b = v.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'"' | b'\'') && b[0] == b[b.len() - 1] {
        &v[1..v.len() - 1]
    } else {
        v
    }
}

/// The value of the first `VAR=` line, unquoted. `None` when there is no such line.
fn value_of(text: &str, var: &str) -> Option<String> {
    lines(text)
        .find_map(|l| l.strip_prefix(var).and_then(|r| r.strip_prefix('=')))
        .map(|v| unquote(v).to_string())
}

/// `^OPENCODE[A-Z0-9_]*_KEY$`.
fn is_opencode_key_var(name: &str) -> bool {
    name.len() >= "OPENCODE_KEY".len()
        && name.starts_with("OPENCODE")
        && name.ends_with("_KEY")
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Read at most [`MAX_READ`] bytes of `f` as text. `None` when it cannot be read.
fn read_text(f: File) -> Option<String> {
    let mut buf = Vec::new();
    f.take(MAX_READ).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// `symlink_metadata` of `p`, with a missing path as `Missing`, any other error as `NotRegular`
/// and a link as `Link`.
fn stat_no_follow(p: &Path) -> Result<fs::Metadata, KeyFileError> {
    let meta = fs::symlink_metadata(p).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => KeyFileError::Missing,
        _ => KeyFileError::NotRegular,
    })?;
    if meta.file_type().is_symlink() {
        return Err(KeyFileError::Link);
    }
    Ok(meta)
}

/// The key folder must be a real folder of mode 700, and so must each folder between the home
/// folder and it (a link there is refused; their modes are not checked). The home folder itself
/// may be reached through a link.
fn check_dir(env: &Env) -> Result<PathBuf, KeyFileError> {
    let dir = key_dir(env);
    let mut p = paths::home(env);
    for part in [".config", "anthology-helper"] {
        p.push(part);
        if !stat_no_follow(&p)?.file_type().is_dir() {
            return Err(KeyFileError::NotRegular);
        }
    }
    let mode = fs::symlink_metadata(&dir)
        .map_err(|_| KeyFileError::NotRegular)?
        .permissions()
        .mode()
        & 0o7777;
    if mode != 0o700 {
        return Err(KeyFileError::BadDirMode(mode));
    }
    Ok(dir)
}

/// Check the file and read the value. Every check of the module goes through here.
fn load(env: &Env, file: &str, var: &str) -> Result<(KeyFileInfo, Secret), KeyFileError> {
    if !valid_file_name(file) {
        return Err(KeyFileError::BadName);
    }
    if !valid_var(var) {
        return Err(KeyFileError::VarMissing(var.to_string()));
    }
    let dir = check_dir(env)?;
    let path = dir.join(file);
    let meta = stat_no_follow(&path)?;
    if !meta.file_type().is_file() {
        return Err(KeyFileError::NotRegular);
    }
    let mode = meta.permissions().mode() & 0o7777;
    if mode != 0o600 {
        return Err(KeyFileError::BadMode(mode));
    }
    let f = File::open(&path).map_err(|_| KeyFileError::NotRegular)?;
    // The file read is the file checked: the path may have been swapped since the check.
    let opened = f.metadata().map_err(|_| KeyFileError::NotRegular)?;
    if !opened.is_file() || opened.dev() != meta.dev() || opened.ino() != meta.ino() {
        return Err(KeyFileError::NotRegular);
    }
    let text = read_text(f).ok_or(KeyFileError::NotRegular)?;
    let value = value_of(&text, var)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| KeyFileError::VarMissing(var.to_string()))?;
    Ok((
        KeyFileInfo {
            path,
            dir_mode_ok: true,
        },
        Secret(value),
    ))
}

/// Check that the key folder is a real folder of mode 700 (no link in the path below the home
/// folder) and that `<key folder>/<file>` is a regular file of mode 600 (not a link) that holds a
/// non-empty `var` line.
pub fn check_key_file(env: &Env, file: &str, var: &str) -> Result<KeyFileInfo, KeyFileError> {
    load(env, file, var).map(|(info, _)| info)
}

/// The same checks as [`check_key_file`], then the value.
pub fn read_key(env: &Env, file: &str, var: &str) -> Result<Secret, KeyFileError> {
    load(env, file, var).map(|(_, secret)| secret)
}

/// `(file, var)` for each regular `*.env` file in the key folder that holds a line
/// `^(export )?OPENCODE[A-Z0-9_]*_KEY=`, sorted by file name. Only names are returned: the value
/// after the `=` is never kept.
pub fn find_key_files(env: &Env) -> Vec<(String, String)> {
    find_in(&key_dir(env))
}

pub(crate) fn find_in(dir: &Path) -> Vec<(String, String)> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| valid_file_name(n))
        .collect();
    names.sort();
    let mut found = Vec::new();
    for name in names {
        let path = dir.join(&name);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let Some(text) = File::open(&path).ok().and_then(read_text) else {
            continue;
        };
        let mut vars: Vec<&str> = Vec::new();
        for line in lines(&text) {
            if let Some((var, _)) = line.split_once('=')
                && is_opencode_key_var(var)
                && !vars.contains(&var)
            {
                vars.push(var);
            }
        }
        found.extend(vars.into_iter().map(|v| (name.clone(), v.to_string())));
    }
    found
}
