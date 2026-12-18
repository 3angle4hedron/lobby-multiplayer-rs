//! Hermes profile support: resolve `--profile` / `LOBBY_PROFILE` and build the argv that
//! routes a Hermes call through `hermes -p <profile> chat -q ...`.
//!
//! Hermes accepts `-p <name>` (or `--profile <name>`) only as a global option *before* the
//! subcommand, so the profile prefix must come in front of `chat`, not after it.

/// Environment fallback for `--profile`.
pub const ENV: &str = "LOBBY_PROFILE";

/// A profile name is a short slug; it is passed as its own argv element (never through a
/// shell), and rejected here when empty, too long or starting with `-` so it cannot be read
/// as another Hermes flag.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Pure resolution order: explicit `--profile` wins, then the `LOBBY_PROFILE` value, else empty.
pub fn resolve_from(cli: &str, env: Option<&str>) -> String {
    let cli = cli.trim();
    if !cli.is_empty() {
        return cli.to_string();
    }
    env.unwrap_or("").trim().to_string()
}

/// Resolve the profile from `--profile` with the `LOBBY_PROFILE` environment fallback.
pub fn resolve(cli: &str) -> String {
    let env = std::env::var(ENV).ok();
    resolve_from(cli, env.as_deref())
}

/// Hermes argv for one non-interactive call. With no profile this is the original
/// `chat -q <prompt> -Q`; with one it becomes `-p <profile> chat -q <prompt> -Q`.
pub fn hermes_args(profile: &str, prompt: &str, extra: &[String]) -> Vec<String> {
    let mut args = Vec::new();
    if !profile.is_empty() {
        args.push("-p".to_string());
        args.push(profile.to_string());
    }
    args.push("chat".to_string());
    args.push("-q".to_string());
    args.push(prompt.to_string());
    args.push("-Q".to_string());
    args.extend(extra.iter().cloned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_cli_before_env() {
        assert_eq!(resolve_from("", None), "");
        assert_eq!(resolve_from("", Some("  ")), "");
        assert_eq!(resolve_from("", Some("repo-engineer")), "repo-engineer");
        assert_eq!(resolve_from("researcher", Some("repo-engineer")), "researcher");
        assert_eq!(resolve_from("  red-team  ", None), "red-team");
    }

    #[test]
    fn profile_names_are_safe_slugs() {
        assert!(valid_name("repo-engineer"));
        assert!(valid_name("3d-print-lab"));
        assert!(valid_name("local_models.v2"));
        assert!(!valid_name(""));
        assert!(!valid_name("-p"));
        assert!(!valid_name("two words"));
        assert!(!valid_name("a/b"));
        assert!(!valid_name("x\ny"));
        assert!(!valid_name(&"a".repeat(65)));
    }

    #[test]
    fn hermes_args_puts_profile_before_the_subcommand() {
        let none = hermes_args("", "do it", &[]);
        assert_eq!(none, vec!["chat", "-q", "do it", "-Q"]);

        let profiled = hermes_args("repo-engineer", "do it", &["--max-turns".into(), "8".into()]);
        assert_eq!(profiled, vec!["-p", "repo-engineer", "chat", "-q", "do it", "-Q", "--max-turns", "8"]);
    }
}
