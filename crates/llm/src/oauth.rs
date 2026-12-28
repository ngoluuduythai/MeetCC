//! Sign in with `ChatGPT`: PKCE, loopback callback, token exchange and refresh.

use std::collections::HashMap;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::error::LlmError;
use crate::store::{CredentialStore, StoredAccount};

/// Authorization endpoint.
pub const AUTHORIZE_URL: &str = "https://auth.openai.com/api/accounts/authorize";
/// Token endpoint (no client secret).
pub const TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";
/// First-registration client id. Never persist this value.
pub const DYNAMIC_CLIENT_ID: &str = "dynamic_agent_client";
/// App name hint used consistently across installations.
pub const AGENT_NAME_HINT: &str = "MeetCC";
/// OAuth scopes required for identity + `ChatGPT` plan usage.
pub const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Resource indicator.
pub const RESOURCE: &str = "https://api.openai.com/v1";

/// PKCE verifier + S256 challenge.
#[derive(Clone, Debug)]
pub struct PkcePair {
    /// High-entropy verifier.
    pub verifier: String,
    /// Base64url(SHA256(verifier)) without padding.
    pub challenge: String,
}

/// Token endpoint response.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OAuthTokens {
    /// Access token.
    pub access_token: String,
    /// Refresh token.
    pub refresh_token: Option<String>,
    /// ID token.
    pub id_token: Option<String>,
    /// Token type.
    pub token_type: Option<String>,
    /// Lifetime seconds.
    pub expires_in: Option<u64>,
    /// Space-separated scopes, parsed.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Raw scope string from the token endpoint.
    #[serde(default)]
    pub scope: Option<String>,
}

/// Generate a PKCE pair.
#[must_use]
pub fn generate_pkce() -> PkcePair {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    PkcePair {
        verifier,
        challenge,
    }
}

/// Random URL-safe token for `state` / `nonce`.
#[must_use]
pub fn random_token() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Whether this authorize request is the first dynamic-client registration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RegistrationKind {
    /// First sign-in: send `dynamic_agent_client` and `agent_name_hint`.
    First,
    /// Later sign-in using the issued `oaiapp_...` client id.
    Returning,
}

/// Inputs for the browser authorization URL.
#[derive(Clone, Copy, Debug)]
pub struct AuthorizationRequest<'a> {
    /// Client id (`dynamic_agent_client` or the issued `oaiapp_...` id).
    pub client_id: &'a str,
    /// Stable host id persisted locally.
    pub host_id: &'a str,
    /// Loopback redirect, `http://127.0.0.1:<port>/auth/callback`.
    pub redirect_uri: &'a str,
    /// CSRF `state`.
    pub state: &'a str,
    /// `OpenID` `nonce`.
    pub nonce: &'a str,
    /// PKCE S256 challenge.
    pub challenge: &'a str,
    /// First registration vs returning sign-in.
    pub registration: RegistrationKind,
    /// Optional previous id token.
    pub id_token_hint: Option<&'a str>,
    /// Optional login hint (email).
    pub login_hint: Option<&'a str>,
}

/// Build the browser authorization URL.
#[must_use]
pub fn authorization_url(request: &AuthorizationRequest<'_>) -> String {
    let mut params = vec![
        ("client_id", request.client_id.to_string()),
        ("ext_agent_host_id", request.host_id.to_string()),
        ("response_type", "code".into()),
        ("redirect_uri", request.redirect_uri.to_string()),
        ("scope", SCOPES.into()),
        ("resource", RESOURCE.into()),
        ("state", request.state.to_string()),
        ("nonce", request.nonce.to_string()),
        ("code_challenge_method", "S256".into()),
        ("code_challenge", request.challenge.to_string()),
    ];
    if request.registration == RegistrationKind::First {
        params.push(("agent_name_hint", AGENT_NAME_HINT.into()));
    }
    if let Some(hint) = request.id_token_hint {
        params.push(("id_token_hint", hint.to_string()));
    }
    if let Some(hint) = request.login_hint {
        params.push(("login_hint", hint.to_string()));
    }
    let query = params
        .into_iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(&v)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{AUTHORIZE_URL}?{query}")
}

/// `ChatGPT` OAuth helper bound to a credential store.
#[derive(Clone, Debug)]
pub struct ChatGptOAuth {
    store: CredentialStore,
    http: reqwest::Client,
}

