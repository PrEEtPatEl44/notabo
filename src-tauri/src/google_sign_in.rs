//! Sign in with Google, desktop side (OAuth 2.0 for native apps, RFC 8252).
//!
//! 1. Ask the Porridge server which Google client to use (`/v1/auth/config`).
//! 2. Listen on a random 127.0.0.1 port and open Google's consent page in the
//!    system browser with a PKCE challenge (Google refuses embedded webviews).
//! 3. Google redirects the browser back to the listener with a code.
//! 4. Hand the code and the PKCE verifier to the server, which holds the
//!    client secret, finishes the exchange, and returns a session token.
//!
//! The session token goes to the Keychain (see `commands`). Codes, verifiers
//! and tokens are never logged.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// How long to wait for the user to finish in the browser.
const BROWSER_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SignedIn {
    pub token: String,
    pub email: String,
}

#[derive(Deserialize)]
struct AuthConfig {
    google_client_id: String,
}

#[derive(Deserialize)]
struct ServerError {
    error: String,
}

fn random_b64(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("OS random number generator");
    B64.encode(buf)
}

/// PKCE (RFC 7636): a random verifier and its S256 challenge.
fn pkce() -> (String, String) {
    let verifier = random_b64(32);
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// The server's error message, or a fallback for `status`.
pub async fn server_error(resp: reqwest::Response) -> String {
    let status = resp.status();
    match resp.json::<ServerError>().await {
        Ok(e) => e.error,
        Err(_) => format!("The server answered {status}"),
    }
}

/// What the user agreed to in the browser, for the server to trade for tokens.
#[derive(Debug, Serialize)]
pub struct Grant {
    code: String,
    code_verifier: String,
    redirect_uri: String,
}

pub fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())
}

/// Runs the whole sign-in. `open_browser` opens a URL in the system browser
/// (tests pass a stand-in that plays the browser).
pub async fn sign_in(
    server_url: &str,
    open_browser: impl FnOnce(&str) -> Result<(), String>,
) -> Result<SignedIn, String> {
    let server = server_url.trim_end_matches('/');
    let http = http()?;
    let ask = [("scope", "openid email"), ("prompt", "select_account")];
    let grant = authorize(&http, server, &ask, open_browser).await?;
    let resp = http
        .post(format!("{server}/v1/auth/google"))
        .json(&grant)
        .send()
        .await
        .map_err(|_| "The server stopped answering".to_string())?;
    if !resp.status().is_success() {
        return Err(server_error(resp).await);
    }
    resp.json::<SignedIn>()
        .await
        .map_err(|_| "Unexpected answer from the server".to_string())
}

/// Asks the user for `ask` (the scope and how to prompt) on Google's page in
/// the browser and waits for the answer.
pub async fn authorize(
    http: &reqwest::Client,
    server: &str,
    ask: &[(&str, &str)],
    open_browser: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Grant, String> {
    let resp = http
        .get(format!("{server}/v1/auth/config"))
        .send()
        .await
        .map_err(|_| format!("The server at {server} is unreachable"))?;
    let client_id = match resp.status().as_u16() {
        200 => {
            resp.json::<AuthConfig>()
                .await
                .map_err(|_| "Unexpected answer from the server".to_string())?
                .google_client_id
        }
        404 => {
            return Err("The server is too old for Google sign-in. Update porridge-server.".into());
        }
        _ => return Err(server_error(resp).await),
    };

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Couldn't listen for Google's answer: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}");
    let (verifier, challenge) = pkce();
    let state = random_b64(16);
    let mut auth_url = reqwest::Url::parse_with_params(
        GOOGLE_AUTH_URL,
        &[
            ("client_id", client_id.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("response_type", "code"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", state.as_str()),
        ],
    )
    .map_err(|e| e.to_string())?;

    auth_url.query_pairs_mut().extend_pairs(ask);

    open_browser(auth_url.as_str())?;

    let code = tokio::time::timeout(BROWSER_TIMEOUT, wait_for_code(&listener, &state))
        .await
        .map_err(|_| "Sign-in timed out. Try again.".to_string())??;

    Ok(Grant {
        code,
        code_verifier: verifier,
        redirect_uri,
    })
}

/// Serves the loopback redirect until Google's answer arrives. Other requests
/// (a favicon, a stray tab) get a 404 and are ignored.
async fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let Some(target) = read_request_target(&mut stream).await else {
            continue;
        };
        let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
            respond(&mut stream, 400, "Bad request").await;
            continue;
        };
        let param = |name: &str| {
            url.query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let (code, error) = (param("code"), param("error"));
        if code.is_none() && error.is_none() {
            respond(&mut stream, 404, "Not found").await;
            continue;
        }
        if param("state").as_deref() != Some(state) {
            respond(
                &mut stream,
                400,
                "This sign-in link doesn't match. Start again from Porridge.",
            )
            .await;
            return Err("Sign-in was interrupted (state mismatch). Try again.".into());
        }
        if let Some(error) = error {
            respond(
                &mut stream,
                200,
                "Sign-in cancelled. You can close this tab.",
            )
            .await;
            return Err(if error == "access_denied" {
                "Sign-in was cancelled".into()
            } else {
                format!("Google refused the sign-in ({error})")
            });
        }
        respond(
            &mut stream,
            200,
            "All set. You can close this tab and return to Porridge.",
        )
        .await;
        return Ok(code.unwrap_or_default());
    }
}

