//! Interactive setup wizard for Spotify credentials

use anyhow::Result;
use dialoguer::{theme::ColorfulTheme, Input};

use crate::auth::{
    exchange_code_for_token, generate_state, get_config_dir, get_oauth_url_with_state,
    open_browser, run_oauth_callback_server, save_oauth_config, Credentials, OAuthConfig,
    StoreKind,
};

/// Run the interactive setup wizard
pub fn run_setup() -> Result<OAuthConfig> {
    let theme = ColorfulTheme::default();

    println!("\n╔══════════════════════════════════════╗");
    println!("║       Joshify - Spotify Setup        ║");
    println!("╚══════════════════════════════════════╝\n");

    println!("Step 1: Get credentials from Spotify");
    println!("  • Go to: https://developer.spotify.com/dashboard");
    println!("  • Create an app (or select existing)");
    println!("  • Copy Client ID and Secret\n");

    // Get Client ID
    let client_id: String = Input::with_theme(&theme)
        .with_prompt("Client ID")
        .validate_with(|input: &String| -> Result<(), &str> {
            if input.is_empty() {
                Err("Required")
            } else if input.len() < 10 {
                Err("Too short")
            } else {
                Ok(())
            }
        })
        .interact_text()?;

    // Get Client Secret
    let client_secret: String = Input::with_theme(&theme)
        .with_prompt("Client Secret")
        .validate_with(|input: &String| -> Result<(), &str> {
            if input.is_empty() {
                Err("Required")
            } else if input.len() < 10 {
                Err("Too short")
            } else {
                Ok(())
            }
        })
        .interact_text()?;

    // Redirect URI
    let default_redirect = "http://127.0.0.1:8888/callback";
    let redirect_uri: String = Input::with_theme(&theme)
        .with_prompt("Redirect URI")
        .default(default_redirect.to_string())
        .interact_text()?;

    let redirect_uri = if redirect_uri.is_empty()
        || (!redirect_uri.starts_with("http://") && !redirect_uri.starts_with("https://"))
    {
        default_redirect.to_string()
    } else {
        redirect_uri
    };

    // Save config
    let config = OAuthConfig {
        client_id,
        client_secret,
        redirect_uri,
    };
    save_oauth_config(&config)?;

    println!("\n✓ Credentials saved\n");
    Ok(config)
}

/// Confirmation shown after credentials are saved: where they live and what
/// to run next.
pub fn saved_message(kind: StoreKind, config_dir: &std::path::Path) -> String {
    let location = match kind {
        StoreKind::Keyring => "the system keyring".to_string(),
        StoreKind::File => format!("{} (file)", config_dir.join("credentials.json").display()),
    };
    format!("Saved credentials to {location}\n  Start joshify with: joshify")
}

/// What `run_oauth_flow` should do with whatever credentials are on disk
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum SetupAction {
    /// The stored token is still valid
    UseExisting,
    /// The token expired but a refresh token is available
    TryRefresh,
    /// No usable credentials: authorize in the browser
    Browser,
}

/// Decide how to obtain a usable session from the stored credentials
pub fn setup_action(creds: Option<&Credentials>) -> SetupAction {
    match creds {
        None => SetupAction::Browser,
        Some(c) if !c.is_expired() => SetupAction::UseExisting,
        Some(c) if c.refresh_token.is_some() => SetupAction::TryRefresh,
        Some(_) => SetupAction::Browser,
    }
}

/// Run the OAuth browser flow
pub async fn run_oauth_flow(config: &OAuthConfig) -> Result<bool> {
    use crate::auth::{load_credentials, refresh_credentials, save_credentials};

    // Reuse a valid session, or renew an expired one, before bothering the user
    let existing = load_credentials()?;
    match setup_action(existing.as_ref()) {
        SetupAction::UseExisting => return Ok(true),
        SetupAction::TryRefresh => {
            if let Some(creds) = existing.as_ref() {
                match refresh_credentials(config, creds).await {
                    Ok(fresh) => {
                        save_credentials(&fresh)?;
                        println!("✓ Session refreshed\n");
                        return Ok(true);
                    }
                    Err(e) => {
                        tracing::warn!("Token refresh failed, falling back to browser: {e:#}");
                    }
                }
            }
        }
        SetupAction::Browser => {}
    }

    println!("\nStep 2: Authorize Joshify with Spotify");

    let state = generate_state();
    let auth_url = get_oauth_url_with_state(config, &state)?;

    // Never hard-fail on the browser: on a headless box, over SSH, or under
    // WSL there may be no browser to launch, but the user can still open the
    // URL themselves. Printing it unconditionally is what turns an indefinite
    // "Waiting for authorization..." into something actionable (issue #47).
    match open_browser(&auth_url) {
        Ok(()) => println!("  Opening browser..."),
        Err(e) => println!("  Could not open a browser automatically: {e}"),
    }

    println!("\n  If no browser opened, visit this URL to authorize:\n");
    println!("    {auth_url}\n");
    println!("  Callback listener: {}", config.redirect_uri);
    println!("  Waiting for authorization (Ctrl-C to cancel)...\n");

    let code = run_oauth_callback_server(config, &state).await?;

    println!("✓ Authorization received");

    if let Some(kind) = exchange_code_for_token(config, &code).await? {
        println!("✓ {}\n", saved_message(kind, &get_config_dir()?));
    }
    Ok(false) // Fresh auth completed
}

/// Check if credentials are configured, run setup if not
pub fn ensure_configured() -> Result<OAuthConfig> {
    use crate::auth::load_oauth_config;

    match load_oauth_config() {
        Ok(config) if !config.client_id.is_empty() => Ok(config),
        _ => {
            println!("\nNo credentials found. Running setup...\n");
            run_setup()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_message_for_file_mentions_path() {
        let msg = saved_message(StoreKind::File, std::path::Path::new("/cfg/joshify"));
        assert!(msg.contains("/cfg/joshify"), "{msg}");
        assert!(msg.contains("credentials.json"), "{msg}");
        assert!(msg.contains("joshify"), "{msg}");
    }

    #[test]
    fn saved_message_for_keyring_mentions_keyring() {
        let msg = saved_message(StoreKind::Keyring, std::path::Path::new("/cfg/joshify"));
        assert!(msg.contains("keyring"), "{msg}");
        assert!(!msg.contains("credentials.json"), "{msg}");
        assert!(msg.contains("joshify"), "{msg}");
    }

    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn creds(expires_at: u64, refresh: Option<&str>) -> Credentials {
        Credentials {
            access_token: "a".into(),
            refresh_token: refresh.map(String::from),
            expires_at,
        }
    }

    #[test]
    fn setup_action_none_is_browser() {
        assert_eq!(setup_action(None), SetupAction::Browser);
    }

    #[test]
    fn setup_action_valid_token_uses_existing() {
        let c = creds(now() + 3600, Some("r"));
        assert_eq!(setup_action(Some(&c)), SetupAction::UseExisting);
    }

    #[test]
    fn setup_action_expired_with_refresh_tries_refresh() {
        let c = creds(now().saturating_sub(10), Some("r"));
        assert_eq!(setup_action(Some(&c)), SetupAction::TryRefresh);
    }

    #[test]
    fn setup_action_expired_without_refresh_is_browser() {
        let c = creds(now().saturating_sub(10), None);
        assert_eq!(setup_action(Some(&c)), SetupAction::Browser);
    }
}
