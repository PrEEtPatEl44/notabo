//! Porridge backend.
//!
//! Holds the provider API keys so they never reach a laptop:
//!
//! - `POST /v1/stt/deepgram/token`: a short-lived Deepgram token (from
//!   Deepgram's `/v1/auth/grant`) that the app uses to open a live stream.
//! - `POST /v1/llm/chat/completions`: forwards an OpenAI-style chat request to
//!   OpenRouter with the server's key and streams the answer back.
//! - `GET /healthz`: liveness, no auth.
//! - `GET /v1/auth/config`, `POST /v1/auth/google`: Sign in with Google (see
//!   [`auth`]), no auth.
//!
//! Clients send a bearer token: a session token from signing in with Google
//! (`pss_…`), or a static device token (`pdt_…`) for tests and headless use.
//! For device tokens the server stores only SHA-256 hashes, so a leaked config
//! can't be used to sign in, and a device is revoked by removing its line.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

pub mod auth;
#[cfg(feature = "aws")]
pub mod aws;

use auth::GoogleSignIn;

pub const DEFAULT_DEEPGRAM_URL: &str = "https://api.deepgram.com";
pub const DEFAULT_OPENROUTER_URL: &str = "https://openrouter.ai/api/v1";
/// Deepgram allows 1 s to 3600 s. The app asks for a fresh token on every
/// connection, so a short life costs nothing.
pub const DEFAULT_DEEPGRAM_TOKEN_TTL: u64 = 600;
/// Largest chat request accepted (prompts include whole transcripts).
const MAX_CHAT_BODY: usize = 4 * 1024 * 1024;

/// A secret string that never prints.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub deepgram_api_key: Option<Secret>,
    pub openrouter_api_key: Option<Secret>,
    /// SHA-256 hex of a device token → device name.
    pub devices: HashMap<String, String>,
    pub deepgram_url: String,
    pub openrouter_url: String,
    pub deepgram_token_ttl: u64,
    /// Sign in with Google; `None` when not configured.
    pub google: Option<GoogleSignIn>,
    /// Replaces the app's built-in Google Meet markers after Meet changes.
    pub meet_markers: HashMap<String, String>,
}

#[derive(Debug, PartialEq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Reads the configuration from a lookup function (normally env vars).
    ///
    /// - `DEEPGRAM_API_KEY`, `OPENROUTER_API_KEY`: provider keys (each optional;
    ///   its routes answer 503 without it).
    /// - `PORRIDGE_DEVICE_TOKENS`: `name:sha256hex` entries, comma-separated.
    ///   Create one with `porridge-server new-device-token <name>`.
    /// - `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `PORRIDGE_ALLOWED_EMAILS`,
    ///   `PORRIDGE_SESSION_SECRET`: Sign in with Google (all or none).
    /// - `PORRIDGE_MEET_MARKERS`: optional JSON, see `docs/SELF-HOSTING.md`.
    /// - `DEEPGRAM_URL`, `OPENROUTER_URL`, `DEEPGRAM_TOKEN_TTL_SECONDS`: optional.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let secret = |name: &str| {
            get(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .map(Secret)
        };
        let ttl = match get("DEEPGRAM_TOKEN_TTL_SECONDS") {
            None => DEFAULT_DEEPGRAM_TOKEN_TTL,
            Some(v) => match v.trim().parse::<u64>() {
                Ok(n) if (1..=3600).contains(&n) => n,
                _ => {
                    return Err(ConfigError(
                        "DEEPGRAM_TOKEN_TTL_SECONDS must be 1 to 3600".into(),
                    ));
                }
            },
        };
        Ok(Self {
            deepgram_api_key: secret("DEEPGRAM_API_KEY"),
            openrouter_api_key: secret("OPENROUTER_API_KEY"),
            devices: parse_devices(&get("PORRIDGE_DEVICE_TOKENS").unwrap_or_default())?,
            deepgram_url: get("DEEPGRAM_URL").unwrap_or_else(|| DEFAULT_DEEPGRAM_URL.into()),
            openrouter_url: get("OPENROUTER_URL").unwrap_or_else(|| DEFAULT_OPENROUTER_URL.into()),
            deepgram_token_ttl: ttl,
            google: GoogleSignIn::from_lookup(&get)?,
            meet_markers: parse_meet_markers(&get("PORRIDGE_MEET_MARKERS").unwrap_or_default()),
        })
    }
}