impl ChatGptOAuth {
    /// Create a helper.
    #[must_use]
    pub fn new(store: CredentialStore) -> Self {
        Self {
            store,
            http: reqwest::Client::new(),
        }
    }

    /// Run the full browser sign-in and persist tokens.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::OAuth`] when the callback, state, or token exchange fails.
    pub async fn sign_in(&self) -> Result<StoredAccount, LlmError> {
        let host_id = self.store.host_id()?;
        let saved_client = self.store.client_id()?;
        let account = self.store.load_account()?;
        let registration = if saved_client.is_none() {
            RegistrationKind::First
        } else {
            RegistrationKind::Returning
        };
        let client_id = saved_client.unwrap_or_else(|| DYNAMIC_CLIENT_ID.to_string());
        let pkce = generate_pkce();
        let state = random_token();
        let nonce = random_token();

        let (listener, redirect_uri) = bind_loopback().await?;
        let url = authorization_url(&AuthorizationRequest {
            client_id: &client_id,
            host_id: &host_id,
            redirect_uri: &redirect_uri,
            state: &state,
            nonce: &nonce,
            challenge: &pkce.challenge,
            registration,
            id_token_hint: account.as_ref().map(|a| a.id_token.as_str()),
            login_hint: account.as_ref().and_then(|a| a.email.as_deref()),
        });
        tracing::info!("Open this URL to sign in with ChatGPT:\n{url}");
        let _ = open_browser(&url);

        let callback = accept_callback(&listener).await?;
        let code = callback_code(&callback, &state)?;
        let issued = self.resolve_client_id(registration, &client_id, &callback)?;
        let tokens = self
            .exchange_code(&issued, &code, &pkce.verifier, &redirect_uri)
            .await?;
        warn_if_missing_chatgpt_scope(&tokens);
        let stored = self
            .account_from_tokens(host_id, issued, &nonce, tokens)
            .await?;
        self.store.save_account(&stored)?;
        Ok(stored)
    }

    fn resolve_client_id(
        &self,
        registration: RegistrationKind,
        client_id: &str,
        callback: &HashMap<String, String>,
    ) -> Result<String, LlmError> {
        if registration == RegistrationKind::First {
            let issued = callback.get("client_id").cloned().ok_or_else(|| {
                LlmError::OAuth("registration callback missing issued client_id".into())
            })?;
            if issued == DYNAMIC_CLIENT_ID || !issued.starts_with("oaiapp_") {
                return Err(LlmError::OAuth(
                    "registration did not return an issued oaiapp_ client_id".into(),
                ));
            }
            self.store.save_client_id(&issued)?;
            Ok(issued)
        } else {
            if let Some(returned) = callback.get("client_id") {
                if returned != client_id {
                    return Err(LlmError::OAuth(
                        "callback client_id does not match the saved registration".into(),
                    ));
                }
            }
            Ok(client_id.to_string())
        }
    }

