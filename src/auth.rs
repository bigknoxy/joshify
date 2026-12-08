//! OAuth authentication with Spotify
//!
//! Handles the OAuth flow:
//! 1. Open browser to Spotify OAuth URL
//! 2. User authorizes app
//! 3. Exchange code for tokens
//! 4. Cache tokens in ~/.config/spotify-tui/credentials.json

use crate::keyring_store::{
    get_credentials_from, set_credentials_to, CredentialStore, KeyringStore, SecureCredentials,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// OAuth credentials from Spotify Developer Dashboard
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
}

impl Default for OAuthConfig {
    fn default() -> Self {
        Self {
            client_id: std::env::var("SPOTIFY_CLIENT_ID").unwrap_or_default(),
            client_secret: std::env::var("SPOTIFY_CLIENT_SECRET").unwrap_or_default(),
            redirect_uri: std::env::var("SPOTIFY_REDIRECT_URI")
                .unwrap_or_else(|_| "http://127.0.0.1:8888/callback".to_string()),
        }
    }
}

impl OAuthConfig {
    /// Create config from CLI args (args take precedence over env vars and config file)
    pub fn from_args(args: &crate::CliArgs) -> Self {
        Self {
            client_id: args
                .client_id
                .clone()
                .or_else(|| std::env::var("SPOTIFY_CLIENT_ID").ok())
                .unwrap_or_default(),
            client_secret: args
                .client_secret
                .clone()
                .or_else(|| std::env::var("SPOTIFY_CLIENT_SECRET").ok())
                .unwrap_or_default(),
            redirect_uri: args
                .redirect_uri
                .clone()
                .or_else(|| std::env::var("SPOTIFY_REDIRECT_URI").ok())
                .unwrap_or_else(|| "http://127.0.0.1:8888/callback".to_string()),
        }
    }
}

/// Cached user credentials (tokens)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: u64,
}

impl Credentials {
    /// Load credentials from environment variables
    pub fn from_env() -> Option<Self> {
        let access_token = std::env::var("SPOTIFY_ACCESS_TOKEN").ok()?;
        let refresh_token = std::env::var("SPOTIFY_REFRESH_TOKEN").ok();
        let expires_at = std::env::var("SPOTIFY_TOKEN_EXPIRES_AT")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        Some(Self {
            access_token,
            refresh_token,
            expires_at,
        })
    }
}

impl Credentials {
    pub fn is_expired(&self) -> bool {
        is_expired_now(self.expires_at)
    }
}

/// Seconds before the real expiry at which a token already counts as expired
pub const EXPIRY_SKEW_SECS: u64 = 60;

/// Returns true when `now_secs` plus `EXPIRY_SKEW_SECS` has reached `expires_at`.
///
/// The skew makes tokens refresh slightly early so a request never goes out
/// with a token that expires in flight.
pub fn is_expired_at(expires_at: u64, now_secs: u64) -> bool {
    now_secs.saturating_add(EXPIRY_SKEW_SECS) >= expires_at
}

/// `is_expired_at` against the system clock; an unreadable clock counts as expired
pub fn is_expired_now(expires_at: u64) -> bool {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|dur| is_expired_at(expires_at, dur.as_secs()))
        .unwrap_or(true)
}

pub fn get_config_dir() -> Result<PathBuf> {
    let config_dir = std::env::var("XDG_CONFIG_HOME")
        .map(|dir| PathBuf::from(dir).join("joshify"))
        .or_else(|_| std::env::var("HOME").map(|dir| PathBuf::from(dir).join(".config/joshify")))
        .context("Failed to determine config directory")?;

    Ok(config_dir)
}

/// Create `dir` (and parents); on unix the directory is restricted to 0700.
pub(crate) fn create_private_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Write `contents` to `path`; on unix the file is created 0600 and an
/// existing file is tightened to 0600.
pub(crate) fn write_private(path: &Path, contents: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(contents)?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, contents)?;
    Ok(())
}

