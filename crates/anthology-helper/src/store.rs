//! Small JSON stores under `<ah>/helper/` (record, spend, connection state), and the token
//! counts they and the engine share.
//!
//! Every update takes an exclusive lock on `<path>.lock`, reads the file, runs the caller's
//! change and writes the file again through a temp file and a rename. Two helper jobs that
//! finish together therefore never lose an update. A reader takes no lock: the rename means it
//! sees the old file or the new one, never half of one.

use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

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

/// The store's contents. A missing file, one that cannot be read, text that is not UTF-8 or not
/// JSON, and JSON that is not an object all read as `{}`.
pub fn read_json(path: &Path) -> Value {
    let parsed = fsx::read_regular(path, None)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| json::loads(&text).ok());
    match parsed {
        Some(v) if v.as_object().is_some() => v,
        _ => Value::Object(Map::new()),
    }
}

/// Changes the store under an exclusive lock and writes it back at mode 600. A missing or
/// unreadable file starts as `{}`, so a damaged store is replaced, not an error.
pub fn update_json(path: &Path, f: impl FnOnce(&mut Value)) -> Result<(), String> {
    let fail = |what: &str, e: String| format!("cannot {what} {}: {e}", path.display());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fsx::mkdir_parents(dir).map_err(|e| fail("create the folder of", e.py_str()))?;
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(lock_path(path))
        .map_err(|e| fail("open the lock of", e.to_string()))?;
    lock.lock().map_err(|e| fail("lock", e.to_string()))?;
    let mut value = read_json(path);
    f(&mut value);
    let mut text = json::dumps(&value, &json::STATE);
    text.push('\n');
    // The lock is released when `lock` closes, after the rename.
    fsx::atomic_write(path, text.as_bytes(), 0o600, ".tmp-", ".part")
        .map_err(|e| fail("write", e.py_str()))
}
