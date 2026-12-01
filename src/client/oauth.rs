//! Interactive OAuth sign-in against Microsoft Entra ID.
//!
//! [`OAuthCredential`] signs the user in through their browser (authorization
//! code flow with PKCE and a loopback redirect), falls back to the device code
//! flow for headless sessions, caches the tokens on disk and refreshes them.
//! It is used for both Azure Resource Manager and Microsoft Graph, so the TUI
//! does not depend on which account the `az` CLI happens to be logged in as.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use azure_core::credentials::{AccessToken, Secret, TokenCredential, TokenRequestOptions};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tracing::{debug, info, warn};

use super::accounts::token_path;
use super::auth::{decode_jwt_claims, JwtClaims};
use super::error::PimError;

/// Azure CLI's public client ID. First-party Microsoft app that is allowed to
/// request Azure Resource Manager tokens with a localhost redirect.
pub const AZURE_CLI_CLIENT_ID: &str = "04b07795-8ddb-461a-bbee-02f9e1bf7b46";

pub const ARM_SCOPES: &str =
    "https://management.azure.com/user_impersonation offline_access openid profile";

pub const GRAPH_SCOPES: &str = "https://graph.microsoft.com/PrivilegedAccess.ReadWrite.AzureADGroup https://graph.microsoft.com/PrivilegedEligibilitySchedule.Read.AzureADGroup https://graph.microsoft.com/GroupMember.Read.All offline_access";

/// How long to wait for the user to finish signing in in the browser.
const BROWSER_TIMEOUT_SECS: u64 = 300;

/// User agent that identifies the real OS so Conditional Access policies that
/// block "unknown" device platforms can classify the request. It reports the
/// platform this binary is actually running on.
#[cfg(target_os = "macos")]
const USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) azure-pim-tui";
#[cfg(target_os = "windows")]
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) azure-pim-tui";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) azure-pim-tui";

