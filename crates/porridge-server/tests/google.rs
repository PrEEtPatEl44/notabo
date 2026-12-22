//! Sign in with Google against a mock Google token endpoint (no network).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{Form, Json, Router, http::StatusCode, routing::post};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use porridge_server::auth::{DEFAULT_GOOGLE_TOKEN_URL, GoogleSignIn, now};
use porridge_server::{CALENDAR_SCOPE, Config, Secret, app, hash_token};
use serde_json::{Value, json};

const CLIENT_ID: &str = "porridge-test.apps.googleusercontent.com";
const OWNER: &str = "owner@example.com";
const REDIRECT: &str = "http://127.0.0.1:53682";

async fn spawn(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

fn id_token(email: &str, verified: bool) -> String {
    let claims = json!({
        "iss": "https://accounts.google.com",
        "aud": CLIENT_ID,
        "exp": now() + 3600,
        "email": email,
        "email_verified": verified,
    });
    format!(
        "{}.{}.unsigned",
        B64.encode(br#"{"alg":"RS256"}"#),
        B64.encode(claims.to_string())
    )
}

/// Mock Google: code `good` signs in as OWNER, `stranger` as someone else,
/// `unverified` as OWNER with an unverified email; anything else is
/// invalid_grant. Records each form it receives.
async fn mock_google(seen: Arc<Mutex<Vec<HashMap<String, String>>>>) -> String {
    spawn(Router::new().route(
        "/token",
        post(move |Form(form): Form<HashMap<String, String>>| {
            let seen = seen.clone();
            async move {
                seen.lock().unwrap().push(form.clone());
                if form["grant_type"] == "refresh_token" {
                    return if form["refresh_token"] == "1//good" {
                        Ok(Json(
                            json!({ "access_token": "ya29.new", "expires_in": 3599 }),
                        ))
                    } else {
                        Err((
                            StatusCode::BAD_REQUEST,
                            Json(json!({ "error": "invalid_grant" })),
                        ))
                    };
                }
                if let Some(scope) = match form["code"].as_str() {
                    "calendar" => Some(CALENDAR_SCOPE),
                    "unticked" => Some("openid"),
                    _ => None,
                } {
                    return Ok(Json(json!({
                        "access_token": "ya29.x", "expires_in": 3599,
                        "refresh_token": "1//good", "scope": scope,
                    })));
                }
                let token = match form["code"].as_str() {
                    "good" => id_token(OWNER, true),
                    "stranger" => id_token("stranger@example.com", true),
                    "unverified" => id_token(OWNER, false),
                    _ => {
                        return Err((
                            StatusCode::BAD_REQUEST,
                            Json(json!({ "error": "invalid_grant" })),
                        ));
                    }
                };
                Ok(Json(json!({ "id_token": token, "access_token": "ya29.x" })))
            }
        }),
    ))
    .await
}

fn google(token_url: &str) -> GoogleSignIn {
    GoogleSignIn {
        client_id: CLIENT_ID.into(),
        client_secret: Secret::new("gcs-server-only"),
        allowed_emails: vec![OWNER.into()],
        session_secret: Secret::new("0123456789abcdef0123456789abcdef"),
        token_url: token_url.into(),
    }
}

fn config(google: Option<GoogleSignIn>) -> Config {
    Config {
        deepgram_api_key: None,
        openrouter_api_key: None,
        devices: HashMap::from([(hash_token("pdt_ci"), "ci".to_string())]),
        deepgram_url: "http://unused".into(),
        openrouter_url: "http://unused".into(),
        deepgram_token_ttl: 600,
        google,
        meet_markers: HashMap::new(),
    }
}

async fn sign_in(url: &str, code: &str, redirect: &str) -> (StatusCode, Value) {
    let resp = reqwest::Client::new()
        .post(format!("{url}/v1/auth/google"))
        .json(&json!({ "code": code, "code_verifier": "v".repeat(43), "redirect_uri": redirect }))
        .send()
        .await
        .unwrap();
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap();
    (status, resp.json().await.unwrap_or(Value::Null))
}

/// GET /v1/providers/check as `token`: 200 means the token is accepted.
async fn check_as(url: &str, token: &str) -> u16 {
    reqwest::Client::new()
        .get(format!("{url}/v1/providers/check"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn config_route_gives_the_client_id_only() {
    let url = spawn(app(config(Some(google(DEFAULT_GOOGLE_TOKEN_URL))))).await;
    let body: Value = reqwest::get(format!("{url}/v1/auth/config"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(body, json!({ "google_client_id": CLIENT_ID }));

    let off = spawn(app(config(None))).await;
    let resp = reqwest::get(format!("{off}/v1/auth/config")).await.unwrap();
    assert_eq!(resp.status(), 503);
}

#[tokio::test]
async fn owner_signs_in_and_the_session_works() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let g = mock_google(seen.clone()).await;
    let url = spawn(app(config(Some(google(&format!("{g}/token")))))).await;

    let (status, body) = sign_in(&url, "good", REDIRECT).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["email"], OWNER);
    let token = body["token"].as_str().unwrap();
    assert!(token.starts_with("pss_"));
    assert!(body["expires_at"].as_u64().unwrap() > now() + 29 * 24 * 3600);

    // The server, not the app, sent the client secret and the PKCE verifier.
    let form = seen.lock().unwrap()[0].clone();
    assert_eq!(form["client_secret"], "gcs-server-only");
    assert_eq!(form["client_id"], CLIENT_ID);
    assert_eq!(form["code_verifier"], "v".repeat(43));
    assert_eq!(form["redirect_uri"], REDIRECT);
    assert_eq!(form["grant_type"], "authorization_code");

    assert_eq!(check_as(&url, token).await, 200);
    // Device tokens keep working alongside sessions.
    assert_eq!(check_as(&url, "pdt_ci").await, 200);
}

#[tokio::test]
async fn refused_sign_ins() {
    let g = mock_google(Arc::default()).await;
    let url = spawn(app(config(Some(google(&format!("{g}/token")))))).await;

    let (status, body) = sign_in(&url, "stranger", REDIRECT).await;
    assert_eq!(status, 403);
    assert!(
        body["error"].as_str().unwrap().contains("isn't allowed"),
        "{body}"
    );

    let (status, body) = sign_in(&url, "unverified", REDIRECT).await;
    assert_eq!(status, 403);
    assert!(
        body["error"].as_str().unwrap().contains("verified"),
        "{body}"
    );

    let (status, _) = sign_in(&url, "expired-code", REDIRECT).await;
    assert_eq!(status, 400);

    let (status, _) = sign_in(&url, "good", "https://evil.example/cb").await;
    assert_eq!(status, 400, "non-loopback redirects are refused");
}

#[tokio::test]
async fn sessions_are_revoked_by_the_allowlist_and_secret() {
    let g = mock_google(Arc::default()).await;
    let token_url = format!("{g}/token");
    let url = spawn(app(config(Some(google(&token_url))))).await;
    let (_, body) = sign_in(&url, "good", REDIRECT).await;
    let token = body["token"].as_str().unwrap().to_string();

    // Same session against a server whose allowlist no longer has the owner.
    let mut removed = google(&token_url);
    removed.allowed_emails = vec!["someone-else@example.com".into()];
    let url2 = spawn(app(config(Some(removed)))).await;
    assert_eq!(check_as(&url2, &token).await, 401);

    // ...and against one whose session secret was rotated.
    let mut rotated = google(&token_url);
    rotated.session_secret = Secret::new("fedcba9876543210fedcba9876543210");
    let url3 = spawn(app(config(Some(rotated)))).await;
    assert_eq!(check_as(&url3, &token).await, 401);

    // A server without Google sign-in ignores sessions entirely.
    let url4 = spawn(app(config(None))).await;
    let resp = reqwest::Client::new()
        .get(format!("{url4}/v1/providers/check"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["code"], "signed_out");
}

/// POST /v1/calendar/google/{route} as the test device, or signed out.
async fn calendar(url: &str, route: &str, signed_in: bool, body: Value) -> (u16, Value) {
    let mut req = reqwest::Client::new()
        .post(format!("{url}/v1/calendar/google/{route}"))
        .json(&body);
    if signed_in {
        req = req.bearer_auth("pdt_ci");
    }
    let resp = req.send().await.unwrap();
    (
        resp.status().as_u16(),
        resp.json().await.unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn calendar_tokens_go_through_the_server() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let g = mock_google(seen.clone()).await;
    let url = spawn(app(config(Some(google(&format!("{g}/token")))))).await;
    let grant = |code: &str| json!({ "code": code, "code_verifier": "v".repeat(43), "redirect_uri": REDIRECT });

    // Only for people signed in to this server.
    let (status, _) = calendar(&url, "connect", false, grant("calendar")).await;
    assert_eq!(status, 401);
    let (status, _) = calendar(&url, "token", false, json!({ "refresh_token": "1//good" })).await;
    assert_eq!(status, 401);
    assert!(seen.lock().unwrap().is_empty(), "Google wasn't asked");

    let (status, body) = calendar(&url, "connect", true, grant("calendar")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["refresh_token"], "1//good");
    let (status, body) = calendar(&url, "token", true, json!({ "refresh_token": "1//good" })).await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({ "access_token": "ya29.new", "expires_in": 3599 })
    );
    for form in seen.lock().unwrap().iter() {
        assert_eq!(form["client_secret"], "gcs-server-only", "added here");
    }

    // Removed access, and a consent page with the calendar left unticked.
    let (status, body) = calendar(&url, "token", true, json!({ "refresh_token": "1//old" })).await;
    assert_eq!(
        (status, &body["code"]),
        (409, &json!("calendar_disconnected"))
    );
    let (status, body) = calendar(&url, "connect", true, grant("unticked")).await;
    assert_eq!(status, 403);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("tick the calendar")
    );

    let mut elsewhere = grant("calendar");
    elsewhere["redirect_uri"] = json!("https://evil.example/cb");
    let (status, _) = calendar(&url, "connect", true, elsewhere).await;
    assert_eq!(status, 400);
}
