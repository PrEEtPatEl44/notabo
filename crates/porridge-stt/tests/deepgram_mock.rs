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