/// Receives user-facing progress messages (browser prompt, device code).
pub type StatusFn = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Debug, Deserialize)]
struct DeviceCodeResponse {
    device_code: String,
    expires_in: u64,
    interval: u64,
    message: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

#[derive(Debug, Deserialize)]
struct TokenErrorResponse {
    error: String,
    error_description: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: u64, // unix timestamp
    /// Authority (tenant) the token was issued through. A cache written for a
    /// different tenant or by an older version is discarded.
    #[serde(default)]
    authority: String,
}

/// How an [`OAuthCredential`] signs in and which account it must end up with.
pub struct OAuthOptions {
    /// Tenant ID, domain, or `organizations` when the tenant is not known yet.
    pub authority: String,
    pub client_id: String,
    pub scopes: &'static str,
    /// Token kind (`arm`, `graph`); names the per-account cache file.
    pub kind: &'static str,
    /// Object ID of a saved account whose cached tokens should be used.
    pub account: Option<String>,
    /// Pre-fills the account in the browser sign-in.
    pub login_hint: Option<String>,
    /// Object ID the signed-in account must have. A token for any other
    /// account is rejected, so ARM and Graph always act as the same user.
    pub expected_oid: Option<String>,
    /// Show the account picker instead of reusing the browser's session.
    pub select_account: bool,
    pub status: Option<StatusFn>,
}

#[derive(Default)]
struct AccountHint {
    login_hint: Option<String>,
    expected_oid: Option<String>,
}

/// PKCE verifier/challenge plus CSRF state for one authorization request.
struct Pkce {
    verifier: String,
    challenge: String,
    state: String,
}

impl Pkce {
    fn new() -> Self {
        let verifier = random_b64(32);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Self {
            verifier,
            challenge,
            state: random_b64(16),
        }
    }
}

const SIGNED_IN_PAGE: &str = "<html><body style=\"font-family:sans-serif\"><h3>Signed in.</h3>\
     <p>You can close this tab and return to the terminal.</p></body></html>";

pub struct OAuthCredential {
    client: reqwest::Client,
    opts: OAuthOptions,
    hint: std::sync::Mutex<AccountHint>,
    cached: Mutex<Option<CachedToken>>,
}

impl std::fmt::Debug for OAuthCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthCredential")
            .field("authority", &self.opts.authority)
            .field("client_id", &self.opts.client_id)
            .field("kind", &self.opts.kind)
            .finish_non_exhaustive()
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn random_b64(num_bytes: usize) -> String {
    let buf: Vec<u8> = (0..num_bytes).map(|_| rand::random::<u8>()).collect();
    URL_SAFE_NO_PAD.encode(buf)
}

/// Best-effort attempt to open the default browser. Returns true on success.
fn open_browser(url: &str) -> bool {
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    let result = Command::new("open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(target_os = "windows")]
    let result = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let result = Command::new("xdg-open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    result.map(|s| s.success()).unwrap_or(false)
}

async fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Sends the browser on to `location` in the same tab.
async fn redirect(stream: &mut TcpStream, location: &str) {
    let resp = format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

fn error_page(message: &str) -> String {
    let escaped = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<html><body style=\"font-family:sans-serif\"><h3>Sign-in failed.</h3>\
         <p>{escaped}</p><p>Return to the terminal to try again.</p></body></html>"
    )
}

/// Waits for the redirect back to localhost carrying `?code=` or `?error=`.
/// The connection is returned unanswered so the caller decides whether to
/// show a page or redirect to the next sign-in.
async fn wait_for_callback(listener: &TcpListener) -> Result<(TcpStream, HashMap<String, String>)> {
    loop {
        let (mut stream, _) =
            tokio::time::timeout(Duration::from_secs(BROWSER_TIMEOUT_SECS), listener.accept())
                .await
                .map_err(|_| PimError::Auth("Browser sign-in timed out".to_string()))??;

        let mut buf = vec![0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let path = req
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_string();

        let params = Url::parse(&format!("http://localhost{path}"))
            .map(|u| u.query_pairs().into_owned().collect::<HashMap<_, _>>())
            .unwrap_or_default();

        if params.contains_key("code") || params.contains_key("error") {
            return Ok((stream, params));
        }

        // Stray request (favicon etc.), ignore and keep waiting.
        respond(&mut stream, "404 Not Found", "").await;
    }
}

impl OAuthCredential {
    pub fn new(opts: OAuthOptions) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .expect("failed to build HTTP client");
        let cached = match (&opts.account, opts.select_account) {
            (Some(oid), false) => Self::load_cached_token(oid, opts.kind, &opts.authority),
            _ => None,
        };
        let hint = AccountHint {
            login_hint: opts.login_hint.clone(),
            expected_oid: opts.expected_oid.clone(),
        };
        Self {
            client,
            opts,
            hint: std::sync::Mutex::new(hint),
            cached: Mutex::new(cached),
        }
    }

    /// Ties this credential to an account after it is known: later sign-ins
    /// pre-fill it and tokens for any other account are rejected.
    pub fn expect_account(&self, oid: &str, login_hint: Option<String>) {
        let mut hint = self.hint.lock().unwrap();
        hint.expected_oid = Some(oid.to_string());
        if login_hint.is_some() {
            hint.login_hint = login_hint;
        }
    }

    fn login_hint(&self) -> Option<String> {
        self.hint.lock().unwrap().login_hint.clone()
    }

    fn load_cached_token(oid: &str, kind: &str, authority: &str) -> Option<CachedToken> {
        let path = token_path(oid, kind);
        let content = std::fs::read_to_string(&path).ok()?;
        let token: CachedToken = serde_json::from_str(&content).ok()?;
        if !token.authority.eq_ignore_ascii_case(authority) {
            debug!("Ignoring token cache {} for another tenant", path.display());
            return None;
        }
        debug!("Loaded cached token from {}", path.display());
        Some(token)
    }

    /// Writes the token to the cache file of the account it was issued to.
    fn save_cached_token(&self, token: &CachedToken) {
        let Some(oid) = decode_jwt_claims(&token.access_token)
            .ok()
            .and_then(|c| c.oid)
        else {
            warn!("Token has no oid claim, not caching it");
            return;
        };
        let path = token_path(&oid, self.opts.kind);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(content) = serde_json::to_string_pretty(token) {
            // The file holds access and refresh tokens, so keep it private.
            #[cfg(unix)]
            {
                use std::io::Write;
                use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&path)
                {
                    // `mode` only applies to new files; tighten existing ones too.
                    let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
                    let _ = f.write_all(content.as_bytes());
                }
            }
            #[cfg(not(unix))]
            {
                let _ = std::fs::write(&path, content);
            }
            debug!("Saved token cache to {}", path.display());
        }
    }

    fn send_status(&self, msg: String) {
        if let Some(status) = &self.opts.status {
            status(msg);
        }
    }

    fn endpoint(&self, path: &str) -> String {
        format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/{path}",
            self.opts.authority
        )
    }

    /// Fails when the token belongs to another account than the one required.
    fn check_account(&self, access_token: &str) -> Result<()> {
        let Some(expected) = self.hint.lock().unwrap().expected_oid.clone() else {
            return Ok(());
        };
        let claims = decode_jwt_claims(access_token)?;
        if claims.oid.as_deref() == Some(expected.as_str()) {
            return Ok(());
        }
        Err(PimError::Auth(format!(
            "signed in as {} but the TUI is using another account. Sign in with the same \
             account, or press S to switch accounts",
            display_name(&claims)
        ))
        .into())
    }

    /// Stores a freshly obtained token and returns what callers need.
    fn store(&self, cached: &mut Option<CachedToken>, token: CachedToken) -> CachedTokenView {
        self.save_cached_token(&token);
        let view = CachedTokenView::from(&token);
        *cached = Some(token);
        view
    }

    /// A valid token from the cache or a refresh, without any user prompt.
    /// `None` means an interactive sign-in is needed.
    async fn silent(&self, cached: &mut Option<CachedToken>) -> Option<CachedTokenView> {
        if let Some(token) = cached.as_ref() {
            if self.check_account(&token.access_token).is_err() {
                debug!("Cached token belongs to another account, discarding");
                *cached = None;
            }
        }
        let token = cached.as_ref()?;

        // Token still valid (with 5 min buffer)
        if now_secs() + 300 < token.expires_at {
            return Some(CachedTokenView::from(token));
        }

        let refresh_token = token.refresh_token.clone()?;
        debug!("Attempting token refresh");
        match self.refresh_token(&refresh_token).await {
            Ok(new_token) if self.check_account(&new_token.access_token).is_ok() => {
                Some(self.store(cached, new_token))
            }
            Ok(_) => {
                warn!("Refreshed token is for another account, signing in again");
                None
            }
            Err(e) => {
                warn!("Token refresh failed: {e}, signing in again");
                None
            }
        }
    }

    /// Token from the cache or a refresh; `None` when a sign-in is needed.
    pub async fn silent_token(&self) -> Option<CachedTokenView> {
        let mut cached = self.cached.lock().await;
        self.silent(&mut cached).await
    }

    /// Returns a valid access token, signing in interactively when needed.
    pub async fn token(&self) -> Result<CachedTokenView> {
        let mut cached = self.cached.lock().await;
        if let Some(view) = self.silent(&mut cached).await {
            return Ok(view);
        }
        let (token, _) = self.interactive(None).await?;
        Ok(self.store(&mut cached, token))
    }

    /// Interactive sign-in that also signs `next` in, in the same browser tab,
    /// so the user sees one sign-in instead of two. `next` is only signed in
    /// on a best-effort basis; it falls back to its own sign-in later.
    pub async fn sign_in_with(&self, next: &OAuthCredential) -> Result<CachedTokenView> {
        let mut cached = self.cached.lock().await;
        let (token, next_token) = self.interactive(Some(next)).await?;
        if let Some(next_token) = next_token {
            let mut next_cached = next.cached.lock().await;
            next.store(&mut next_cached, next_token);
        }
        Ok(self.store(&mut cached, token))
    }

    /// Browser sign-in with a device code fallback (headless/SSH sessions).
    /// Set PIM_AUTH=device to force the device code flow.
    async fn interactive(
        &self,
        next: Option<&OAuthCredential>,
    ) -> Result<(CachedToken, Option<CachedToken>)> {
        let force_device = std::env::var("PIM_AUTH")
            .map(|v| v.eq_ignore_ascii_case("device"))
            .unwrap_or(false);

        let (token, next_token) = if force_device {
            (self.device_code_flow().await?, None)
        } else {
            match self.browser_flow(next).await {
                Ok(t) => t,
                Err(e) => {
                    warn!("Browser sign-in failed: {e:#}. Falling back to device code flow");
                    (self.device_code_flow().await?, None)
                }
            }
        };
        self.check_account(&token.access_token)?;
        Ok((token, next_token))
    }

    /// Access token string only, for callers that don't need the expiry.
    pub async fn get_token(&self) -> Result<String> {
        Ok(self.token().await?.access_token)
    }

    /// Turn a token endpoint response into a CachedToken.
    async fn parse_token_response(
        &self,
        resp: reqwest::Response,
        what: &str,
        prior_refresh: Option<&str>,
    ) -> Result<CachedToken> {
        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(PimError::Auth(format!("{what} failed: {body}")).into());
        }
        let token_resp: TokenResponse = resp
            .json()
            .await
            .context("Failed to parse token response")?;
        Ok(self.cached_token(token_resp, prior_refresh))
    }

