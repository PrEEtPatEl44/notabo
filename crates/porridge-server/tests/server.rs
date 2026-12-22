//! porridge-server against mock Deepgram and OpenRouter (no network).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Json, Router,
    body::{Body, Bytes},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::post,
};
use porridge_server::{Config, Secret, app, hash_token};
use serde_json::{Value, json};

const DEVICE: &str = "pdt_test_device";

/// What the mock upstreams saw.
#[derive(Default)]
struct Seen {
    auth: Vec<String>,
    bodies: Vec<String>,
    all_headers: Vec<Vec<String>>,
}

async fn spawn(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

/// Mock Deepgram: `/v1/auth/grant` answers with `status`.
async fn mock_deepgram(status: StatusCode, seen: Arc<Mutex<Seen>>) -> String {
    spawn(Router::new().route(
        "/v1/auth/grant",
        post(move |headers: HeaderMap, body: String| {
            let seen = seen.clone();
            async move {
                let mut s = seen.lock().unwrap();
                s.auth
                    .push(headers["authorization"].to_str().unwrap().to_string());
                s.bodies.push(body);
                if status.is_success() {
                    Ok(Json(
                        json!({ "access_token": "dg-jwt", "expires_in": 600.0 }),
                    ))
                } else {
                    Err(status)
                }
            }
        }),
    ))
    .await
}

/// Mock OpenRouter: streams three SSE chunks with a pause between them.
async fn mock_openrouter(seen: Arc<Mutex<Seen>>) -> String {
    spawn(Router::new().route(
        "/chat/completions",
        post(move |headers: HeaderMap, body: String| {
            let seen = seen.clone();
            async move {
                {
                    let mut s = seen.lock().unwrap();
                    s.auth
                        .push(headers["authorization"].to_str().unwrap().to_string());
                    s.bodies.push(body);
                    s.all_headers
                        .push(headers.keys().map(|k| k.to_string()).collect());
                }
                let chunks = async_stream(vec![
                    "data: {\"a\":1}\n\n",
                    "data: {\"a\":2}\n\n",
                    "data: [DONE]\n\n",
                ]);
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from_stream(chunks))
                    .unwrap()
            }
        }),
    ))
    .await
}

fn async_stream(
    parts: Vec<&'static str>,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> {
    futures_util::stream::unfold(parts.into_iter(), |mut it| async move {
        let next = it.next()?;
        tokio::time::sleep(Duration::from_millis(50)).await;
        Some((Ok(Bytes::from_static(next.as_bytes())), it))
    })
}

fn config(deepgram_url: &str, openrouter_url: &str) -> Config {
    Config {
        deepgram_api_key: Some(Secret::new("dg-server-key")),
        openrouter_api_key: Some(Secret::new("or-server-key")),
        devices: HashMap::from([(hash_token(DEVICE), "laptop".to_string())]),
        deepgram_url: deepgram_url.into(),
        openrouter_url: openrouter_url.into(),
        deepgram_token_ttl: 600,
        google: None,
        meet_markers: HashMap::new(),
    }
}

async fn server(cfg: Config) -> String {
    spawn(app(cfg)).await
}

#[tokio::test]
async fn healthz_needs_no_auth() {
    let url = server(config("http://unused", "http://unused")).await;
    let resp = reqwest::get(format!("{url}/healthz")).await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "ok");
}

#[tokio::test]
async fn token_route_requires_a_known_device() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let dg = mock_deepgram(StatusCode::OK, seen.clone()).await;
    let url = server(config(&dg, "http://unused")).await;
    let client = reqwest::Client::new();
    let endpoint = format!("{url}/v1/stt/deepgram/token");

    assert_eq!(client.post(&endpoint).send().await.unwrap().status(), 401);
    let wrong = client
        .post(&endpoint)
        .bearer_auth("pdt_nope")
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 401);
    assert!(
        seen.lock().unwrap().auth.is_empty(),
        "Deepgram never called without a valid device"
    );
}

#[tokio::test]
async fn issues_deepgram_token_with_server_key() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let dg = mock_deepgram(StatusCode::OK, seen.clone()).await;
    let url = server(config(&dg, "http://unused")).await;

    let resp = reqwest::Client::new()
        .post(format!("{url}/v1/stt/deepgram/token"))
        .bearer_auth(DEVICE)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body, json!({ "token": "dg-jwt", "expires_in": 600 }));
    assert!(!body.to_string().contains("dg-server-key"));

    let s = seen.lock().unwrap();
    assert_eq!(s.auth, vec!["Token dg-server-key"]);
    let sent: Value = serde_json::from_str(&s.bodies[0]).unwrap();
    assert_eq!(sent, json!({ "ttl_seconds": 600 }));
}

