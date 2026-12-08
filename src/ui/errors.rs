//! Error handling utilities for the Spotify authentication flow.

/// Display form of the log file path shown in the unauthenticated banner.
pub fn log_path_display() -> &'static str {
    "~/.cache/joshify/joshify.log"
}

/// Turn an authentication error into a short, actionable message.
pub fn auth_error_hint(err: &anyhow::Error) -> String {
    let msg = err.to_string().to_lowercase();

    if msg.contains("invalid_client") || msg.contains("invalid client") {
        "Spotify rejected the client id/secret. Run: joshify --setup".to_string()
    } else if msg.contains("invalid_grant") || msg.contains("expired") || msg.contains("revoked") {
        "Your Spotify login expired. Run: joshify --setup".to_string()
    } else if msg.contains("dns")
        || msg.contains("connect")
        || msg.contains("timed out")
        || msg.contains("network")
    {
        "Cannot reach Spotify. Check your network and retry.".to_string()
    } else {
        "Spotify sign-in failed. Run: joshify --setup".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    #[test]
    fn hint_invalid_client() {
        let err = anyhow!("invalid_client");
        assert_eq!(
            auth_error_hint(&err),
            "Spotify rejected the client id/secret. Run: joshify --setup"
        );
    }

    #[test]
    fn log_path_display_matches_where_the_log_is_written() {
        // main.rs writes <HOME>/.cache/joshify/<LOG_FILE>.
        assert_eq!(
            log_path_display(),
            format!("~/.cache/joshify/{}", crate::logging::LOG_FILE)
        );
    }

    #[test]
    fn hint_expired_login() {
        let err = anyhow!("invalid_grant");
        assert_eq!(
            auth_error_hint(&err),
            "Your Spotify login expired. Run: joshify --setup"
        );
    }

    #[test]
    fn hint_network() {
        let err = anyhow!("connection timed out");
        assert_eq!(
            auth_error_hint(&err),
            "Cannot reach Spotify. Check your network and retry."
        );
    }

    #[test]
    fn hint_unknown_falls_back_to_setup() {
        let err = anyhow!("something odd");
        assert!(auth_error_hint(&err).contains("joshify --setup"));
    }
}