/// Load cached credentials from disk, keyring, or environment
pub fn load_credentials() -> Result<Option<Credentials>> {
    // Environment variables have the highest priority
    if let Some(creds) = Credentials::from_env() {
        return Ok(Some(creds));
    }
    load_credentials_from(&KeyringStore, &get_config_dir()?)
}

/// Load credentials from `store`, then from `config_dir/credentials.json`.
///
/// Does not read environment variables; that stays in [`load_credentials`].
pub fn load_credentials_from(
    store: &dyn CredentialStore,
    config_dir: &Path,
) -> Result<Option<Credentials>> {
    // Try the secret store first (more secure)
    if let Ok(Some(creds)) = get_credentials_from(store) {
        return Ok(Some(Credentials {
            access_token: creds.access_token,
            refresh_token: creds.refresh_token,
            expires_at: creds.expires_at,
        }));
    }

    // Then check disk cache
    let creds_path = config_dir.join("credentials.json");

    if !creds_path.exists() {
        return Ok(None);
    }

    let content = std::fs::read_to_string(creds_path).context("Failed to read credentials file")?;
    let creds: Credentials =
        serde_json::from_str(&content).context("Failed to parse credentials JSON")?;
    Ok(Some(creds))
}

/// A store that is never available; forces the file fallback.
struct NoStore;

impl CredentialStore for NoStore {
    fn get(&self) -> Result<Option<String>> {
        Ok(None)
    }

    fn set(&self, _value: &str) -> Result<()> {
        anyhow::bail!("OS keyring unavailable")
    }

    fn delete(&self) -> Result<()> {
        Ok(())
    }
}

/// Where saved credentials ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreKind {
    /// The operating system keyring.
    Keyring,
    /// `credentials.json` in the config directory.
    File,
}

/// Save credentials to disk or OS keyring, reporting which one was used.
pub fn save_credentials(creds: &Credentials) -> Result<StoreKind> {
    let config_dir = get_config_dir()?;
    if crate::keyring_store::is_keyring_available() {
        save_credentials_to(&KeyringStore, &config_dir, creds)
    } else {
        save_credentials_to(&NoStore, &config_dir, creds)
    }
}

/// Save credentials to `store`, falling back to `config_dir/credentials.json`
/// when the store rejects the write. Returns the store that was written.
pub fn save_credentials_to(
    store: &dyn CredentialStore,
    config_dir: &Path,
    creds: &Credentials,
) -> Result<StoreKind> {
    let secure_creds = SecureCredentials {
        access_token: creds.access_token.clone(),
        refresh_token: creds.refresh_token.clone(),
        expires_at: creds.expires_at,
    };
    match set_credentials_to(store, &secure_creds) {
        Ok(()) => return Ok(StoreKind::Keyring),
        Err(e) => {
            eprintln!("Keyring save failed: {}, falling back to file", e);
        }
    }

    // Fall back to disk cache
    create_private_dir(config_dir).context("Failed to create config directory")?;

    let creds_path = config_dir.join("credentials.json");
    let content = serde_json::to_string_pretty(creds).context("Failed to serialize credentials")?;
    write_private(&creds_path, content.as_bytes()).context("Failed to write credentials file")?;

    Ok(StoreKind::File)
}

/// Load OAuth config from disk or environment
pub fn load_oauth_config() -> Result<OAuthConfig> {
    load_oauth_config_from(&get_config_dir()?)
}

/// Load OAuth config from `dir/config.json`, or from the environment when absent.
pub fn load_oauth_config_from(dir: &Path) -> Result<OAuthConfig> {
    let config_path = dir.join("config.json");

    if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)?;
        let config: OAuthConfig = serde_json::from_str(&content)?;
        Ok(config)
    } else {
        // Fall back to environment variables
        Ok(OAuthConfig::default())
    }
}

/// Save OAuth config to disk
pub fn save_oauth_config(config: &OAuthConfig) -> Result<()> {
    save_oauth_config_to(&get_config_dir()?, config)
}

