//! Deepgram provider against a local mock WebSocket server (no network).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use porridge_core::Channel;
use porridge_stt::{
    SttError, SttProvider,
    deepgram::{DeepgramConfig, DeepgramProvider},
};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::{
    Message,
    handshake::server::{ErrorResponse, Request, Response},
    http::StatusCode,
};

fn final_result(start: f64, duration: f64, text: &str) -> String {
    format!(
        r#"{{"type":"Results","is_final":true,"start":{start},"duration":{duration},
            "channel":{{"alternatives":[{{"transcript":"{text}","words":[]}}]}}}}"#
    )
}

fn config(addr: std::net::SocketAddr) -> DeepgramConfig {
    let mut cfg = DeepgramConfig::new("test-key");
    cfg.url = format!("ws://{addr}/v1/listen");
    cfg.reconnect_backoff = vec![Duration::from_millis(20); 3];
    cfg
}

/// First connection: confirms the first 0.5 s, then drops mid-stream.
/// Second connection: must receive the unconfirmed audio again, and its
/// timestamps must be offset by the confirmed 0.5 s.
#[tokio::test]
async fn reconnects_and_replays_unconfirmed_audio() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let second_conn_bytes = Arc::new(Mutex::new(0usize));
    let counted = second_conn_bytes.clone();

    tokio::spawn(async move {
        // Connection 1
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let mut received = 0usize;
        while received < 32_000 {
            // 1 s of audio (16 kHz * 2 bytes)
            if let Some(Ok(Message::Binary(b))) = ws.next().await {
                received += b.len();
            }
        }
        ws.send(Message::Text(final_result(0.0, 0.5, "first part").into()))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(ws); // abrupt drop, no close frame

        // Connection 2
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        loop {
            match ws.next().await {
                Some(Ok(Message::Binary(b))) => *counted.lock().unwrap() += b.len(),
                Some(Ok(Message::Text(t))) if t.contains("CloseStream") => {
                    ws.send(Message::Text(final_result(0.0, 1.0, "second part").into()))
                        .await
                        .unwrap();
                    ws.close(None).await.unwrap();
                    break;
                }
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    });

    let provider = DeepgramProvider::new(config(addr));
    let (audio, mut events) = provider.start_stream(Channel::Mic).await.unwrap();
    // 1 s of audio, then 0.5 s more after the drop.
    for _ in 0..10 {
        audio.send(vec![0i16; 1_600]).await.unwrap();
    }
    // Wait for connection 1's result instead of sleeping. Wherever the next
    // 0.5 s lands (old socket, offline buffer, new socket), connection 2 must
    // end up with exactly the unconfirmed 1 s.
    let first = tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    for _ in 0..5 {
        audio.send(vec![0i16; 1_600]).await.unwrap();
    }
    drop(audio);

    let mut got = vec![first];
    while let Some(e) = tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .unwrap()
    {
        got.push(e.unwrap());
    }
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!((got[0].text.as_str(), got[0].start_ms), ("first part", 0));
    // Second connection's timeline starts at the first unconfirmed sample (0.5 s).
    assert_eq!(
        (got[1].text.as_str(), got[1].start_ms, got[1].end_ms),
        ("second part", 500, 1_500)
    );
    // Replayed 0.5 s unconfirmed + 0.5 s new = 1 s = 32,000 bytes.
    assert_eq!(*second_conn_bytes.lock().unwrap(), 32_000);
}

#[tokio::test]
async fn rejected_key_is_fatal_not_retried() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let reject = |_: &Request, _: Response| -> Result<Response, ErrorResponse> {
            let mut resp = ErrorResponse::new(None);
            *resp.status_mut() = StatusCode::UNAUTHORIZED;
            Err(resp)
        };
        let _ = tokio_tungstenite::accept_hdr_async(tcp, reject).await;
    });

    let provider = DeepgramProvider::new(config(addr));
    let (_audio, mut events) = provider.start_stream(Channel::Mic).await.unwrap();
    let first = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .unwrap();
    assert!(
        matches!(first, Some(Err(SttError::NotConfigured(_)))),
        "{first:?}"
    );
}