#[tokio::test]
async fn deepgram_key_without_member_role_is_explained() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let dg = mock_deepgram(StatusCode::FORBIDDEN, seen).await;
    let url = server(config(&dg, "http://unused")).await;
    let resp = reqwest::Client::new()
        .post(format!("{url}/v1/stt/deepgram/token"))
        .bearer_auth(DEVICE)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 503);
    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].as_str().unwrap().contains("Member role"));
    assert_eq!(
        body["code"], "not_configured",
        "clients must not retry this"
    );
}

#[tokio::test]
async fn unconfigured_provider_is_503() {
    let mut cfg = config("http://unused", "http://unused");
    cfg.deepgram_api_key = None;
    cfg.openrouter_api_key = None;
    let url = server(cfg).await;
    let client = reqwest::Client::new();
    for path in ["/v1/stt/deepgram/token", "/v1/llm/chat/completions"] {
        let resp = client
            .post(format!("{url}{path}"))
            .bearer_auth(DEVICE)
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 503, "{path}");
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["code"], "not_configured", "{path}");
    }
}

#[tokio::test]
async fn chat_is_proxied_and_streamed_with_server_key_only() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let or = mock_openrouter(seen.clone()).await;
    let url = server(config("http://unused", &or)).await;

    let request = json!({ "model": "some/model", "stream": true, "messages": [{ "role": "user", "content": "hi" }] });
    let mut resp = reqwest::Client::new()
        .post(format!("{url}/v1/llm/chat/completions"))
        .bearer_auth(DEVICE)
        .header("x-custom-client-header", "should-not-leak")
        .json(&request)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "text/event-stream");

    // Chunks arrive one by one (streamed), not as a single buffered body.
    let mut chunks = Vec::new();
    while let Some(chunk) = resp.chunk().await.unwrap() {
        chunks.push(String::from_utf8(chunk.to_vec()).unwrap());
    }
    assert!(
        chunks.len() >= 3,
        "expected streamed chunks, got {chunks:?}"
    );
    assert_eq!(
        chunks.concat(),
        "data: {\"a\":1}\n\ndata: {\"a\":2}\n\ndata: [DONE]\n\n"
    );

    let s = seen.lock().unwrap();
    assert_eq!(
        s.auth,
        vec!["Bearer or-server-key"],
        "device token replaced by the server key"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&s.bodies[0]).unwrap(),
        request
    );
    assert!(
        !s.all_headers[0]
            .iter()
            .any(|h| h == "x-custom-client-header")
    );
}

#[tokio::test]
async fn upstream_errors_pass_through_with_status() {
    let or = spawn(Router::new().route(
        "/chat/completions",
        post(|| async {
            (
                StatusCode::PAYMENT_REQUIRED,
                Json(json!({ "error": { "message": "no credits" } })),
            )
        }),
    ))
    .await;
    let url = server(config("http://unused", &or)).await;
    let resp = reqwest::Client::new()
        .post(format!("{url}/v1/llm/chat/completions"))
        .bearer_auth(DEVICE)
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 402);
    assert!(resp.text().await.unwrap().contains("no credits"));
}

/// Mock OpenRouter `/key`: answers `status`, with credit left when 200.
async fn mock_openrouter_key(status: StatusCode, seen: Arc<Mutex<Seen>>) -> String {
    spawn(Router::new().route(
        "/key",
        axum::routing::get(move |headers: HeaderMap| {
            let seen = seen.clone();
            async move {
                seen.lock()
                    .unwrap()
                    .auth
                    .push(headers["authorization"].to_str().unwrap().to_string());
                if status.is_success() {
                    Ok(Json(
                        json!({ "data": { "limit_remaining": 4.5, "label": "x" } }),
                    ))
                } else {
                    Err(status)
                }
            }
        }),
    ))
    .await
}

async fn check(url: &str, device: Option<&str>) -> (StatusCode, Value) {
    let mut req = reqwest::Client::new().get(format!("{url}/v1/providers/check"));
    if let Some(d) = device {
        req = req.bearer_auth(d);
    }
    let resp = req.send().await.unwrap();
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap();
    (status, resp.json().await.unwrap_or(Value::Null))
}