/// Save OAuth config to `dir/config.json`.
pub fn save_oauth_config_to(dir: &Path, config: &OAuthConfig) -> Result<()> {
    create_private_dir(dir)?;

    let config_path = dir.join("config.json");
    let content = serde_json::to_string_pretty(config)?;
    write_private(&config_path, content.as_bytes())?;

    Ok(())
}

/// OAuth scopes requested for both the authorize URL and the token exchange
pub const SCOPES: &[&str] = &[
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "streaming",
    "playlist-read-private",
    "playlist-modify-private",
    "playlist-modify-public",
    "user-follow-modify",
    "user-follow-read",
    "user-library-modify",
    "user-library-read",
    "user-read-email",
    "user-read-private",
    "user-top-read",
    "user-read-recently-played",
];

/// `SCOPES` as the set type rspotify expects
pub fn scopes_set() -> std::collections::HashSet<String> {
    SCOPES.iter().map(|s| s.to_string()).collect()
}

/// Generate a random anti-CSRF `state` value: 32 ASCII alphanumeric characters
pub fn generate_state() -> String {
    use rand::distributions::Alphanumeric;
    use rand::Rng;

    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

/// True only when the callback echoed back exactly the `state` we sent
pub fn state_matches(expected: &str, got: Option<&str>) -> bool {
    match got {
        None => false,
        Some(got_value) => expected == got_value,
    }
}

/// Build Spotify OAuth URL carrying the given anti-CSRF `state`
pub fn get_oauth_url_with_state(config: &OAuthConfig, state: &str) -> Result<String> {
    let scopes = SCOPES.join(" ");

    let mut url = url::Url::parse("https://accounts.spotify.com/authorize")?;
    url.query_pairs_mut()
        .append_pair("client_id", &config.client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &config.redirect_uri)
        .append_pair("scope", &scopes)
        .append_pair("state", state);

    Ok(url.to_string())
}

/// Open the OAuth URL in the default browser
pub fn open_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .context("Failed to open browser. Please install xdg-utils.")?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .context("Failed to open browser")?;
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .arg("/c")
            .arg("start")
            .arg(url)
            .spawn()
            .context("Failed to open browser")?;
    }

    println!("Opening browser for authentication...");
    println!("If the browser didn't open, visit: {}", url);

    Ok(())
}

/// Convert an rspotify token into the credentials we persist
fn credentials_from_token(token: &rspotify::Token) -> Credentials {
    Credentials {
        access_token: token.access_token.clone(),
        refresh_token: token.refresh_token.clone(),
        expires_at: token
            .expires_at
            .as_ref()
            .map(|dt| dt.timestamp().max(0) as u64)
            .unwrap_or(0),
    }
}

/// Exchange a stored refresh token for fresh credentials.
///
/// Does not persist anything: the caller decides whether to save the result.
/// Returns an error without touching the network when there is no refresh token.
pub async fn refresh_credentials(config: &OAuthConfig, creds: &Credentials) -> Result<Credentials> {
    use rspotify::{
        clients::BaseClient, AuthCodeSpotify, Credentials as RspotifyCredentials, OAuth,
    };

    let refresh_token = creds
        .refresh_token
        .clone()
        .context("No refresh token stored; authorization required")?;

    let oauth = AuthCodeSpotify::new(
        RspotifyCredentials::new(&config.client_id, &config.client_secret),
        OAuth {
            redirect_uri: config.redirect_uri.clone(),
            scopes: scopes_set(),
            ..Default::default()
        },
    );

    // Seed an already-expired token so the refresh grant is used
    *oauth.token.lock().await.expect("token lock") = Some(rspotify::Token {
        access_token: creds.access_token.clone(),
        refresh_token: Some(refresh_token.clone()),
        expires_at: Some(chrono::Utc::now() - chrono::Duration::seconds(1)),
        ..Default::default()
    });

    let fresh = oauth
        .refetch_token()
        .await
        .context("Failed to refresh access token")?
        .context("Spotify returned no token on refresh")?;

    let mut refreshed = credentials_from_token(&fresh);
    // Spotify may omit a new refresh token; keep the one we have
    if refreshed.refresh_token.is_none() {
        refreshed.refresh_token = Some(refresh_token);
    }
    Ok(refreshed)
}