    fn cached_token(&self, resp: TokenResponse, prior_refresh: Option<&str>) -> CachedToken {
        CachedToken {
            access_token: resp.access_token,
            refresh_token: resp
                .refresh_token
                .or_else(|| prior_refresh.map(|s| s.to_string())),
            expires_at: now_secs() + resp.expires_in,
            authority: self.opts.authority.clone(),
        }
    }

    async fn refresh_token(&self, refresh_token: &str) -> Result<CachedToken> {
        let resp = self
            .client
            .post(self.endpoint("token"))
            .form(&[
                ("client_id", self.opts.client_id.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
                ("scope", self.opts.scopes),
            ])
            .send()
            .await
            .context("Failed to refresh token")?;

        self.parse_token_response(resp, "Token refresh", Some(refresh_token))
            .await
    }

    fn authorize_url(&self, redirect_uri: &str, pkce: &Pkce, select_account: bool) -> Result<Url> {
        let login_hint = self.login_hint();
        let mut params = vec![
            ("client_id", self.opts.client_id.as_str()),
            ("response_type", "code"),
            ("redirect_uri", redirect_uri),
            ("response_mode", "query"),
            ("scope", self.opts.scopes),
            ("code_challenge", pkce.challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", pkce.state.as_str()),
        ];
        if select_account {
            params.push(("prompt", "select_account"));
        } else if let Some(hint) = &login_hint {
            params.push(("login_hint", hint.as_str()));
        }
        Url::parse_with_params(&self.endpoint("authorize"), &params)
            .context("Failed to build authorization URL")
    }

    /// Validates the callback parameters and exchanges the code for tokens.
    async fn redeem_callback(
        &self,
        params: &HashMap<String, String>,
        pkce: &Pkce,
        redirect_uri: &str,
    ) -> Result<CachedToken> {
        if let Some(err) = params.get("error") {
            let desc = params.get("error_description").cloned().unwrap_or_default();
            return Err(PimError::Auth(format!("Browser sign-in failed: {err} - {desc}")).into());
        }
        if params.get("state").map(String::as_str) != Some(pkce.state.as_str()) {
            return Err(PimError::Auth("Sign-in state mismatch, aborting".to_string()).into());
        }
        let code = params
            .get("code")
            .ok_or_else(|| PimError::Auth("No authorization code returned".to_string()))?;

        let resp = self
            .client
            .post(self.endpoint("token"))
            .form(&[
                ("client_id", self.opts.client_id.as_str()),
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", redirect_uri),
                ("code_verifier", pkce.verifier.as_str()),
                ("scope", self.opts.scopes),
            ])
            .send()
            .await
            .context("Failed to exchange authorization code")?;

        self.parse_token_response(resp, "Authorization code exchange", None)
            .await
    }

    /// Interactive sign-in: authorization code flow with PKCE and a loopback
    /// redirect, in the user's normal browser so the platform is detected the
    /// same way as for Connect-MgGraph. With `next`, the tab is redirected
    /// straight on to `next`'s sign-in for the same account, which the
    /// browser's session completes without asking again.
    async fn browser_flow(
        &self,
        next: Option<&OAuthCredential>,
    ) -> Result<(CachedToken, Option<CachedToken>)> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("Failed to start local callback listener")?;
        let port = listener.local_addr()?.port();
        let redirect_uri = format!("http://localhost:{port}");

        let pkce = Pkce::new();
        let auth_url = self.authorize_url(&redirect_uri, &pkce, self.opts.select_account)?;

        info!("Starting browser sign-in ({})", self.opts.kind);
        if open_browser(auth_url.as_str()) {
            self.send_status("Complete the sign-in in your browser...".to_string());
        } else {
            self.send_status(format!(
                "Open this URL in your browser to sign in:\n{auth_url}"
            ));
        }

        let (mut stream, params) = wait_for_callback(&listener).await?;
        let token = match self.redeem_callback(&params, &pkce, &redirect_uri).await {
            Ok(t) => t,
            Err(e) => {
                respond(&mut stream, "200 OK", &error_page(&e.to_string())).await;
                return Err(e);
            }
        };

        let Some(next) = next else {
            respond(&mut stream, "200 OK", SIGNED_IN_PAGE).await;
            self.send_status("Signed in".to_string());
            return Ok((token, None));
        };

        // Continue with `next` for the account that just signed in.
        let claims = decode_jwt_claims(&token.access_token)?;
        if let Some(oid) = &claims.oid {
            next.expect_account(oid, Some(display_name(&claims)));
        }
        let next_pkce = Pkce::new();
        let next_url = next.authorize_url(&redirect_uri, &next_pkce, false)?;
        redirect(&mut stream, next_url.as_str()).await;
        self.send_status("Finishing sign-in in your browser...".to_string());

        let next_token = async {
            let (mut stream, params) = wait_for_callback(&listener).await?;
            let result = match next
                .redeem_callback(&params, &next_pkce, &redirect_uri)
                .await
            {
                Ok(t) => next.check_account(&t.access_token).map(|_| t),
                Err(e) => Err(e),
            };
            match &result {
                Ok(_) => respond(&mut stream, "200 OK", SIGNED_IN_PAGE).await,
                Err(e) => respond(&mut stream, "200 OK", &error_page(&e.to_string())).await,
            }
            result
        }
        .await;

        self.send_status("Signed in".to_string());
        match next_token {
            Ok(t) => Ok((token, Some(t))),
            Err(e) => {
                warn!("Chained {} sign-in failed: {e:#}", next.opts.kind);
                Ok((token, None))
            }
        }
    }

    async fn device_code_flow(&self) -> Result<CachedToken> {
        info!("Starting device code flow ({})", self.opts.kind);

        let resp = self
            .client
            .post(self.endpoint("devicecode"))
            .form(&[
                ("client_id", self.opts.client_id.as_str()),
                ("scope", self.opts.scopes),
            ])
            .send()
            .await
            .context("Failed to initiate device code flow")?;

        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(PimError::Auth(format!("Device code request failed: {body}")).into());
        }

        let dc_resp: DeviceCodeResponse = resp
            .json()
            .await
            .context("Failed to parse device code response")?;

        // Notify the TUI to display the code
        self.send_status(dc_resp.message.clone());
        info!("{}", dc_resp.message);

        let token_url = self.endpoint("token");
        let interval = Duration::from_secs(dc_resp.interval.max(5));
        let deadline = std::time::Instant::now() + Duration::from_secs(dc_resp.expires_in);

        loop {
            if std::time::Instant::now() > deadline {
                return Err(PimError::Auth("Device code flow timed out".to_string()).into());
            }

            tokio::time::sleep(interval).await;

            let resp = self
                .client
                .post(&token_url)
                .form(&[
                    ("client_id", self.opts.client_id.as_str()),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("device_code", &dc_resp.device_code),
                ])
                .send()
                .await?;

            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();

            if status.is_success() {
                let token_resp: TokenResponse =
                    serde_json::from_str(&body).context("Failed to parse token response")?;
                self.send_status("Signed in".to_string());
                return Ok(self.cached_token(token_resp, None));
            }

            // Check if still waiting for user
            if let Ok(err_resp) = serde_json::from_str::<TokenErrorResponse>(&body) {
                match err_resp.error.as_str() {
                    "authorization_pending" => {
                        debug!("Waiting for user to authenticate...");
                        continue;
                    }
                    "slow_down" => {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        continue;
                    }
                    "expired_token" => {
                        return Err(
                            PimError::Auth("Device code expired. Try again.".to_string()).into(),
                        );
                    }
                    _ => {
                        return Err(PimError::Auth(format!(
                            "Device code flow failed: {} - {}",
                            err_resp.error,
                            err_resp.error_description.unwrap_or_default()
                        ))
                        .into());
                    }
                }
            }

            return Err(PimError::Auth(format!("Unexpected response: {body}")).into());
        }
    }
}