/// Only names in transcripts depend on these, so a mistake is ignored (with a
/// warning) rather than stopping the server.
fn parse_meet_markers(raw: &str) -> HashMap<String, String> {
    if raw.trim().is_empty() {
        return HashMap::new();
    }
    match serde_json::from_str::<HashMap<String, String>>(raw) {
        Ok(m) if m.values().all(|v| !v.trim().is_empty()) => m,
        _ => {
            tracing::warn!("PORRIDGE_MEET_MARKERS isn't a JSON object of class names; ignored");
            HashMap::new()
        }
    }
}

/// Parses `name:sha256hex,name2:sha256hex`.
pub fn parse_devices(raw: &str) -> Result<HashMap<String, String>, ConfigError> {
    let mut devices = HashMap::new();
    for entry in raw.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let (name, hash) = entry
            .split_once(':')
            .ok_or_else(|| ConfigError(format!("device entry `{entry}` must be name:sha256hex")))?;
        let hash = hash.trim().to_ascii_lowercase();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ConfigError(format!(
                "device `{name}` needs a 64-character SHA-256 hex hash"
            )));
        }
        devices.insert(hash, name.trim().to_string());
    }
    Ok(devices)
}

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// A new random device token (`pdt_` + 64 hex chars) and its hash.
pub fn new_device_token() -> (String, String) {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS random number generator");
    let token = format!("pdt_{}", hex::encode(bytes));
    let hash = hash_token(&token);
    (token, hash)
}

struct AppState {
    config: Config,
    http: reqwest::Client,
}

/// Who made the request (a device name or a signed-in email), attached to
/// each authenticated request.
#[derive(Clone)]
struct Device(String);

pub fn app(config: Config) -> Router {
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .expect("HTTP client");
    let state = Arc::new(AppState { config, http });
    let authed = Router::new()
        .route("/v1/stt/deepgram/token", post(deepgram_token))
        .route("/v1/providers/check", get(check_providers))
        .route("/v1/meet/markers", get(meet_markers))
        .route("/v1/calendar/google/connect", post(calendar_connect))
        .route("/v1/calendar/google/token", post(calendar_token))
        .route(
            "/v1/llm/chat/completions",
            post(chat_completions).layer(DefaultBodyLimit::max(MAX_CHAT_BODY)),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_device,
        ));
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/auth/config", get(auth_config))
        .route("/v1/auth/google", post(google_sign_in))
        .merge(authed)
        .with_state(state)
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Code clients use to tell a server misconfiguration (retrying won't help)
/// from a temporary failure.
pub const CODE_NOT_CONFIGURED: &str = "not_configured";

/// The server is set up wrongly: no key, or a key that lacks permissions.
fn not_configured(message: &str) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": message, "code": CODE_NOT_CONFIGURED })),
    )
        .into_response()
}

async fn require_device(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    let token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);
    let who = token.and_then(|t| {
        if t.starts_with(auth::SESSION_PREFIX) {
            state
                .config
                .google
                .as_ref()
                .and_then(|g| g.verify_session(t, auth::now()))
        } else {
            state.config.devices.get(&hash_token(t)).cloned()
        }
    });
    let Some(name) = who else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "error": "not signed in, or the sign-in expired or was revoked",
                "code": CODE_SIGNED_OUT,
            })),
        )
            .into_response();
    };
    req.extensions_mut().insert(Device(name));
    next.run(req).await
}

