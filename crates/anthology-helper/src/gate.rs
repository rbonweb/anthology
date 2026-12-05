//! The gate: whether a job may start at all.
//!
//! The caller (`anthology helper run`) reads the world and fills [`GateInputs`]; [`gate`] only
//! decides. Nothing in a failed gate has started a program or touched a folder.

use std::path::PathBuf;

use crate::config::{self, HelperConfig};
use crate::keyfile::{KeyFileError, KeyFileInfo};

/// What the caller found out.
pub struct GateInputs {
    /// The repo's `helper` switch is on (and the repo is approved).
    pub switch_on: bool,
    /// The `claude` program, when there is one.
    pub claude: Option<PathBuf>,
    /// `docker info` answered.
    pub docker_running: bool,
    /// The saved config: `Ok(None)` when there is none, `Err` when the file cannot be used.
    pub config: Result<Option<HelperConfig>, String>,
    /// The key file check, made only when there is a valid config to name the file.
    pub key: Option<Result<KeyFileInfo, KeyFileError>>,
}

/// The config and the `claude` program, or the first reason the job may not start. The reasons,
/// in order: the switch, the config (missing, then unusable), the key file, `claude`, Docker.
pub fn gate(i: GateInputs) -> Result<(HelperConfig, PathBuf), String> {
    if !i.switch_on {
        return Err("helper is off for this repo".to_string());
    }
    let cfg = match i.config {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return Err("no helper config; run /anthology:setup".to_string()),
        Err(e) => return Err(format!("config: {e}")),
    };
    let problems = config::validate(&cfg);
    if !problems.is_empty() {
        return Err(format!("config: {}", problems.join("; ")));
    }
    match i.key {
        Some(Ok(_)) => {}
        Some(Err(e)) => return Err(format!("key file: {e}")),
        None => return Err("key file: not checked".to_string()),
    }
    let Some(claude) = i.claude else {
        return Err("claude not found".to_string());
    };
    if !i.docker_running {
        return Err("Docker is not running".to_string());
    }
    Ok((cfg, claude))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Connection, defaults};

    fn cfg() -> HelperConfig {
        defaults(
            "k.env",
            "OPENCODE_API_KEY",
            vec![Connection {
                id: "conn-a".to_string(),
                label: "a".to_string(),
                enabled: true,
            }],
            false,
        )
    }

    fn good() -> GateInputs {
        GateInputs {
            switch_on: true,
            claude: Some(PathBuf::from("/bin/claude")),
            docker_running: true,
            config: Ok(Some(cfg())),
            key: Some(Ok(KeyFileInfo {
                path: PathBuf::from("/k.env"),
                dir_mode_ok: true,
            })),
        }
    }

    #[test]
    fn everything_in_order_passes_and_returns_the_config_and_claude() {
        let (got, claude) = gate(good()).expect("passes");
        assert_eq!(got, cfg());
        assert_eq!(claude, PathBuf::from("/bin/claude"));
    }

    #[test]
    fn each_reason_comes_in_its_place() {
        // Every input is bad; fixing the first reason shows the next.
        let mut i = GateInputs {
            switch_on: false,
            claude: None,
            docker_running: false,
            config: Ok(None),
            key: Some(Err(KeyFileError::Missing)),
        };
        let reason = |i: GateInputs| gate(i).expect_err("refused");
        assert_eq!(reason(clone(&i)), "helper is off for this repo");
        i.switch_on = true;
        assert_eq!(reason(clone(&i)), "no helper config; run /anthology:setup");
        i.config = Err("cannot read config.json: nope".to_string());
        assert_eq!(reason(clone(&i)), "config: cannot read config.json: nope");
        let mut bad = cfg();
        bad.key_file = "bad".to_string();
        i.config = Ok(Some(bad));
        assert!(reason(clone(&i)).starts_with("config: key_file "));
        i.config = Ok(Some(cfg()));
        assert_eq!(reason(clone(&i)), "key file: the key file does not exist");
        i.key = Some(Ok(KeyFileInfo {
            path: PathBuf::from("/k.env"),
            dir_mode_ok: false,
        }));
        assert_eq!(reason(clone(&i)), "claude not found");
        i.claude = Some(PathBuf::from("/bin/claude"));
        assert_eq!(reason(clone(&i)), "Docker is not running");
        i.docker_running = true;
        assert!(gate(i).is_ok());
    }

    fn clone(i: &GateInputs) -> GateInputs {
        GateInputs {
            switch_on: i.switch_on,
            claude: i.claude.clone(),
            docker_running: i.docker_running,
            config: i.config.clone(),
            key: i.key.clone(),
        }
    }
}
