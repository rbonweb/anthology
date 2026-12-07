//! The helper's gates.
//!
//! [`config_ready`] is the ready check for session start: a valid config and a usable key file.
//! It only reads files; it never spawns a process and never puts the key's value in the result.
//!
//! [`gate`] decides whether a job may start at all. The caller (`anthology helper run`) reads the
//! world and fills [`GateInputs`]; [`gate`] only decides. Nothing in a failed gate has started a
//! program or touched a folder.

use std::path::PathBuf;

use anthology_core::Env;

use crate::config::{self, HelperConfig};
use crate::keyfile::{self, KeyFileError, KeyFileInfo};

/// True when the config loads, [`config::validate`] finds nothing wrong and the key file it names
/// passes [`keyfile::check_key_file`]. Any failure, including a file that cannot be read, is
/// `false`.
pub fn config_ready(env: &Env) -> bool {
    let Ok(Some(cfg)) = config::load(env) else {
        return false;
    };
    config::validate(&cfg).is_empty()
        && keyfile::check_key_file(env, &cfg.key_file, &cfg.key_var).is_ok()
}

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

/// The same inputs, each read only when the gate gets to it: a repo with the switch off never
/// reads the config or the key file and never starts `docker`.
pub struct LazyInputs<'a> {
    pub switch_on: &'a dyn Fn() -> bool,
    pub config: &'a dyn Fn() -> Result<Option<HelperConfig>, String>,
    /// Called with the valid config, to check the key file it names.
    pub key: &'a dyn Fn(&HelperConfig) -> Option<Result<KeyFileInfo, KeyFileError>>,
    pub claude: &'a dyn Fn() -> Option<PathBuf>,
    pub docker_running: &'a dyn Fn() -> bool,
}

/// The config and the `claude` program, or the first reason the job may not start. The reasons,
/// in order: the switch, the config (missing, then unusable), the key file, `claude`, Docker.
pub fn gate(i: GateInputs) -> Result<(HelperConfig, PathBuf), String> {
    gate_lazy(&LazyInputs {
        switch_on: &|| i.switch_on,
        config: &|| i.config.clone(),
        key: &|_| i.key.clone(),
        claude: &|| i.claude.clone(),
        docker_running: &|| i.docker_running,
    })
}

/// [`gate`] over inputs that are read in the gate's own order, each one only if the earlier ones
/// passed.
pub fn gate_lazy(i: &LazyInputs) -> Result<(HelperConfig, PathBuf), String> {
    if !(i.switch_on)() {
        return Err("helper is off for this repo".to_string());
    }
    let cfg = match (i.config)() {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return Err("no helper config; run /anthology:setup".to_string()),
        Err(e) => return Err(format!("config: {e}")),
    };
    let problems = config::validate(&cfg);
    if !problems.is_empty() {
        return Err(format!("config: {}", problems.join("; ")));
    }
    match (i.key)(&cfg) {
        Some(Ok(_)) => {}
        Some(Err(e)) => return Err(format!("key file: {e}")),
        None => return Err("key file: not checked".to_string()),
    }
    let Some(claude) = (i.claude)() else {
        return Err("claude not found".to_string());
    };
    if !(i.docker_running)() {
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

    #[test]
    fn a_refusal_reads_no_later_input() {
        use std::cell::Cell;
        let reads = Cell::new(0);
        let seen = || reads.set(reads.get() + 1);
        let refused = |on: bool, config: Result<Option<HelperConfig>, String>| {
            gate_lazy(&LazyInputs {
                switch_on: &|| on,
                config: &|| {
                    seen();
                    config.clone()
                },
                key: &|_| {
                    seen();
                    None
                },
                claude: &|| {
                    seen();
                    None
                },
                docker_running: &|| {
                    seen();
                    false
                },
            })
        };
        assert!(refused(false, Ok(Some(cfg()))).is_err());
        assert_eq!(reads.get(), 0, "the switch is off: nothing else is read");
        assert!(refused(true, Ok(None)).is_err());
        assert_eq!(
            reads.get(),
            1,
            "no config: the key, claude and Docker are not read"
        );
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