/// Code for a 401: the client should sign in again.
pub const CODE_SIGNED_OUT: &str = "signed_out";

/// Tells the app which Google OAuth client to use, so only the server is
/// configured.
async fn auth_config(State(state): State<Arc<AppState>>) -> Response {
    match &state.config.google {
        Some(g) => Json(json!({ "google_client_id": g.client_id })).into_response(),
        None => not_configured("Sign in with Google is not set up on this server"),
    }
}

#[derive(Deserialize)]
struct GoogleSignInRequest {
    code: String,
    code_verifier: String,
    redirect_uri: String,
}

#[derive(Deserialize)]
struct GoogleTokenResponse {
    id_token: String,
}

/// Trades the app's authorization code (with its PKCE verifier) for Google's
/// tokens. The error is the answer to send back. Codes are never logged.
async fn exchange_code(
    state: &AppState,
    google: &auth::GoogleSignIn,
    body: &GoogleSignInRequest,
) -> Result<reqwest::Response, Response> {
    if !auth::is_loopback_redirect(&body.redirect_uri) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "redirect_uri must be a loopback address",
        ));
    }
    let resp = ask_google(
        state,
        google,
        &[
            ("grant_type", "authorization_code"),
            ("code", body.code.as_str()),
            ("code_verifier", body.code_verifier.as_str()),
            ("redirect_uri", body.redirect_uri.as_str()),
        ],
    )
    .await?;
    if !resp.status().is_success() {
        // Usually invalid_grant: a code that expired, was reused, or doesn't
        // match the verifier or redirect URI.
        tracing::warn!(status = %resp.status(), "google refused the authorization code");
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Google didn't accept this sign-in; please try again",
        ));
    }
    Ok(resp)
}

/// Posts to Google's token endpoint as this server's OAuth client.
async fn ask_google(
    state: &AppState,
    google: &auth::GoogleSignIn,
    params: &[(&str, &str)],
) -> Result<reqwest::Response, Response> {
    let mut form = params.to_vec();
    form.push(("client_id", &google.client_id));
    form.push(("client_secret", google.client_secret.expose()));
    let resp = state
        .http
        .post(&google.token_url)
        .form(&form)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "google token endpoint unreachable");
            error(StatusCode::BAD_GATEWAY, "Google is unreachable")
        })?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        tracing::error!("google rejected the server's OAuth client");
        return Err(not_configured(
            "Google rejected this server's OAuth client ID or secret",
        ));
    }
    Ok(resp)
}

/// Read-only access to calendars: all the app may ask for here.
pub const CALENDAR_SCOPE: &str = "https://www.googleapis.com/auth/calendar.readonly";
/// Code clients use to tell that the calendar has to be connected again.
pub const CODE_CALENDAR_DISCONNECTED: &str = "calendar_disconnected";

#[derive(Deserialize)]
struct CalendarTokens {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    #[serde(default)]
    scope: String,
}

/// Connects the app to the user's Google Calendar. The server only adds the
/// client secret: it keeps neither token and never sees an event.
async fn calendar_connect(
    State(state): State<Arc<AppState>>,
    Json(body): Json<GoogleSignInRequest>,
) -> Response {
    let Some(google) = &state.config.google else {
        return not_configured("Sign in with Google is not set up on this server");
    };
    let resp = match exchange_code(&state, google, &body).await {
        Ok(r) => r,
        Err(refused) => return refused,
    };
    let Ok(tokens) = resp.json::<CalendarTokens>().await else {
        return error(StatusCode::BAD_GATEWAY, "unexpected response from Google");
    };
    // Google's consent page lets people leave the calendar unticked.
    if !tokens.scope.split(' ').any(|s| s == CALENDAR_SCOPE) {
        return error(
            StatusCode::FORBIDDEN,
            "Porridge wasn't allowed to see your calendar. Connect again and tick the calendar box.",
        );
    }
    let Some(refresh_token) = tokens.refresh_token else {
        return error(StatusCode::BAD_GATEWAY, "unexpected response from Google");
    };
    no_store(json!({
        "refresh_token": refresh_token,
        "access_token": tokens.access_token,
        "expires_in": tokens.expires_in,
    }))
}

