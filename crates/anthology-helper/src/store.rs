//! Small JSON stores under `<ah>/helper/` (record, spend, connection state), and the token
//! counts they and the engine share.
//!
//! Every update takes an exclusive lock on `<path>.lock`, reads the file, runs the caller's
//! change and writes the file again through a temp file and a rename. Two helper jobs that
//! finish together therefore never lose an update. A reader takes no lock: the rename means it
//! sees the old file or the new one, never half of one.

use std::fs::{DirBuilder, OpenOptions, TryLockError};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use anthology_core::fsx;
use anthology_pycompat::json::{self, Map, Value};

/// Token counts of one request or one run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

/// `<path>.lock`.
fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".lock");
    PathBuf::from(name)
}

/// `<path>.bad`: where the bytes of a store that could not be used are kept.
fn bad_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".bad");
    PathBuf::from(name)
}

/// What a store file held.
enum Loaded {
    /// A JSON object.
    Object(Value),
    /// No file, an empty file, or one that cannot be read at all.
    Nothing,
    /// Bytes that are not UTF-8, not JSON, or JSON that is not an object.
    Unusable(Vec<u8>),
}

fn load(path: &Path) -> Loaded {
    let Ok(bytes) = fsx::read_regular(path, None) else {
        return Loaded::Nothing;
    };
    if bytes.is_empty() {
        return Loaded::Nothing;
    }
    let parsed = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| json::loads(text).ok());
    match parsed {
        Some(v) if v.as_object().is_some() => Loaded::Object(v),
        _ => Loaded::Unusable(bytes),
    }
}

/// The store's contents. A missing file, one that cannot be read, text that is not UTF-8 or not
/// JSON, and JSON that is not an object all read as `{}`.
pub fn read_json(path: &Path) -> Value {
    match load(path) {
        Loaded::Object(v) => v,
        _ => Value::Object(Map::new()),
    }
}

/// Changes the store under an exclusive lock and writes it back at mode 600. A missing or
/// unreadable file starts as `{}`, so a damaged store is replaced, not an error. Before a store
/// whose bytes cannot be used is replaced, its bytes are copied to `<path>.bad` (mode 600, the
/// last copy only); if that copy fails, the update fails and the file is left as it is.
///
/// The folder is created at mode 700 and must not be a link. The lock file is opened without
/// following a link and must be a regular file.
pub fn update_json(path: &Path, f: impl FnOnce(&mut Value)) -> Result<(), String> {
    update(path, None, f)
}

/// [`update_json`] that waits at most `wait` for the lock. When another process holds it longer,
/// nothing is read or written and the error says the store is busy.
pub fn update_json_within(
    path: &Path,
    wait: Duration,
    f: impl FnOnce(&mut Value),
) -> Result<(), String> {
    update(path, Some(wait), f)
}

fn update(path: &Path, wait: Option<Duration>, f: impl FnOnce(&mut Value)) -> Result<(), String> {
    let fail = |what: &str, e: String| format!("cannot {what} {}: {e}", path.display());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| fail("create the folder of", e.to_string()))?;
        if !fsx::is_real_dir(dir) {
            return Err(fail(
                "use the folder of",
                format!("{} is not a folder", dir.display()),
            ));
        }
    }
    // O_NONBLOCK: a named pipe in the lock's place gives an error, not a wait for a reader.
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(lock_path(path))
        .map_err(|e| fail("open the lock of", e.to_string()))?;
    let regular = lock.metadata().is_ok_and(|m| m.file_type().is_file());
    if !regular {
        return Err(fail(
            "use the lock of",
            "the lock is not a regular file".to_string(),
        ));
    }
    match wait {
        None => lock.lock().map_err(|e| fail("lock", e.to_string()))?,
        Some(wait) => {
            let end = Instant::now() + wait;
            loop {
                match lock.try_lock() {
                    Ok(()) => break,
                    Err(TryLockError::WouldBlock) if Instant::now() < end => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(TryLockError::WouldBlock) => {
                        return Err(fail("lock", "the store is busy".to_string()));
                    }
                    Err(TryLockError::Error(e)) => return Err(fail("lock", e.to_string())),
                }
            }
        }
    }
    let mut value = match load(path) {
        Loaded::Object(v) => v,
        Loaded::Nothing => Value::Object(Map::new()),
        Loaded::Unusable(bytes) => {
            fsx::atomic_write(&bad_path(path), &bytes, 0o600, ".tmp-", ".part")
                .map_err(|e| fail("keep a .bad copy of", e.py_str()))?;
            Value::Object(Map::new())
        }
    };
    f(&mut value);
    let mut text = json::dumps(&value, &json::STATE);
    text.push('\n');
    // The lock is released when `lock` closes, after the rename.
    fsx::atomic_write(path, text.as_bytes(), 0o600, ".tmp-", ".part")
        .map_err(|e| fail("write", e.py_str()))
}
