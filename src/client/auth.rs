use std::sync::Arc;

use anyhow::{Context, Result};
use azure_core::credentials::TokenCredential;
use azure_identity::DeveloperToolsCredential;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;

use super::accounts::{AccountStore, SavedAccount};
use super::cached_credential::CachedTokenCredential;
use super::error::PimError;
use super::http::{new_client, send_with_retry};
use super::oauth::{self, OAuthCredential, OAuthOptions, StatusFn, ARM_SCOPES, GRAPH_SCOPES};

const MANAGEMENT_SCOPE: &str = "https://management.azure.com/.default";

#[derive(Debug, Deserialize)]
pub struct JwtClaims {
    pub oid: Option<String>,
    pub tid: Option<String>,
    pub unique_name: Option<String>,
    pub upn: Option<String>,
    pub preferred_username: Option<String>,
}

/// Where the Azure Resource Manager identity comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMode {
    /// The TUI signs in itself through the browser.
    Browser,
    /// Reuse the `az` / `azd` CLI login.
    Cli,
}

pub struct AuthOptions {
    pub mode: AuthMode,
    /// Tenant to sign in to; empty means the account's home tenant.
    pub tenant: String,
    pub arm_client_id: String,
    pub graph_client_id: String,
    /// Saved account (object ID) to use; `None` signs in a new one.
    pub account: Option<String>,
    /// Show the account picker instead of reusing the browser's session.
    pub select_account: bool,
    pub status: Option<StatusFn>,
    pub graph_status: Option<StatusFn>,
}