#[derive(Deserialize)]
struct CalendarRefresh {
    refresh_token: String,
}

/// A fresh, short-lived calendar access token for the app.
async fn calendar_token(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CalendarRefresh>,
) -> Response {
    let Some(google) = &state.config.google else {
        return not_configured("Sign in with Google is not set up on this server");
    };
    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", body.refresh_token.as_str()),
    ];
    let resp = match ask_google(&state, google, &params).await {
        Ok(r) => r,
        Err(refused) => return refused,
    };
    let status = resp.status();
    if status == reqwest::StatusCode::BAD_REQUEST {
        // invalid_grant: access was removed, or the token expired.
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "Google Calendar needs to be connected again",
                "code": CODE_CALENDAR_DISCONNECTED,
            })),
        )
            .into_response();
    }
    if !status.is_success() {
        tracing::warn!(%status, "google refused to refresh a calendar token");
        return error(
            StatusCode::BAD_GATEWAY,
            "Google is having trouble; try again",
        );
    }
    match resp.json::<CalendarTokens>().await {
        Ok(t) => no_store(json!({ "access_token": t.access_token, "expires_in": t.expires_in })),
        Err(_) => error(StatusCode::BAD_GATEWAY, "unexpected response from Google"),
    }
}

fn no_store(body: serde_json::Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

/// Finishes Sign in with Google: exchanges the app's authorization code (with
/// its PKCE verifier) for an ID token, checks it, and issues a session token.
/// Codes and tokens are never logged.
async fn google_sign_in(
    State(state): State<Arc<AppState>>,
    Json(body): Json<GoogleSignInRequest>,
) -> Response {
    let Some(google) = &state.config.google else {
        return not_configured("Sign in with Google is not set up on this server");
    };
    let resp = match exchange_code(&state, google, &body).await {
        Ok(r) => r,
        Err(refused) => return refused,
    };
    let Ok(tokens) = resp.json::<GoogleTokenResponse>().await else {
        return error(StatusCode::BAD_GATEWAY, "unexpected response from Google");
    };
    let now = auth::now();
    match auth::check_id_token(&tokens.id_token, google, now) {
        Ok(email) => {
            let (token, expires_at) = google.issue_session(&email, now);
            tracing::info!(%email, "signed in with google");
            Json(json!({ "token": token, "email": email, "expires_at": expires_at }))
                .into_response()
        }
        Err(why) => {
            tracing::warn!(?why, "google sign-in refused");
            error(StatusCode::FORBIDDEN, &why.message())
        }
    }
}

#[derive(Deserialize)]
struct GrantResponse {
    access_token: String,
    expires_in: Option<f64>,
}

async fn deepgram_token(State(state): State<Arc<AppState>>, req: Request) -> Response {
    let device = req
        .extensions()
        .get::<Device>()
        .map(|d| d.0.clone())
        .unwrap_or_default();
    let Some(key) = &state.config.deepgram_api_key else {
        return not_configured("Deepgram is not configured on this server");
    };
    let ttl = state.config.deepgram_token_ttl;
    let resp = state
        .http
        .post(format!(
            "{}/v1/auth/grant",
            state.config.deepgram_url.trim_end_matches('/')
        ))
        .header(header::AUTHORIZATION, format!("Token {}", key.expose()))
        .json(&json!({ "ttl_seconds": ttl }))
        .timeout(Duration::from_secs(15))
        .send()
        .await;
    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(%device, error = %e, "deepgram grant unreachable");
            return error(StatusCode::BAD_GATEWAY, "Deepgram is unreachable");
        }
    };
    let status = resp.status();
    if status == reqwest::StatusCode::FORBIDDEN {
        tracing::error!(%device, %status, "deepgram refused to issue a token");
        return not_configured(
            "Deepgram refused to issue a token: the server's Deepgram key needs the Member role or higher",
        );
    }
    // An invalid key is 401, or 400 "Invalid credentials" on this route.
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::BAD_REQUEST {
        tracing::error!(%device, %status, "deepgram rejected the server key");
        return not_configured("Deepgram rejected the server's Deepgram key");
    }
    if !status.is_success() {
        tracing::warn!(%device, %status, "deepgram grant failed");
        return error(StatusCode::BAD_GATEWAY, "Deepgram could not issue a token");
    }
    match resp.json::<GrantResponse>().await {
        Ok(grant) => {
            tracing::info!(%device, ttl, "issued deepgram token");
            let expires_in = grant.expires_in.map(|s| s as u64).unwrap_or(ttl);
            Json(json!({ "token": grant.access_token, "expires_in": expires_in })).into_response()
        }
        Err(_) => error(StatusCode::BAD_GATEWAY, "unexpected response from Deepgram"),
    }
}

