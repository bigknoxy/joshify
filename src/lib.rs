/// Prefix of the first line of `joshify --version`.
///
/// `joshify update` smoke-tests a downloaded binary against this, so the
/// printer and the check must not be able to drift apart.
pub const VERSION_PREFIX: &str = "Joshify ";

/// The exact first line of `joshify --version`.
pub fn version_line() -> String {
    format!("{VERSION_PREFIX}{}", env!("CARGO_PKG_VERSION"))
}

pub mod album_art;
pub mod api;
pub mod auth;
pub mod cli;
pub mod config;
pub mod connect;
pub mod input;
pub mod keyring_store;
pub mod keys;
pub mod librespot_auth;
pub mod logging;
pub mod lyrics;
pub mod manage;
pub mod playback;
pub mod playback_keys;
pub mod player;
pub mod search;
pub mod session;
pub mod setup;
pub mod state;
pub mod themes;
pub mod ui;

/// CLI arguments for non-interactive mode
#[derive(Debug, Clone, Default)]
pub struct CliArgs {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub redirect_uri: Option<String>,
    pub help: bool,
    pub test_search: bool,
    /// Run credential setup and OAuth, then exit without starting the TUI.
    pub setup: bool,
    /// Print the version and exit.
    pub version: bool,
    /// A self-management subcommand, if one was given.
    pub command: Option<Subcommand>,
}

/// Subcommands that do not need a Spotify session.
///
/// Note the playback subcommands in `src/cli.rs` are deliberately NOT wired up:
/// they are stubs that print fabricated data (`cmd_status` returns
/// "Test Track"), so making them reachable would advertise functionality that
/// does not exist. See #48 and #23.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subcommand {
    Update(crate::manage::UpdateOptions),
    Uninstall(crate::manage::UninstallOptions),
}

/// Names of the secret-bearing flags that were given on the command line.
pub fn secret_flags_used(args: &CliArgs) -> Vec<&'static str> {
    let mut used = Vec::new();
    if args.client_secret.is_some() {
        used.push("--client-secret");
    }
    if args.access_token.is_some() {
        used.push("--access-token");
    }
    if args.refresh_token.is_some() {
        used.push("--refresh-token");
    }
    used
}

/// The environment variable that should be preferred over a secret flag.
pub fn secret_flag_env(flag: &str) -> &'static str {
    match flag {
        "--client-secret" => "SPOTIFY_CLIENT_SECRET",
        "--access-token" => "SPOTIFY_ACCESS_TOKEN",
        _ => "SPOTIFY_REFRESH_TOKEN",
    }
}

/// The full `--help` text.
pub fn help_text() -> String {
    let config = auth::get_config_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "~/.config/joshify".to_string());
    format!(
        "Joshify - Terminal Spotify Client

USAGE:
    joshify [OPTIONS]

QUICK START:
    joshify --setup        Connect your Spotify account (opens a browser once)
    joshify                Start the player

OPTIONS:
    --setup                Run credential setup and OAuth, then exit
    --version, -V          Print the version and exit
    --help, -h             Show this help message
    --redirect-uri <URI>   OAuth Redirect URI (default: http://127.0.0.1:8888/callback)
    --client-id <ID>       Spotify Client ID (or SPOTIFY_CLIENT_ID)
    Flags also accept the --flag=value form.

ADVANCED / CI:
    --client-secret <SEC>  Spotify Client Secret (or SPOTIFY_CLIENT_SECRET)
    --access-token <TOK>   Spotify Access Token (or SPOTIFY_ACCESS_TOKEN)
    --refresh-token <TOK>  Spotify Refresh Token (or SPOTIFY_REFRESH_TOKEN)
        Prefer the SPOTIFY_* environment variable for these three: values given
        on the command line are visible to other users via ps and shell history.
    --test-search          (debug) Test search API and exit

COMMANDS:
    update                 Update to the latest release (no-op if current)
      --check              Report whether an update exists, change nothing
      --version <TAG>      Install a specific release instead of the latest
    uninstall              Remove joshify, keeping config and cache
      --purge              Also delete config, credentials and cache
      --keep-data          Explicitly keep them (the default)
      --yes, -y            Do not prompt before deleting data

ENVIRONMENT VARIABLES:
    SPOTIFY_CLIENT_ID      Spotify Client ID
    SPOTIFY_CLIENT_SECRET  Spotify Client Secret
    SPOTIFY_ACCESS_TOKEN   Spotify Access Token
    SPOTIFY_REFRESH_TOKEN  Spotify Refresh Token
    SPOTIFY_TOKEN_EXPIRES_AT  Token expiry as a Unix timestamp
    SPOTIFY_REDIRECT_URI   OAuth Redirect URI

    SPOTIFY_CLIENT_ID, SPOTIFY_CLIENT_SECRET and one of
    SPOTIFY_ACCESS_TOKEN / SPOTIFY_REFRESH_TOKEN must ALL be set
    together to skip the browser. Setting only some of them still
    opens a browser and waits for the callback.

EXAMPLES:
    # Interactive mode (default)
    joshify

    # Non-interactive with environment variables
    export SPOTIFY_CLIENT_ID=xxx
    export SPOTIFY_CLIENT_SECRET=yyy
    export SPOTIFY_ACCESS_TOKEN=zzz
    joshify

FILES:
    Config:  {config}
    Log:     ~/.cache/joshify/logs/joshify.log

Press ? inside the app for keyboard controls.
"
    )
}