/// A long meeting with many short blips must keep going: each connection that
/// delivered results resets the failure count (3 retries allowed here, 8 drops).
#[tokio::test]
async fn recovered_drops_never_exhaust_retries() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    const DROPS: usize = 8;
    tokio::spawn(async move {
        for i in 0..=DROPS {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            // Wait for some audio, answer with one final, then drop (except last).
            while let Some(Ok(m)) = ws.next().await {
                if matches!(m, Message::Binary(_)) {
                    break;
                }
            }
            ws.send(Message::Text(
                final_result(0.0, 0.1, &format!("part {i}")).into(),
            ))
            .await
            .unwrap();
            if i < DROPS {
                tokio::time::sleep(Duration::from_millis(20)).await;
                drop(ws);
            } else {
                while let Some(Ok(m)) = ws.next().await {
                    if matches!(&m, Message::Text(t) if t.contains("CloseStream")) {
                        let _ = ws.close(None).await;
                        break;
                    }
                }
            }
        }
    });

    let provider = DeepgramProvider::new(config(addr));
    let (audio, mut events) = provider.start_stream(Channel::Mic).await.unwrap();
    let feeder = tokio::spawn(async move {
        for _ in 0..200 {
            if audio.send(vec![0i16; 160]).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });

    let mut texts = Vec::new();
    while let Some(e) = tokio::time::timeout(Duration::from_secs(15), events.recv())
        .await
        .unwrap()
    {
        texts.push(e.expect("no give-up error expected").text);
    }
    feeder.await.unwrap();
    assert_eq!(texts.len(), DROPS + 1, "{texts:?}");
    assert_eq!(texts.last().unwrap(), &format!("part {DROPS}"));
}

/// A server that accepts and immediately drops, never sending results, must
/// not be retried forever.
#[tokio::test]
async fn accept_then_drop_gives_up() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            if let Ok(ws) = tokio_tungstenite::accept_async(tcp).await {
                drop(ws);
            }
        }
    });

    let provider = DeepgramProvider::new(config(addr));
    let (audio, mut events) = provider.start_stream(Channel::Mic).await.unwrap();
    let _keep = tokio::spawn(async move {
        loop {
            if audio.send(vec![0i16; 160]).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let first = tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .unwrap();
    assert!(
        matches!(first, Some(Err(SttError::Connection(_)))),
        "{first:?}"
    );
}

// ---------- short-lived tokens ----------

use async_trait::async_trait;
use porridge_stt::token::TokenSource;

/// Hands out `t1`, `t2`, ... and records whether a refresh was forced.
#[derive(Default)]
struct CountingTokens {
    calls: Mutex<Vec<bool>>,
}

#[async_trait]
impl TokenSource for CountingTokens {
    async fn token(&self, force_refresh: bool) -> Result<String, SttError> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(force_refresh);
        Ok(format!("t{}", calls.len()))
    }
}

/// Accepts one connection, recording its Authorization header; rejects it
/// with `reject` if given.
async fn accept_recording(
    listener: &TcpListener,
    headers: &Arc<Mutex<Vec<String>>>,
    reject: Option<StatusCode>,
) -> Option<tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>> {
    let (tcp, _) = listener.accept().await.unwrap();
    let headers = headers.clone();
    let callback = move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let auth = req
            .headers()
            .get("authorization")
            .map(|v| v.to_str().unwrap().to_string());
        headers.lock().unwrap().push(auth.unwrap_or_default());
        match reject {
            Some(status) => {
                let mut err = ErrorResponse::new(None);
                *err.status_mut() = status;
                Err(err)
            }
            None => Ok(resp),
        }
    };
    tokio_tungstenite::accept_hdr_async(tcp, callback)
        .await
        .ok()
}

fn token_config(addr: std::net::SocketAddr, source: Arc<dyn TokenSource>) -> DeepgramConfig {
    let mut cfg = DeepgramConfig::with_token_source(source);
    cfg.url = format!("ws://{addr}/v1/listen");
    cfg.reconnect_backoff = vec![Duration::from_millis(20); 3];
    cfg
}

/// Each connection gets its own token; a 401 forces exactly one refresh.
#[tokio::test]
async fn tokens_per_connection_and_refresh_after_401() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let headers = Arc::new(Mutex::new(Vec::new()));
    let seen = headers.clone();

    tokio::spawn(async move {
        // 1: works, sends a final, then drops abruptly.
        let mut ws = accept_recording(&listener, &seen, None).await.unwrap();
        while let Some(Ok(m)) = ws.next().await {
            if matches!(m, Message::Binary(_)) {
                break;
            }
        }
        ws.send(Message::Text(final_result(0.0, 0.1, "one").into()))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(ws);
        // 2: token rejected (as if expired).
        accept_recording(&listener, &seen, Some(StatusCode::UNAUTHORIZED)).await;
        // 3: works until the client flushes.
        let mut ws = accept_recording(&listener, &seen, None).await.unwrap();
        while let Some(Ok(m)) = ws.next().await {
            if matches!(&m, Message::Text(t) if t.contains("CloseStream")) {
                ws.send(Message::Text(final_result(0.0, 0.1, "two").into()))
                    .await
                    .unwrap();
                let _ = ws.close(None).await;
                break;
            }
        }
    });

    let tokens = Arc::new(CountingTokens::default());
    let provider = DeepgramProvider::new(token_config(addr, tokens.clone()));
    let (audio, mut events) = provider.start_stream(Channel::Mic).await.unwrap();
    audio.send(vec![0i16; 1_600]).await.unwrap();
    let first = tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(first.text, "one");
    audio.send(vec![0i16; 1_600]).await.unwrap();
    drop(audio);
    let second = tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(second.text, "two");

    assert_eq!(
        *headers.lock().unwrap(),
        vec!["Bearer t1", "Bearer t2", "Bearer t3"]
    );
    assert_eq!(
        *tokens.calls.lock().unwrap(),
        vec![false, false, true],
        "only the retry after 401 forces a refresh"
    );
}