/// Result of checking one provider key.
#[derive(serde::Serialize)]
struct Check {
    ok: bool,
    message: String,
}

impl Check {
    fn ok(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: message.into(),
        }
    }
    fn fail(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
        }
    }
}

/// Checks that the server's provider keys work, for the app's "Test" button.
/// Free for both: Deepgram issues (and drops) a 30-second token, OpenRouter
/// reports the key's details. Always 200; each provider says ok or why not.
/// The markers set on this server; the app fills in the rest itself.
async fn meet_markers(State(state): State<Arc<AppState>>) -> Response {
    Json(&state.config.meet_markers).into_response()
}

async fn check_providers(State(state): State<Arc<AppState>>) -> Response {
    let (deepgram, openrouter) = tokio::join!(check_deepgram(&state), check_openrouter(&state));
    Json(json!({ "deepgram": deepgram, "openrouter": openrouter })).into_response()
}

async fn check_deepgram(state: &AppState) -> Check {
    let Some(key) = &state.config.deepgram_api_key else {
        return Check::fail("Deepgram is not configured on this server");
    };
    let resp = state
        .http
        .post(format!(
            "{}/v1/auth/grant",
            state.config.deepgram_url.trim_end_matches('/')
        ))
        .header(header::AUTHORIZATION, format!("Token {}", key.expose()))
        .json(&json!({ "ttl_seconds": 30 }))
        .timeout(Duration::from_secs(15))
        .send()
        .await;
    match resp.map(|r| r.status()) {
        Ok(s) if s.is_success() => Check::ok("Deepgram key works and can issue short-lived tokens"),
        // Deepgram answers an invalid key with 400 "Invalid credentials" on this route.
        Ok(s)
            if s == reqwest::StatusCode::UNAUTHORIZED || s == reqwest::StatusCode::BAD_REQUEST =>
        {
            Check::fail("Deepgram rejected the server's key")
        }
        Ok(s) if s == reqwest::StatusCode::FORBIDDEN => {
            Check::fail("The server's Deepgram key needs the Member role or higher to issue tokens")
        }
        Ok(s) => Check::fail(format!("Deepgram answered {s}")),
        Err(_) => Check::fail("Deepgram is unreachable from the server"),
    }
}

async fn check_openrouter(state: &AppState) -> Check {
    let Some(key) = &state.config.openrouter_api_key else {
        return Check::fail("OpenRouter is not configured on this server");
    };
    let resp = state
        .http
        .get(format!(
            "{}/key",
            state.config.openrouter_url.trim_end_matches('/')
        ))
        .bearer_auth(key.expose())
        .timeout(Duration::from_secs(15))
        .send()
        .await;
    let resp = match resp {
        Ok(r) => r,
        Err(_) => return Check::fail("OpenRouter is unreachable from the server"),
    };
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Check::fail("OpenRouter rejected the server's key");
    }
    if !status.is_success() {
        return Check::fail(format!("OpenRouter answered {status}"));
    }
    let remaining = resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v["data"]["limit_remaining"].as_f64());
    match remaining {
        Some(left) => Check::ok(format!(
            "OpenRouter key works (${left:.2} credit left on this key)"
        )),
        None => Check::ok("OpenRouter key works"),
    }
}