/// Exchange authorization code for access token
pub async fn exchange_code_for_token(
    config: &OAuthConfig,
    code: &str,
) -> Result<Option<StoreKind>> {
    use rspotify::{
        clients::OAuthClient, AuthCodeSpotify, Credentials as RspotifyCredentials, OAuth,
    };

    let creds = RspotifyCredentials::new(&config.client_id, &config.client_secret);

    let oauth_config = OAuth {
        redirect_uri: config.redirect_uri.clone(),
        scopes: scopes_set(),
        ..Default::default()
    };

    let oauth = AuthCodeSpotify::new(creds, oauth_config);

    // Exchange the code for a token
    oauth
        .request_token(code)
        .await
        .context("Failed to exchange authorization code for token")?;

    // Get the token from the oauth client
    if let Ok(token_guard) = oauth.token.lock().await {
        if let Some(ref token) = *token_guard {
            let credentials = credentials_from_token(token);
            return Ok(Some(save_credentials(&credentials)?));
        }
    }

    Ok(None)
}

/// Outcome of parsing the OAuth redirect query string
#[derive(Debug, PartialEq, Eq)]
pub enum CallbackResult {
    Code { code: String, state: Option<String> },
    Denied(String),
    Missing,
}

/// Parse the callback query: `error` wins over `code`; values are percent-decoded
pub fn parse_callback_query(query: &str) -> CallbackResult {
    let mut code = None;
    let mut state = None;
    let mut error = None;

    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "code" => code = Some(value.to_string()),
            "state" => state = Some(value.to_string()),
            "error" => error = Some(value.to_string()),
            _ => (),
        }
    }

    if let Some(err) = error {
        return CallbackResult::Denied(err);
    }

    match code {
        Some(c) => CallbackResult::Code { code: c, state },
        None => CallbackResult::Missing,
    }
}

/// Extract `(port, path)` from the configured redirect URI
pub fn parse_redirect(redirect_uri: &str) -> Result<(u16, String)> {
    let url = url::Url::parse(redirect_uri).context("not a url")?;
    let port = match url.port() {
        Some(p) => p,
        None if url.scheme() == "http" => 8888,
        None => return Err(anyhow::anyhow!("missing port for scheme {}", url.scheme())),
    };
    Ok((port, url.path().to_string()))
}

/// How long to wait for the user to finish authorizing in the browser
const CALLBACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// Page served to the browser after a successful authorization
fn success_page() -> &'static str {
    "<html><body><h1>Joshify is authorized</h1><p>You can close this window and return to the terminal.</p></body></html>"
}

/// Page served to the browser when the user denied access
fn denied_page() -> &'static str {
    "<html><body><h1>Authorization was denied</h1><p>Authorization was denied. You can close this window and run joshify --setup again.</p></body></html>"
}

/// Wait for the callback server to report a code, a denial, or the timeout
async fn wait_for_code(
    rx: &mut tokio::sync::mpsc::Receiver<std::result::Result<String, String>>,
    timeout: std::time::Duration,
) -> Result<String> {
    match tokio::time::timeout(timeout, rx.recv()).await {
        Err(_) => Err(anyhow::anyhow!(
            "Timed out waiting for Spotify authorization. Re-run `joshify --setup`."
        )),
        Ok(None) => Err(anyhow::anyhow!(
            "Authorization channel closed before a code arrived"
        )),
        Ok(Some(Err(e))) => Err(anyhow::anyhow!("Spotify authorization failed: {e}")),
        Ok(Some(Ok(code))) => Ok(code),
    }
}