pub struct AuthInfo {
    pub http: reqwest::Client,
    pub credential: Arc<dyn TokenCredential>,
    pub graph_credential: Arc<OAuthCredential>,
    pub principal_id: String,
    pub tenant_id: String,
    pub user_display: String,
    pub subscriptions: Vec<SubscriptionInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubscriptionInfo {
    #[serde(alias = "subscriptionId")]
    pub id: String,
    #[serde(alias = "displayName")]
    pub name: String,
}

#[derive(Debug, Deserialize)]
struct ArmSubscription {
    #[serde(rename = "subscriptionId")]
    id: String,
    #[serde(rename = "displayName")]
    name: String,
    state: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SubscriptionListResponse {
    value: Vec<ArmSubscription>,
}

pub async fn get_auth_info(opts: AuthOptions) -> Result<AuthInfo> {
    let (credential, graph_credential, token) = match opts.mode {
        AuthMode::Browser => browser_credentials(&opts).await?,
        AuthMode::Cli => {
            let raw: Arc<dyn TokenCredential> =
                DeveloperToolsCredential::new(None).context("Failed to create Azure credential")?;
            // Wrap with a token cache so we don't spawn `az`/Python on every HTTP call.
            let credential: Arc<dyn TokenCredential> = Arc::new(CachedTokenCredential::new(raw));
            let token = credential
                .get_token(&[MANAGEMENT_SCOPE], None)
                .await
                .map_err(|e| PimError::Auth(format!("Failed to get token: {e}")))?
                .token
                .secret()
                .to_string();
            let claims = decode_jwt_claims(&token)?;
            let tid = claims.tid.unwrap_or_default();
            // Graph signs in separately in the browser for the same account.
            let graph = Arc::new(OAuthCredential::new(graph_options(&opts, tid, claims.oid)));
            (credential, graph, token)
        }
    };

    // Extract principal ID and display name from JWT
    let claims = decode_jwt_claims(&token)?;
    let user_display = oauth::display_name(&claims);
    let principal_id = claims
        .oid
        .ok_or_else(|| PimError::Parse("No 'oid' claim in token".to_string()))?;
    let tenant_id = claims
        .tid
        .ok_or_else(|| PimError::Parse("No 'tid' claim in token".to_string()))?;

    // Graph must act as the same account as ARM: pre-fill it in the browser
    // and reject a token for anyone else.
    let login_hint = user_display.contains('@').then(|| user_display.clone());
    graph_credential.expect_account(&principal_id, login_hint);

    let http = new_client();
    let subscriptions = fetch_subscriptions(&http, &token)
        .await
        .context("Failed to fetch subscriptions")?;

    if opts.mode == AuthMode::Browser {
        AccountStore::remember(SavedAccount {
            oid: principal_id.clone(),
            upn: user_display.clone(),
            tenant_id: tenant_id.clone(),
        });
    }

    Ok(AuthInfo {
        http,
        credential,
        graph_credential,
        principal_id,
        tenant_id,
        user_display,
        subscriptions,
    })
}

fn graph_options(opts: &AuthOptions, authority: String, account: Option<String>) -> OAuthOptions {
    OAuthOptions {
        authority,
        client_id: opts.graph_client_id.clone(),
        scopes: GRAPH_SCOPES,
        kind: "graph",
        account,
        login_hint: None,
        expected_oid: None,
        select_account: false,
        status: opts.graph_status.clone(),
    }
}

/// ARM and Graph credentials for the browser sign-in, plus an ARM token.
/// When a sign-in is needed, both are signed in in one browser tab.
async fn browser_credentials(
    opts: &AuthOptions,
) -> Result<(Arc<dyn TokenCredential>, Arc<OAuthCredential>, String)> {
    let authority = if opts.tenant.is_empty() {
        "organizations".to_string()
    } else {
        opts.tenant.clone()
    };
    let saved_upn = opts
        .account
        .as_deref()
        .and_then(|oid| AccountStore::load().get(oid).map(|a| a.upn.clone()));

    let arm = Arc::new(OAuthCredential::new(OAuthOptions {
        authority: authority.clone(),
        client_id: opts.arm_client_id.clone(),
        scopes: ARM_SCOPES,
        kind: "arm",
        account: opts.account.clone(),
        login_hint: saved_upn,
        // Whoever signs in becomes the account; Graph is then tied to it.
        expected_oid: None,
        select_account: opts.select_account,
        status: opts.status.clone(),
    }));
    let graph = Arc::new(OAuthCredential::new(graph_options(
        opts,
        authority,
        opts.account.clone(),
    )));

    let token = match arm.silent_token().await {
        Some(view) => view.access_token,
        None => arm.sign_in_with(&graph).await?.access_token,
    };
    Ok((arm, graph, token))
}

async fn fetch_subscriptions(
    client: &reqwest::Client,
    token: &str,
) -> Result<Vec<SubscriptionInfo>> {
    let resp = send_with_retry(
        client
            .get("https://management.azure.com/subscriptions")
            .query(&[("api-version", "2022-12-01")])
            .bearer_auth(token),
    )
    .await
    .context("Failed to list subscriptions")?;

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(PimError::api(status, &body).into());
    }

    let body: SubscriptionListResponse =
        resp.json().await.context("Failed to parse subscriptions")?;
    Ok(body
        .value
        .into_iter()
        .filter(|s| s.state.as_deref() == Some("Enabled"))
        .map(|s| SubscriptionInfo {
            id: s.id,
            name: s.name,
        })
        .collect())
}

pub fn decode_jwt_claims(token: &str) -> Result<JwtClaims> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(PimError::Parse("Invalid JWT format".to_string()).into());
    }

    let decoded = URL_SAFE_NO_PAD
        .decode(parts[1].trim_end_matches('='))
        .context("Failed to decode JWT payload")?;

    let claims: JwtClaims =
        serde_json::from_slice(&decoded).context("Failed to parse JWT claims")?;

    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token_with_payload(json: &str) -> String {
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(json))
    }

    #[test]
    fn decodes_claims_from_url_safe_payload() {
        let token = token_with_payload(r#"{"oid":"o?>","tid":"t","upn":"u@x"}"#);
        let claims = decode_jwt_claims(&token).unwrap();
        assert_eq!(claims.oid.as_deref(), Some("o?>"));
        assert_eq!(claims.tid.as_deref(), Some("t"));
        assert_eq!(claims.upn.as_deref(), Some("u@x"));
    }

    #[test]
    fn rejects_malformed_token() {
        assert!(decode_jwt_claims("not-a-jwt").is_err());
    }
}