/// The request target of an HTTP request (`/?code=…`), from its first line.
async fn read_request_target(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut chunk))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf);
    let mut parts = head.lines().next()?.split_whitespace();
    (parts.next()? == "GET").then(|| parts.next().map(str::to_string))?
}

async fn respond(stream: &mut TcpStream, status: u16, message: &str) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Porridge</title>\
         <body style=\"font:16px system-ui;margin:20vh auto;max-width:28em;text-align:center\">\
         <p>{message}</p></body>"
    );
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::StatusCode, routing::get, routing::post};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    /// A stand-in porridge-server: client ID `cid`, and `/v1/auth/google`
    /// accepts code `good` when the verifier matches the challenge the
    /// "browser" saw.
    async fn mock_server(seen: Arc<Mutex<Option<Value>>>) -> String {
        let router = Router::new()
            .route(
                "/v1/auth/config",
                get(|| async { Json(json!({ "google_client_id": "cid" })) }),
            )
            .route(
                "/v1/auth/google",
                post(move |Json(body): Json<Value>| {
                    let seen = seen.clone();
                    async move {
                        *seen.lock().unwrap() = Some(body.clone());
                        if body["code"] == "good" {
                            Ok(Json(json!({
                                "token": "pss_session",
                                "email": "owner@example.com",
                                "expires_at": 1
                            })))
                        } else {
                            Err((
                                StatusCode::FORBIDDEN,
                                Json(json!({ "error": "x@example.com isn't allowed to use this Porridge server" })),
                            ))
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    }

    fn query(url: &str, key: &str) -> String {
        reqwest::Url::parse(url)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == key)
            .unwrap()
            .1
            .into_owned()
    }

    /// Plays the browser: checks the consent URL, then follows Google's
    /// redirect back to the app with `code` (after a stray favicon request).
    fn browser(
        code: &'static str,
        tamper_state: bool,
        saw: Arc<Mutex<String>>,
    ) -> impl FnOnce(&str) -> Result<(), String> {
        move |auth_url: &str| {
            *saw.lock().unwrap() = auth_url.to_string();
            let redirect = query(auth_url, "redirect_uri");
            let state = if tamper_state {
                "forged".to_string()
            } else {
                query(auth_url, "state")
            };
            tokio::spawn(async move {
                let c = reqwest::Client::new();
                let fav = c
                    .get(format!("{redirect}/favicon.ico"))
                    .send()
                    .await
                    .unwrap();
                assert_eq!(fav.status(), 404);
                let page = c
                    .get(format!("{redirect}/?state={state}&code={code}&scope=email"))
                    .send()
                    .await
                    .unwrap()
                    .text()
                    .await
                    .unwrap();
                assert!(page.contains("Porridge"));
            });
            Ok(())
        }
    }

    #[tokio::test]
    async fn signs_in_through_the_browser() {
        let seen = Arc::new(Mutex::new(None));
        let server = mock_server(seen.clone()).await;
        let saw = Arc::new(Mutex::new(String::new()));
        let got = sign_in(&format!("{server}/"), browser("good", false, saw.clone()))
            .await
            .unwrap();
        assert_eq!(
            got,
            SignedIn {
                token: "pss_session".into(),
                email: "owner@example.com".into()
            }
        );

        let auth_url = saw.lock().unwrap().clone();
        assert!(auth_url.starts_with(GOOGLE_AUTH_URL));
        assert_eq!(query(&auth_url, "client_id"), "cid");
        assert_eq!(query(&auth_url, "code_challenge_method"), "S256");
        assert!(query(&auth_url, "redirect_uri").starts_with("http://127.0.0.1:"));
        assert!(!auth_url.contains("client_secret"));

        // The server got the verifier matching the challenge the browser saw.
        let body = seen.lock().unwrap().clone().unwrap();
        let verifier = body["code_verifier"].as_str().unwrap();
        assert_eq!(
            B64.encode(Sha256::digest(verifier.as_bytes())),
            query(&auth_url, "code_challenge")
        );
        assert_eq!(
            body["redirect_uri"],
            query(&auth_url, "redirect_uri").as_str()
        );
    }

    #[tokio::test]
    async fn shows_the_servers_refusal() {
        let server = mock_server(Arc::default()).await;
        let err = sign_in(&server, browser("stranger", false, Arc::default()))
            .await
            .unwrap_err();
        assert!(err.contains("isn't allowed"), "{err}");
    }

    #[tokio::test]
    async fn rejects_a_forged_state() {
        let server = mock_server(Arc::default()).await;
        let err = sign_in(&server, browser("good", true, Arc::default()))
            .await
            .unwrap_err();
        assert!(err.contains("state mismatch"), "{err}");
    }

    #[tokio::test]
    async fn server_without_google_sign_in() {
        let router = Router::new().route(
            "/v1/auth/config",
            get(|| async {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "Sign in with Google is not set up on this server" })),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let err = sign_in(&url, |_| panic!("no browser without a client ID"))
            .await
            .unwrap_err();
        assert!(err.contains("not set up"), "{err}");
    }
}