/// A fresh token that is rejected too means the server's key is wrong: stop.
#[tokio::test]
async fn fresh_token_rejected_twice_is_fatal() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let headers = Arc::new(Mutex::new(Vec::new()));
    let seen = headers.clone();
    tokio::spawn(async move {
        loop {
            accept_recording(&listener, &seen, Some(StatusCode::UNAUTHORIZED)).await;
        }
    });
    let tokens = Arc::new(CountingTokens::default());
    let provider = DeepgramProvider::new(token_config(addr, tokens.clone()));
    let (_audio, mut events) = provider.start_stream(Channel::Mic).await.unwrap();
    let first = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .unwrap();
    assert!(
        matches!(first, Some(Err(SttError::NotConfigured(_)))),
        "{first:?}"
    );
    assert_eq!(tokens.calls.lock().unwrap().len(), 2);
}

// ---------- ServerTokenSource against a mock Porridge server ----------

mod server_tokens {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{Json, Router, http::HeaderMap, routing::post};
    use porridge_stt::{
        SttError,
        token::{ServerTokenSource, TokenSource},
    };
    use serde_json::json;
    use std::sync::Arc;

    async fn serve(expires_in: u64) -> (String, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        let app = Router::new().route(
            "/v1/stt/deepgram/token",
            post(move |headers: HeaderMap| {
                let counter = counter.clone();
                async move {
                    if headers.get("authorization").and_then(|v| v.to_str().ok())
                        != Some("Bearer device-1")
                    {
                        return Err(axum::http::StatusCode::UNAUTHORIZED);
                    }
                    let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
                    Ok(Json(
                        json!({ "token": format!("jwt{n}"), "expires_in": expires_in }),
                    ))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, hits)
    }

    #[tokio::test]
    async fn caches_until_near_expiry_and_refreshes_on_demand() {
        let (url, hits) = serve(300).await;
        let source = ServerTokenSource::deepgram(&format!("{url}/"), "device-1");
        assert_eq!(source.token(false).await.unwrap(), "jwt1");
        assert_eq!(source.token(false).await.unwrap(), "jwt1", "cached");
        assert_eq!(source.token(true).await.unwrap(), "jwt2", "forced");
        assert_eq!(hits.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn short_lived_tokens_are_not_reused() {
        let (url, _) = serve(10).await; // inside the 30 s refresh margin
        let source = ServerTokenSource::deepgram(&url, "device-1");
        assert_eq!(source.token(false).await.unwrap(), "jwt1");
        assert_eq!(source.token(false).await.unwrap(), "jwt2");
    }

    #[tokio::test]
    async fn bad_device_token_is_not_configured() {
        let (url, _) = serve(300).await;
        let source = ServerTokenSource::deepgram(&url, "wrong");
        assert!(matches!(
            source.token(false).await,
            Err(SttError::NotConfigured(_))
        ));
    }

    #[tokio::test]
    async fn server_misconfiguration_is_not_retried() {
        let app = Router::new().route(
            "/v1/stt/deepgram/token",
            post(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "key needs the Member role", "code": "not_configured" })),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let source = ServerTokenSource::deepgram(&url, "device-1");
        match source.token(false).await {
            Err(SttError::NotConfigured(msg)) => assert!(msg.contains("Member role")),
            other => panic!("expected NotConfigured, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn plain_503_is_retryable() {
        let app = Router::new().route(
            "/v1/stt/deepgram/token",
            post(|| async { axum::http::StatusCode::SERVICE_UNAVAILABLE }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let source = ServerTokenSource::deepgram(&url, "device-1");
        assert!(matches!(
            source.token(false).await,
            Err(SttError::Connection(_))
        ));
    }

    #[tokio::test]
    async fn unreachable_server_is_a_connection_error() {
        let source = ServerTokenSource::deepgram("http://127.0.0.1:9", "device-1");
        assert!(matches!(
            source.token(false).await,
            Err(SttError::Connection(_))
        ));
    }
}
