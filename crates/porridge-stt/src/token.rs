//! Short-lived provider tokens from a Porridge server.
//!
//! Provider API keys live only on the server (`porridge-server`). The desktop
//! app holds a revocable device token, trades it for a short-lived provider
//! token, and keeps that token in memory only.

use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::SttError;

/// Refresh a cached token when less than this much of its life is left.
const REFRESH_MARGIN: Duration = Duration::from_secs(30);

/// Supplies a short-lived bearer token for a provider.
#[async_trait]
pub trait TokenSource: Send + Sync {
    /// Returns a valid token. `force_refresh` skips any cached token, e.g.
    /// after the provider rejected the cached one.
    async fn token(&self, force_refresh: bool) -> Result<String, SttError>;
}

#[derive(Deserialize)]
struct ServerError {
    error: String,
    code: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    token: String,
    expires_in: u64,
}

/// Fetches provider tokens from a Porridge server, caching each until shortly
/// before it expires.
pub struct ServerTokenSource {
    client: reqwest::Client,
    endpoint: String,
    device_token: String,
    cached: Mutex<Option<(String, Instant)>>,
}

impl ServerTokenSource {
    /// `server_url` is the server's base URL, e.g. `https://porridge.example.com`.
    pub fn deepgram(server_url: &str, device_token: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            endpoint: format!("{}/v1/stt/deepgram/token", server_url.trim_end_matches('/')),
            device_token: device_token.into(),
            cached: Mutex::new(None),
        }
    }
}

#[async_trait]
impl TokenSource for ServerTokenSource {
    async fn token(&self, force_refresh: bool) -> Result<String, SttError> {
        let mut cached = self.cached.lock().await;
        if !force_refresh
            && let Some((token, expires)) = cached.as_ref()
            && Instant::now() + REFRESH_MARGIN < *expires
        {
            return Ok(token.clone());
        }

        let resp = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.device_token)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| SttError::Connection(format!("Porridge server unreachable: {e}")))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(SttError::NotConfigured(
                "your Porridge sign-in expired or was revoked; sign in again in Settings".into(),
            ));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            // The server marks misconfigurations (no key, key lacking
            // permissions): retrying won't help, so stop and show the message.
            if let Ok(err) = serde_json::from_str::<ServerError>(&body)
                && err.code.as_deref() == Some("not_configured")
            {
                return Err(SttError::NotConfigured(err.error));
            }
            let detail = body.chars().take(200).collect::<String>();
            return Err(if status.is_server_error() {
                SttError::Connection(format!("Porridge server error ({status}): {detail}"))
            } else {
                SttError::Provider(format!("Porridge server refused ({status}): {detail}"))
            });
        }
        let body: TokenResponse = resp
            .json()
            .await
            .map_err(|e| SttError::Provider(format!("bad token response: {e}")))?;
        let expires = Instant::now() + Duration::from_secs(body.expires_in);
        *cached = Some((body.token.clone(), expires));
        Ok(body.token)
    }
}