/// Run a local HTTP server to receive the OAuth callback
pub async fn run_oauth_callback_server(
    config: &OAuthConfig,
    expected_state: &str,
) -> Result<String> {
    use bytes::Bytes;
    use http_body_util::Full;
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper::{Request, Response, StatusCode};
    use std::net::SocketAddr;
    use tokio::sync::mpsc;

    let (port, callback_path) = parse_redirect(&config.redirect_uri)?;
    let expected_state = expected_state.to_string();

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await.context(format!(
        "Failed to bind to port {}. Make sure the redirect URI port is available.",
        port
    ))?;

    println!("Listening on http://{}", addr);
    println!("Waiting for Spotify callback...");

    let (tx, mut rx) = mpsc::channel::<std::result::Result<String, String>>(1);

    // Spawn the server
    let handle = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let stream = hyper_util::rt::TokioIo::new(stream);
            let tx = tx.clone();
            let callback_path = callback_path.clone();
            let expected_state = expected_state.clone();

            let service = service_fn(move |req: Request<hyper::body::Incoming>| {
                let uri = req.uri().clone();
                let tx = tx.clone();
                let callback_path = callback_path.clone();
                let expected_state = expected_state.clone();
                async move {
                    if uri.path() == callback_path {
                        let html = |status: StatusCode, page: &'static str| {
                            Response::builder()
                                .status(status)
                                .header("Content-Type", "text/html")
                                .body(Full::new(Bytes::from(page)))
                                .expect("static response builder should never fail")
                        };
                        match parse_callback_query(uri.query().unwrap_or("")) {
                            CallbackResult::Code { state, .. }
                                if !state_matches(&expected_state, state.as_deref()) =>
                            {
                                return Ok(html(StatusCode::BAD_REQUEST, "State mismatch"));
                            }
                            CallbackResult::Code { code, .. } => {
                                let _ = tx.send(Ok(code)).await;
                                return Ok::<_, hyper::Error>(html(StatusCode::OK, success_page()));
                            }
                            CallbackResult::Denied(reason) => {
                                let _ = tx.send(Err(reason)).await;
                                return Ok(html(StatusCode::OK, denied_page()));
                            }
                            CallbackResult::Missing => {}
                        }
                    }

                    // Default 404
                    let body = Full::new(Bytes::from("Not found"));
                    let resp = Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(body)
                        .expect("static response builder should never fail");
                    Ok::<_, hyper::Error>(resp)
                }
            });

            if let Err(e) = http1::Builder::new()
                .serve_connection(stream, service)
                .await
            {
                eprintln!("Error serving connection: {:?}", e);
            }
        }
    });

    // Wait for the code, a denial, or the timeout
    let result = wait_for_code(&mut rx, CALLBACK_TIMEOUT).await;

    // Give the server a moment to finish sending the response
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;

    // Abort the server task
    handle.abort();

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyring_store::MemoryStore;

    /// A store whose writes always fail.
    struct FailingStore;

    impl CredentialStore for FailingStore {
        fn get(&self) -> Result<Option<String>> {
            Ok(None)
        }

        fn set(&self, _value: &str) -> Result<()> {
            anyhow::bail!("store rejected write")
        }

        fn delete(&self) -> Result<()> {
            Ok(())
        }
    }

    fn sample() -> Credentials {
        Credentials {
            access_token: "access".to_string(),
            refresh_token: Some("refresh".to_string()),
            expires_at: 42,
        }
    }

    #[test]
    fn save_then_load_via_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryStore::default();
        save_credentials_to(&store, dir.path(), &sample()).unwrap();
        let loaded = load_credentials_from(&store, dir.path()).unwrap().unwrap();
        assert_eq!(loaded.access_token, "access");
        assert!(!dir.path().join("credentials.json").exists());
    }

    #[test]
    fn save_falls_back_to_file_when_store_errors() {
        let dir = tempfile::tempdir().unwrap();
        save_credentials_to(&FailingStore, dir.path(), &sample()).unwrap();
        assert!(dir.path().join("credentials.json").exists());
        let loaded = load_credentials_from(&FailingStore, dir.path())
            .unwrap()
            .unwrap();
        assert_eq!(loaded.access_token, "access");
        assert_eq!(loaded.refresh_token.as_deref(), Some("refresh"));
    }

    #[test]
    fn corrupt_store_falls_through_to_file() {
        let dir = tempfile::tempdir().unwrap();
        save_credentials_to(&FailingStore, dir.path(), &sample()).unwrap();
        let store = MemoryStore::default();
        store.set("{not json").unwrap();
        let loaded = load_credentials_from(&store, dir.path()).unwrap().unwrap();
        assert_eq!(loaded.access_token, "access");
    }

    #[test]
    fn load_returns_none_when_nothing_saved() {
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryStore::default();
        assert!(load_credentials_from(&store, dir.path()).unwrap().is_none());
    }

    #[test]
    fn oauth_config_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let config = OAuthConfig {
            client_id: "id".to_string(),
            client_secret: "secret".to_string(),
            redirect_uri: "http://127.0.0.1:1/cb".to_string(),
        };
        save_oauth_config_to(dir.path(), &config).unwrap();
        let loaded = load_oauth_config_from(dir.path()).unwrap();
        assert_eq!(loaded.client_id, "id");
        assert_eq!(loaded.client_secret, "secret");
        assert_eq!(loaded.redirect_uri, config.redirect_uri);
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn saved_credentials_file_is_0600() {
        let dir = tempfile::tempdir().unwrap();
        save_credentials_to(&FailingStore, dir.path(), &sample()).unwrap();
        assert_eq!(mode(&dir.path().join("credentials.json")), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn config_dir_is_0700() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("joshify");
        save_credentials_to(&FailingStore, &nested, &sample()).unwrap();
        assert_eq!(mode(&nested), 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn oauth_config_file_is_0600() {
        let dir = tempfile::tempdir().unwrap();
        let config = OAuthConfig {
            client_id: "id".to_string(),
            client_secret: "secret".to_string(),
            redirect_uri: "http://127.0.0.1:1/cb".to_string(),
        };
        save_oauth_config_to(dir.path(), &config).unwrap();
        assert_eq!(mode(&dir.path().join("config.json")), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn existing_world_readable_file_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.json");
        std::fs::write(&path, "{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        save_credentials_to(&FailingStore, dir.path(), &sample()).unwrap();
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn parse_callback_query_decodes_code() {
        assert_eq!(
            parse_callback_query("code=a%2Bb&state=s"),
            CallbackResult::Code {
                code: "a+b".into(),
                state: Some("s".into())
            }
        );
    }

    #[test]
    fn parse_callback_query_denied() {
        assert_eq!(
            parse_callback_query("error=access_denied"),
            CallbackResult::Denied("access_denied".into())
        );
    }

    #[test]
    fn parse_callback_query_error_wins_over_code() {
        assert!(matches!(
            parse_callback_query("code=x&error=access_denied"),
            CallbackResult::Denied(_)
        ));
    }

    #[test]
    fn parse_callback_query_missing() {
        assert_eq!(parse_callback_query(""), CallbackResult::Missing);
    }

    #[test]
    fn parse_redirect_cases() {
        let ok = |u: &str| parse_redirect(u).unwrap();
        assert_eq!(
            ok("http://localhost:8888/callback"),
            (8888, "/callback".to_string())
        );
        assert_eq!(
            ok("http://127.0.0.1/callback"),
            (8888, "/callback".to_string())
        );
        assert_eq!(ok("http://[::1]:9000/cb"), (9000, "/cb".to_string()));
        assert_eq!(
            ok("http://localhost:8888/custom"),
            (8888, "/custom".to_string())
        );
        assert!(parse_redirect("not a url").is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn wait_for_code_times_out() {
        let (_tx, mut rx) = tokio::sync::mpsc::channel::<std::result::Result<String, String>>(1);
        let err = wait_for_code(&mut rx, std::time::Duration::from_secs(300))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Timed out"));
    }

    #[tokio::test]
    async fn wait_for_code_denied_is_err() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        tx.send(Err("access_denied".to_string())).await.unwrap();
        let err = wait_for_code(&mut rx, std::time::Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("access_denied"));
    }

    #[tokio::test]
    async fn wait_for_code_ok() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        tx.send(Ok("abc".to_string())).await.unwrap();
        let code = wait_for_code(&mut rx, std::time::Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(code, "abc");
    }

    #[test]
    fn deny_page_mentions_setup() {
        assert!(denied_page().contains("joshify --setup"));
        assert!(success_page().contains("Joshify is authorized"));
    }

    #[test]
    fn generate_state_is_32_alnum_and_unique() {
        let (a, b) = (generate_state(), generate_state());
        assert_ne!(a, b);
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn oauth_url_contains_state() {
        let cfg = OAuthConfig {
            client_id: "id".into(),
            client_secret: "secret".into(),
            redirect_uri: "http://127.0.0.1:8888/callback".into(),
        };
        let url = url::Url::parse(&get_oauth_url_with_state(&cfg, "abc").unwrap()).unwrap();
        assert!(url.query_pairs().any(|(k, v)| k == "state" && v == "abc"));
    }

    #[test]
    fn state_matches_rejects_none_and_wrong() {
        assert!(!state_matches("abc", None));
        assert!(!state_matches("abc", Some("x")));
        assert!(state_matches("abc", Some("abc")));
    }

    #[test]
    fn scopes_in_authorize_url_match_const() {
        let url = url::Url::parse(&get_oauth_url_with_state(&OAuthConfig::default(), "s").unwrap())
            .unwrap();
        let scope = url
            .query_pairs()
            .find(|(k, _)| k == "scope")
            .map(|(_, v)| v.into_owned())
            .unwrap();
        let got: std::collections::HashSet<&str> = scope.split(' ').collect();
        let want: std::collections::HashSet<&str> = SCOPES.iter().copied().collect();
        assert_eq!(got, want);
    }

    #[test]
    fn scopes_has_no_duplicates() {
        let set: std::collections::HashSet<&&str> = SCOPES.iter().collect();
        assert_eq!(set.len(), SCOPES.len());
    }

    #[test]
    fn is_expired_at_applies_skew() {
        assert!(is_expired_at(1030, 1000));
        assert!(!is_expired_at(1061, 1000));
        assert!(is_expired_at(1060, 1000));
    }

    #[test]
    fn is_expired_at_zero_expiry_is_expired() {
        assert!(is_expired_at(0, 1000));
    }

    #[test]
    fn credentials_expiring_in_30s_are_expired() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let creds = Credentials {
            access_token: "a".into(),
            refresh_token: None,
            expires_at: now + 30,
        };
        assert!(creds.is_expired());
    }

    #[test]
    fn credentials_from_token_maps_fields() {
        use chrono::TimeZone;
        let token = rspotify::Token {
            access_token: "a".into(),
            refresh_token: Some("r".into()),
            expires_at: Some(chrono::Utc.timestamp_opt(2_000_000_000, 0).unwrap()),
            ..Default::default()
        };
        let creds = credentials_from_token(&token);
        assert_eq!(creds.access_token, "a");
        assert_eq!(creds.refresh_token.as_deref(), Some("r"));
        assert_eq!(creds.expires_at, 2_000_000_000);
    }

    #[test]
    fn credentials_from_token_without_expiry_is_zero() {
        let token = rspotify::Token {
            expires_at: None,
            ..Default::default()
        };
        assert_eq!(credentials_from_token(&token).expires_at, 0);
    }

    #[tokio::test]
    async fn refresh_without_refresh_token_is_err() {
        let creds = Credentials {
            access_token: "a".into(),
            refresh_token: None,
            expires_at: 0,
        };
        assert!(refresh_credentials(&OAuthConfig::default(), &creds)
            .await
            .is_err());
    }
}