/// A command-line usage error.
#[derive(Debug, PartialEq, Eq)]
pub enum CliError {
    UnknownOption(String),
    MissingValue(String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::UnknownOption(o) => write!(f, "unknown option '{o}'"),
            CliError::MissingValue(o) => write!(f, "'{o}' requires a value"),
        }
    }
}

/// Turn `--flag=value` into `--flag`, `value`; everything else is untouched.
pub fn split_equals_args(args: Vec<String>) -> Vec<String> {
    let mut result = Vec::with_capacity(args.len());
    for arg in args {
        match arg.split_once('=') {
            Some((flag, value)) if arg.starts_with("--") => {
                result.push(flag.to_string());
                result.push(value.to_string());
            }
            _ => result.push(arg),
        }
    }
    result
}

impl CliArgs {
    /// Parse the process arguments; on a usage error print it and exit 2.
    pub fn parse() -> Self {
        match Self::try_parse_from(std::env::args().collect()) {
            Ok(args) => args,
            Err(e) => {
                eprintln!("error: {e}");
                eprintln!("Try 'joshify --help'.");
                std::process::exit(2);
            }
        }
    }

    /// Parse `cli_args`, whose first element is the program name.
    pub fn try_parse_from(cli_args: Vec<String>) -> Result<Self, CliError> {
        let mut args = CliArgs::default();
        let cli_args = split_equals_args(cli_args);

        if let Some(name) = cli_args.get(1) {
            let rest = &cli_args[2..];
            let has = |flag: &str| rest.iter().any(|a| a == flag);
            let is_subcommand = matches!(name.as_str(), "update" | "uninstall");

            // `joshify update --help` must still print help rather than being
            // swallowed by the subcommand branch.
            if is_subcommand && (has("--help") || has("-h")) {
                args.help = true;
                return Ok(args);
            }

            match name.as_str() {
                "update" => {
                    // A bare `--version` with nothing after it is a mistake, not
                    // a request for the latest release - say so instead of
                    // quietly doing something else.
                    let pinned = rest.iter().position(|a| a == "--version").map(|i| {
                        rest.get(i + 1).cloned().unwrap_or_else(|| {
                            eprintln!(
                                "error: --version needs a release tag, e.g. --version v0.7.7"
                            );
                            std::process::exit(2);
                        })
                    });

                    args.command = Some(Subcommand::Update(crate::manage::UpdateOptions {
                        check_only: has("--check"),
                        version: pinned,
                    }));
                    return Ok(args);
                }
                "uninstall" => {
                    args.command = Some(Subcommand::Uninstall(crate::manage::UninstallOptions {
                        // --keep-data is the explicit opposite of --purge, for
                        // scripts that want to state the default outright.
                        purge: has("--purge") && !has("--keep-data"),
                        assume_yes: has("--yes") || has("-y"),
                    }));
                    return Ok(args);
                }
                _ => {}
            }
        }

        let mut i = 1;

        while i < cli_args.len() {
            match cli_args[i].as_str() {
                flag @ ("--client-id" | "--client-secret" | "--access-token"
                | "--refresh-token" | "--redirect-uri") => {
                    let value = match cli_args.get(i + 1) {
                        Some(v) if !v.starts_with("--") => v.clone(),
                        _ => return Err(CliError::MissingValue(flag.to_string())),
                    };
                    match flag {
                        "--client-id" => args.client_id = Some(value),
                        "--client-secret" => args.client_secret = Some(value),
                        "--access-token" => args.access_token = Some(value),
                        "--refresh-token" => args.refresh_token = Some(value),
                        _ => args.redirect_uri = Some(value),
                    }
                    i += 2;
                }
                "--help" | "-h" => {
                    args.help = true;
                    i += 1;
                }
                "--test-search" => {
                    args.test_search = true;
                    i += 1;
                }
                "--setup" => {
                    args.setup = true;
                    i += 1;
                }
                "--version" | "-V" => {
                    args.version = true;
                    i += 1;
                }
                other if other.starts_with('-') => {
                    return Err(CliError::UnknownOption(other.to_string()));
                }
                _ => {
                    i += 1;
                }
            }
        }

        Ok(args)
    }