async fn chat_completions(State(state): State<Arc<AppState>>, req: Request) -> Response {
    let device = req
        .extensions()
        .get::<Device>()
        .map(|d| d.0.clone())
        .unwrap_or_default();
    let Some(key) = state.config.openrouter_api_key.clone() else {
        return not_configured("OpenRouter is not configured on this server");
    };
    let body = match axum::body::to_bytes(req.into_body(), MAX_CHAT_BODY).await {
        Ok(b) => b,
        Err(_) => return error(StatusCode::PAYLOAD_TOO_LARGE, "request body too large"),
    };
    // Only the body is forwarded: the client's headers (including its device
    // token) never reach OpenRouter.
    let resp = state
        .http
        .post(format!(
            "{}/chat/completions",
            state.config.openrouter_url.trim_end_matches('/')
        ))
        .bearer_auth(key.expose())
        .header(header::CONTENT_TYPE, "application/json")
        .header("X-Title", "Porridge")
        .body(body)
        .send()
        .await;
    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(%device, error = %e, "openrouter unreachable");
            return error(StatusCode::BAD_GATEWAY, "OpenRouter is unreachable");
        }
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    tracing::info!(%device, %status, "proxied chat completion");
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok())
        .unwrap_or_else(|| HeaderValue::from_static("application/json"));
    // Streamed through as it arrives, so server-sent events reach the app live.
    let mut out = Response::new(Body::from_stream(resp.bytes_stream()));
    *out.status_mut() = status;
    out.headers_mut().insert(header::CONTENT_TYPE, content_type);
    out.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn parses_devices_and_rejects_bad_hashes() {
        let h = "a".repeat(64);
        let devices = parse_devices(&format!("laptop:{h}, desk : {}", "B".repeat(64))).unwrap();
        assert_eq!(devices.get(&h).map(String::as_str), Some("laptop"));
        assert_eq!(
            devices.get(&"b".repeat(64)).map(String::as_str),
            Some("desk")
        );
        assert!(parse_devices("laptop").is_err());
        assert!(parse_devices("laptop:abc").is_err());
        assert!(parse_devices("").unwrap().is_empty());
    }

    #[test]
    fn config_defaults_and_ttl_bounds() {
        let cfg = Config::from_lookup(env(&[("DEEPGRAM_API_KEY", "  ")])).unwrap();
        assert!(
            cfg.deepgram_api_key.is_none(),
            "blank key counts as missing"
        );
        assert_eq!(cfg.deepgram_token_ttl, DEFAULT_DEEPGRAM_TOKEN_TTL);
        assert_eq!(cfg.openrouter_url, DEFAULT_OPENROUTER_URL);
        assert!(Config::from_lookup(env(&[("DEEPGRAM_TOKEN_TTL_SECONDS", "0")])).is_err());
        assert!(Config::from_lookup(env(&[("DEEPGRAM_TOKEN_TTL_SECONDS", "3601")])).is_err());
    }

    #[test]
    fn secrets_never_print() {
        let cfg = Config::from_lookup(env(&[("OPENROUTER_API_KEY", "sk-or-very-secret")])).unwrap();
        assert!(!format!("{cfg:?}").contains("very-secret"));
    }

    #[test]
    fn new_tokens_are_unique_and_hash_matches() {
        let (a, ha) = new_device_token();
        let (b, _) = new_device_token();
        assert_ne!(a, b);
        assert!(a.starts_with("pdt_") && a.len() == 68);
        assert_eq!(hash_token(&a), ha);
    }
}