#[tokio::test]
async fn provider_check_reports_both_keys_working() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let dg = mock_deepgram(StatusCode::OK, seen.clone()).await;
    let or = mock_openrouter_key(StatusCode::OK, seen.clone()).await;
    let url = server(config(&dg, &or)).await;

    let (status, body) = check(&url, Some(DEVICE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["deepgram"]["ok"], true, "{body}");
    assert_eq!(body["openrouter"]["ok"], true, "{body}");
    assert!(
        body["openrouter"]["message"]
            .as_str()
            .unwrap()
            .contains("$4.50")
    );

    let s = seen.lock().unwrap();
    assert!(s.auth.contains(&"Token dg-server-key".to_string()));
    assert!(s.auth.contains(&"Bearer or-server-key".to_string()));
    assert!(
        s.bodies.iter().any(|b| b.contains("\"ttl_seconds\":30")),
        "the check uses a short token"
    );
    // The response never contains the keys or the issued token.
    let text = body.to_string();
    assert!(!text.contains("dg-server-key") && !text.contains("or-server-key"));
    assert!(!text.contains("dg-jwt"));
}

#[tokio::test]
async fn provider_check_explains_each_failure() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let dg = mock_deepgram(StatusCode::FORBIDDEN, seen.clone()).await;
    let or = mock_openrouter_key(StatusCode::UNAUTHORIZED, seen.clone()).await;
    let url = server(config(&dg, &or)).await;

    let (status, body) = check(&url, Some(DEVICE)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["deepgram"]["ok"], false);
    assert!(
        body["deepgram"]["message"]
            .as_str()
            .unwrap()
            .contains("Member role")
    );
    assert_eq!(body["openrouter"]["ok"], false);
    assert!(
        body["openrouter"]["message"]
            .as_str()
            .unwrap()
            .contains("rejected")
    );

    // Missing keys and unreachable upstreams are reported, not errors.
    let mut cfg = config("http://127.0.0.1:9", "http://127.0.0.1:9");
    cfg.openrouter_api_key = None;
    let url = server(cfg).await;
    let (_, body) = check(&url, Some(DEVICE)).await;
    assert!(
        body["deepgram"]["message"]
            .as_str()
            .unwrap()
            .contains("unreachable")
    );
    assert!(
        body["openrouter"]["message"]
            .as_str()
            .unwrap()
            .contains("not configured")
    );
}

#[tokio::test]
async fn provider_check_requires_a_known_device() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let dg = mock_deepgram(StatusCode::OK, seen.clone()).await;
    let url = server(config(&dg, &dg)).await;
    assert_eq!(check(&url, None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        check(&url, Some("pdt_wrong")).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert!(
        seen.lock().unwrap().auth.is_empty(),
        "no upstream call without auth"
    );
}

#[tokio::test]
async fn invalid_deepgram_key_is_not_configured() {
    // Deepgram answers 400 "Invalid credentials" for a bad key on /v1/auth/grant.
    let seen = Arc::new(Mutex::new(Seen::default()));
    let dg = mock_deepgram(StatusCode::BAD_REQUEST, seen.clone()).await;
    let url = server(config(&dg, &dg)).await;
    let resp = reqwest::Client::new()
        .post(format!("{url}/v1/stt/deepgram/token"))
        .bearer_auth(DEVICE)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 503);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["code"], "not_configured");
    assert!(body["error"].as_str().unwrap().contains("rejected"));
    let (_, body) = check(&url, Some(DEVICE)).await;
    assert!(
        body["deepgram"]["message"]
            .as_str()
            .unwrap()
            .contains("rejected")
    );
}

#[tokio::test]
async fn meet_markers_are_only_what_this_server_sets() {
    let ask = |raw: &'static str, device: &'static str| async move {
        let get = move |k: &str| (k == "PORRIDGE_MEET_MARKERS").then(|| raw.to_string());
        let url = server(Config {
            meet_markers: Config::from_lookup(get).unwrap().meet_markers,
            ..config("", "")
        })
        .await;
        let resp = reqwest::Client::new()
            .get(format!("{url}/v1/meet/markers"))
            .bearer_auth(device)
            .send()
            .await
            .unwrap();
        (resp.status().as_u16(), resp.text().await.unwrap())
    };
    let ok = |body: &str| (200, body.to_string());
    assert_eq!(ask("", DEVICE).await, ok("{}"));
    let new = r#"{"talking":"new"}"#;
    assert_eq!(ask(new, DEVICE).await, ok(new));
    assert_eq!(ask("not json", DEVICE).await, ok("{}"), "doesn't stop it");
    assert_eq!(ask(r#"{"tile":""}"#, DEVICE).await, ok("{}"));
    assert_eq!(ask(new, "pdt_wrong").await.0, 401);
}
