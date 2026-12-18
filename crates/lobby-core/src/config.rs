//! Server configuration. The Python kept these in module globals set by `cmd_up`; here they
//! live in one `Config` owned by the server so the gate, brain and HTTP layers read the same
//! values without a global.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    pub name: String,
    pub goal: String,
    pub repo: PathBuf,
    pub repo_url: String,
    pub verify: String,
    pub verify_timeout: u64,
    pub lease: f64,
    pub max_attempts: i64,
    pub gate_verify_only: bool,
    pub host_token: String,
    pub host_writes_only: bool,
    pub max_body: usize,
    pub state_dir: PathBuf,
    /// Planner defaults for a new lobby (on unless `--no-planner`); runtime state lives in meta.
    pub planner_enabled: bool,
    pub planner_bin: String,
    pub planner_cmd: String,
    pub planner_profile: String,
    pub plan_timeout: u64,
    /// Master brain default for a new lobby (on unless `--no-brain`); runtime state in meta.
    pub brain_enabled: bool,
    pub brain_bin: String,
    pub brain_cmd: String,
    pub brain_profile: String,
    pub brain_interval: f64,
    pub auto_mode: bool,
    pub auto_rounds: i64,
    pub auto_resume_rounds: i64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            name: "lobby".into(),
            goal: String::new(),
            repo: PathBuf::from("."),
            repo_url: String::new(),
            verify: String::new(),
            verify_timeout: 300,
            lease: 600.0,
            max_attempts: 3,
            gate_verify_only: false,
            host_token: String::new(),
            host_writes_only: false,
            max_body: 12 * 1024 * 1024,
            state_dir: PathBuf::from("."),
            planner_enabled: true,
            planner_bin: "hermes".into(),
            planner_cmd: String::new(),
            planner_profile: String::new(),
            plan_timeout: 600,
            brain_enabled: true,
            brain_bin: "hermes".into(),
            brain_cmd: String::new(),
            brain_profile: String::new(),
            brain_interval: 20.0,
            auto_mode: true,
            auto_rounds: 8,
            auto_resume_rounds: 1,
        }
    }
}

impl Config {
    /// Room for one 4 MB brief image as base64 (4 * 1024 * 1024 * 4/3).
    pub const MAX_IMAGE: usize = 4 * 1024 * 1024;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_enable_planner_brain_and_auto() {
        let c = Config::default();
        assert!(c.planner_enabled, "planner is on by default");
        assert!(c.brain_enabled, "master brain is on by default");
        assert!(c.auto_mode, "auto mode is on by default");
    }
}