    async fn account_from_tokens(
        &self,
        host_id: String,
        issued: String,
        nonce: &str,
        tokens: OAuthTokens,
    ) -> Result<StoredAccount, LlmError> {
        let id_token = tokens
            .id_token
            .clone()
            .ok_or_else(|| LlmError::OAuth("token response missing id_token".into()))?;
        let claims = validate_id_token(&self.http, &id_token, &issued, nonce).await?;
        let scopes = parsed_scopes(&tokens);
        Ok(StoredAccount {
            email: claims.email,
            issuer: claims.iss,
            subject: claims.sub,
            client_id: issued,
            ext_agent_host_id: host_id,
            id_token,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            token_type: tokens.token_type.unwrap_or_else(|| "Bearer".into()),
            expires_in: tokens.expires_in.unwrap_or(3600),
            scopes,
            saved_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    /// Exchange an authorization code.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::OAuth`] when the token endpoint rejects the grant.
    pub async fn exchange_code(
        &self,
        client_id: &str,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<OAuthTokens, LlmError> {
        let body = format!(
            "grant_type=authorization_code&client_id={}&code={}&code_verifier={}&redirect_uri={}&resource={}",
            urlencoding::encode(client_id),
            urlencoding::encode(code),
            urlencoding::encode(verifier),
            urlencoding::encode(redirect_uri),
            urlencoding::encode(RESOURCE),
        );
        self.post_token(&body).await
    }

    /// Refresh an access token.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::OAuth`] when refresh fails.
    pub async fn refresh(
        &self,
        client_id: &str,
        refresh_token: &str,
    ) -> Result<OAuthTokens, LlmError> {
        let body = format!(
            "grant_type=refresh_token&client_id={}&refresh_token={}&resource={}",
            urlencoding::encode(client_id),
            urlencoding::encode(refresh_token),
            urlencoding::encode(RESOURCE),
        );
        let tokens = self.post_token(&body).await?;
        self.store.update_tokens(&tokens)?;
        Ok(tokens)
    }

    async fn post_token(&self, body: &str) -> Result<OAuthTokens, LlmError> {
        let response = self
            .http
            .post(TOKEN_URL)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.to_string())
            .send()
            .await
            .map_err(|err| LlmError::OAuth(err.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|err| LlmError::OAuth(err.to_string()))?;
        if !status.is_success() {
            return Err(LlmError::OAuth(format!("token endpoint {status}: {text}")));
        }
        let mut tokens: OAuthTokens =
            serde_json::from_str(&text).map_err(|err| LlmError::OAuth(err.to_string()))?;
        if tokens.scopes.is_empty() {
            if let Some(scope) = &tokens.scope {
                tokens.scopes = scope.split_whitespace().map(ToOwned::to_owned).collect();
            }
        }
        Ok(tokens)
    }
}

#[derive(Debug, Deserialize)]
struct IdClaims {
    iss: String,
    sub: String,
    aud: serde_json::Value,
    exp: i64,
    nonce: Option<String>,
    email: Option<String>,
}

async fn validate_id_token(
    http: &reqwest::Client,
    id_token: &str,
    client_id: &str,
    nonce: &str,
) -> Result<IdClaims, LlmError> {
    let mut parts = id_token.split('.');
    let header_b64 = parts
        .next()
        .ok_or_else(|| LlmError::OAuth("id_token missing header".into()))?;
    let payload_b64 = parts
        .next()
        .ok_or_else(|| LlmError::OAuth("id_token missing payload".into()))?;
    let header_json = URL_SAFE_NO_PAD
        .decode(header_b64)
        .map_err(|err| LlmError::OAuth(err.to_string()))?;
    let header: serde_json::Value =
        serde_json::from_slice(&header_json).map_err(|err| LlmError::OAuth(err.to_string()))?;
    let kid = header
        .get("kid")
        .and_then(|v| v.as_str())
        .ok_or_else(|| LlmError::OAuth("id_token missing kid".into()))?;

    let jwks: serde_json::Value = http
        .get("https://auth.openai.com/.well-known/jwks.json")
        .send()
        .await
        .map_err(|err| LlmError::OAuth(err.to_string()))?
        .json()
        .await
        .map_err(|err| LlmError::OAuth(err.to_string()))?;
    let jwk = jwks
        .get("keys")
        .and_then(|k| k.as_array())
        .and_then(|keys| {
            keys.iter()
                .find(|key| key.get("kid").and_then(|v| v.as_str()) == Some(kid))
        })
        .ok_or_else(|| LlmError::OAuth("jwks does not contain token kid".into()))?;

    let decoding_key = decoding_key_from_jwk(jwk)?;
    let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::RS256);
    validation.set_audience(&[client_id]);
    validation.set_issuer(&["https://auth.openai.com"]);
    let data = jsonwebtoken::decode::<IdClaims>(id_token, &decoding_key, &validation)
        .map_err(|err| LlmError::OAuth(format!("id_token invalid: {err}")))?;
    if data.claims.nonce.as_deref() != Some(nonce) {
        return Err(LlmError::OAuth("id_token nonce mismatch".into()));
    }
    tracing::debug!(
        "validated id_token iss={} aud={:?} exp={}",
        data.claims.iss,
        data.claims.aud,
        data.claims.exp
    );
    let _ = payload_b64;
    Ok(data.claims)
}

fn decoding_key_from_jwk(jwk: &serde_json::Value) -> Result<jsonwebtoken::DecodingKey, LlmError> {
    let n = jwk
        .get("n")
        .and_then(|v| v.as_str())
        .ok_or_else(|| LlmError::OAuth("jwk missing n".into()))?;
    let e = jwk
        .get("e")
        .and_then(|v| v.as_str())
        .ok_or_else(|| LlmError::OAuth("jwk missing e".into()))?;
    jsonwebtoken::DecodingKey::from_rsa_components(n, e)
        .map_err(|err| LlmError::OAuth(err.to_string()))
}

async fn bind_loopback() -> Result<(TcpListener, String), LlmError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|err| LlmError::OAuth(err.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|err| LlmError::OAuth(err.to_string()))?
        .port();
    Ok((listener, format!("http://127.0.0.1:{port}/auth/callback")))
}

fn callback_code(callback: &HashMap<String, String>, state: &str) -> Result<String, LlmError> {
    if callback.get("state").map(String::as_str) != Some(state) {
        return Err(LlmError::OAuth("state mismatch".into()));
    }
    if let Some(error) = callback.get("error") {
        return Err(LlmError::OAuth(error.clone()));
    }
    callback
        .get("code")
        .cloned()
        .ok_or_else(|| LlmError::OAuth("callback missing code".into()))
}

fn warn_if_missing_chatgpt_scope(tokens: &OAuthTokens) {
    if !tokens
        .scopes
        .iter()
        .any(|scope| scope == "chatgpt.tokens.use.direct")
        && tokens
            .scope
            .as_deref()
            .is_none_or(|s| !s.contains("chatgpt.tokens.use.direct"))
    {
        tracing::warn!("token response did not include chatgpt.tokens.use.direct");
    }
}

fn parsed_scopes(tokens: &OAuthTokens) -> Vec<String> {
    if tokens.scopes.is_empty() {
        tokens
            .scope
            .clone()
            .unwrap_or_default()
            .split_whitespace()
            .map(ToOwned::to_owned)
            .collect()
    } else {
        tokens.scopes.clone()
    }
}

async fn accept_callback(listener: &TcpListener) -> Result<HashMap<String, String>, LlmError> {
    let (mut socket, _) = listener
        .accept()
        .await
        .map_err(|err| LlmError::OAuth(err.to_string()))?;
    let mut buf = vec![0u8; 8192];
    let n = socket
        .read(&mut buf)
        .await
        .map_err(|err| LlmError::OAuth(err.to_string()))?;
    let request = String::from_utf8_lossy(&buf[..n]);
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or_else(|| LlmError::OAuth("malformed callback request".into()))?;
    let query = path.split_once('?').map_or("", |(_, q)| q);
    let mut params = HashMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("");
        let value = parts.next().unwrap_or("");
        let decoded = urlencoding::decode(value)
            .map_err(|err| LlmError::OAuth(err.to_string()))?
            .into_owned();
        params.insert(key.to_string(), decoded);
    }
    let body = "MeetCC sign-in complete. You can close this tab.";
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    socket
        .write_all(response.as_bytes())
        .await
        .map_err(|err| LlmError::OAuth(err.to_string()))?;
    Ok(params)
}

fn open_browser(url: &str) -> Result<(), LlmError> {
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "windows")]
    let program = "cmd";
    #[cfg(target_os = "windows")]
    let args = vec!["/C", "start", url];
    #[cfg(not(target_os = "windows"))]
    let args = vec![url];
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|err| LlmError::OAuth(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{
        authorization_url, generate_pkce, AuthorizationRequest, RegistrationKind, DYNAMIC_CLIENT_ID,
    };

    #[test]
    fn pkce_challenge_is_s256_base64url() {
        let pair = generate_pkce();
        assert!(pair.verifier.len() >= 32, "verifier entropy");
        assert!(!pair.challenge.contains('+') && !pair.challenge.contains('/'));
        assert!(!pair.challenge.contains('='), "no padding");
    }

    #[test]
    fn first_registration_url_includes_dynamic_client_and_host() {
        let url = authorization_url(&AuthorizationRequest {
            client_id: DYNAMIC_CLIENT_ID,
            host_id: "urn:uuid:00000000-0000-4000-8000-000000000000",
            redirect_uri: "http://127.0.0.1:1455/auth/callback",
            state: "state",
            nonce: "nonce",
            challenge: "challenge",
            registration: RegistrationKind::First,
            id_token_hint: None,
            login_hint: None,
        });
        assert!(url.starts_with("https://auth.openai.com/api/accounts/authorize?"));
        assert!(url.contains("client_id=dynamic_agent_client"));
        assert!(url.contains("agent_name_hint=MeetCC"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("chatgpt.tokens.use.direct"));
        assert!(!url.contains("localhost"), "loopback must use 127.0.0.1");
    }
}