/// UPN (or the best available name) of the account a token was issued to.
pub fn display_name(claims: &JwtClaims) -> String {
    claims
        .upn
        .clone()
        .or_else(|| claims.unique_name.clone())
        .or_else(|| claims.preferred_username.clone())
        .unwrap_or_else(|| "unknown".to_string())
}

/// The parts of a cached token callers need.
pub struct CachedTokenView {
    pub access_token: String,
    pub expires_at: u64,
}

impl From<&CachedToken> for CachedTokenView {
    fn from(t: &CachedToken) -> Self {
        Self {
            access_token: t.access_token.clone(),
            expires_at: t.expires_at,
        }
    }
}

/// Lets the ARM client use this credential like any Azure SDK credential.
/// The scopes were fixed when the credential was created, so the requested
/// scopes are ignored.
#[async_trait]
impl TokenCredential for OAuthCredential {
    async fn get_token(
        &self,
        _scopes: &[&str],
        _options: Option<TokenRequestOptions<'_>>,
    ) -> azure_core::Result<AccessToken> {
        let view = self.token().await.map_err(|e| {
            azure_core::Error::with_message(azure_core::error::ErrorKind::Credential, e.to_string())
        })?;
        let expires_on = time::OffsetDateTime::from_unix_timestamp(view.expires_at as i64)
            .unwrap_or_else(|_| time::OffsetDateTime::now_utc());
        Ok(AccessToken {
            token: Secret::new(view.access_token),
            expires_on,
        })
    }
}