    /// Print the version and nothing else.
    ///
    /// Kept trivially parseable: install.sh reads the last whitespace-separated
    /// field of the first line to decide whether an install is already current.
    pub fn print_version() {
        println!("{}", crate::version_line());
    }

    pub fn print_help() {
        print!("{}", help_text());
    }
}

#[cfg(test)]
mod subcommand_tests {

    /// Regression for #48/#54: a subcommand that is parsed but never dispatched
    /// is worse than one that does not exist. `--version` shipped broken for
    /// four releases exactly this way, so assert the wiring, not just the enum.
    #[test]
    fn main_dispatches_every_subcommand() {
        let main_src = include_str!("main.rs");
        // Match the full call expression: a bare name prefix would also match a
        // renamed-away function such as run_update_UNWIRED.
        for handler in [
            "manage::run_update(&options)",
            "manage::run_uninstall(&options)",
        ] {
            assert!(
                main_src.contains(handler),
                "{handler} is unreachable from main; parsing it is not enough (#48)"
            );
        }
    }

    /// The stub playback commands in src/cli.rs must stay unreachable: they
    /// print fabricated data (cmd_status returns "Test Track"), so wiring them
    /// up would advertise functionality that does not exist (#48, #23).
    #[test]
    fn stub_playback_commands_are_not_wired_up() {
        let main_src = include_str!("main.rs");
        assert!(
            !main_src.contains("CliHandler"),
            "src/cli.rs is a stub; do not make it reachable until it is real (#48)"
        );
    }

    #[test]
    fn help_documents_the_subcommands() {
        let lib_src = include_str!("lib.rs");
        for text in ["    update ", "    uninstall ", "--purge", "--keep-data"] {
            assert!(lib_src.contains(text), "help text should mention {text}");
        }
    }
}

#[cfg(test)]
mod cli_args_tests {
    use super::*;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn unknown_flag_is_error() {
        assert_eq!(
            CliArgs::try_parse_from(argv(&["joshify", "--acess-token", "x"])).unwrap_err(),
            CliError::UnknownOption("--acess-token".into())
        );
    }

    #[test]
    fn value_flag_without_value_is_error() {
        assert_eq!(
            CliArgs::try_parse_from(argv(&["joshify", "--client-id"])).unwrap_err(),
            CliError::MissingValue("--client-id".into())
        );
        assert_eq!(
            CliArgs::try_parse_from(argv(&["joshify", "--client-id", "--setup"])).unwrap_err(),
            CliError::MissingValue("--client-id".into())
        );
    }

    #[test]
    fn equals_form_parses() {
        let a = CliArgs::try_parse_from(argv(&["joshify", "--client-id=abc"])).unwrap();
        assert_eq!(a.client_id.as_deref(), Some("abc"));
        let a = CliArgs::try_parse_from(argv(&["joshify", "--client-secret=a=b"])).unwrap();
        assert_eq!(a.client_secret.as_deref(), Some("a=b"));
    }

    #[test]
    fn known_flags_still_parse() {
        let a = CliArgs::try_parse_from(argv(&["joshify", "--setup", "--version"])).unwrap();
        assert!(a.setup && a.version);
    }

    #[test]
    fn no_args_ok() {
        let a = CliArgs::try_parse_from(argv(&["joshify"])).unwrap();
        assert!(a.client_id.is_none() && !a.help && !a.setup && a.command.is_none());
    }
}

#[cfg(test)]
mod help_tests {
    use super::*;

    #[test]
    fn help_mentions_quick_start() {
        let t = help_text();
        assert!(t.contains("joshify --setup"));
        assert!(t.contains("Press ? inside the app"));
    }

    #[test]
    fn help_warns_about_secret_flags() {
        assert!(help_text().contains("visible to other users"));
    }

    #[test]
    fn secret_flags_used_lists_only_set_flags() {
        let args = CliArgs {
            client_secret: Some("s".into()),
            ..Default::default()
        };
        assert_eq!(secret_flags_used(&args), vec!["--client-secret"]);
        assert!(secret_flags_used(&CliArgs::default()).is_empty());
    }
}
