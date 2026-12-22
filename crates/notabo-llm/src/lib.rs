//! Chat completions for Notabo, always through the user's Notabo server
//! (`POST /v1/llm/chat/completions`), which holds the OpenRouter key. The app
//! sends only text (transcripts and notes), never audio.
//!
//! [`Client::stream_chat`] streams the answer as text deltas; [`enhance`]
//! turns a meeting into enhanced notes with checked sources.

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

pub mod chat;
pub mod enhance;
pub mod library;

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("Your Notabo sign-in expired or was revoked; sign in again in Settings")]
    SignedOut,
    #[error("The Notabo server can't reach the AI model: {0}")]
    Server(String),
    #[error("Couldn't reach your Notabo server: {0}")]
    Network(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
        }
    }
}

#[derive(Clone)]
pub struct Client {
    server_url: String,
    token: String,
    http: reqwest::Client,
}

impl Client {
    pub fn new(server_url: &str, token: String) -> Self {
        Self {
            server_url: server_url.trim_end_matches('/').to_string(),
            token,
            http: reqwest::Client::new(),
        }
    }

    /// Streams the model's answer. Each item is a text delta; an `Err` ends
    /// the stream. The channel closes when the answer is complete.
    pub async fn stream_chat(
        &self,
        model: &str,
        messages: &[Message],
    ) -> Result<mpsc::Receiver<Result<String, LlmError>>, LlmError> {
        let resp = self
            .http
            .post(format!("{}/v1/llm/chat/completions", self.server_url))
            .bearer_auth(&self.token)
            .json(&json!({ "model": model, "messages": messages, "stream": true }))
            .send()
            .await
            .map_err(|e| LlmError::Network(e.to_string()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(LlmError::SignedOut);
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(LlmError::Server(error_message(status.as_u16(), &body)));
        }
        let (tx, rx) = mpsc::channel(64);
        let mut bytes = resp.bytes_stream();
        tokio::spawn(async move {
            let mut sse = Sse::default();
            while let Some(chunk) = bytes.next().await {
                let chunk = match chunk {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(Err(LlmError::Network(e.to_string()))).await;
                        return;
                    }
                };
                for event in sse.push(&chunk) {
                    match event {
                        SseEvent::Done => return,
                        SseEvent::Delta(text) => {
                            if tx.send(Ok(text)).await.is_err() {
                                return;
                            }
                        }
                        SseEvent::Error(msg) => {
                            let _ = tx.send(Err(LlmError::Server(msg))).await;
                            return;
                        }
                    }
                }
            }
        });
        Ok(rx)
    }
}

fn error_message(status: u16, body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v["error"]["message"]
                .as_str()
                .or(v["error"].as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("HTTP {status}"))
}

#[derive(Debug, PartialEq)]
enum SseEvent {
    Delta(String),
    Error(String),
    Done,
}

/// Incremental parser for OpenAI-style server-sent events. Lines may be
/// split across reads; `:` comment lines (keep-alives) are skipped.
#[derive(Default)]
struct Sse {
    buf: Vec<u8>,
}

impl Sse {
    fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(nl) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=nl).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim_start();
            if data == "[DONE]" {
                out.push(SseEvent::Done);
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(msg) = v["error"]["message"].as_str() {
                out.push(SseEvent::Error(msg.to_string()));
                continue;
            }
            if let Some(text) = v["choices"][0]["delta"]["content"].as_str()
                && !text.is_empty()
            {
                out.push(SseEvent::Delta(text.to_string()));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_handles_split_lines_comments_and_done() {
        let mut p = Sse::default();
        assert!(p.push(b": OPENROUTER PROCESSING\n\n").is_empty());
        assert!(p.push(b"data: {\"choices\":[{\"delta\":{\"con").is_empty());
        assert_eq!(
            p.push(
                b"tent\":\"Hel\"}}]}\r\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n"
            ),
            vec![SseEvent::Delta("Hel".into()), SseEvent::Delta("lo".into())]
        );
        assert_eq!(p.push(b"data: [DONE]\n"), vec![SseEvent::Done]);
    }

    #[test]
    fn sse_reports_mid_stream_errors() {
        let mut p = Sse::default();
        assert_eq!(
            p.push(b"data: {\"error\":{\"message\":\"model overloaded\"}}\n"),
            vec![SseEvent::Error("model overloaded".into())]
        );
    }

    async fn serve(router: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn streams_through_the_server() {
        use axum::{Json, http::HeaderMap, routing::post};
        let router = axum::Router::new().route(
            "/v1/llm/chat/completions",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer pss_test");
                assert_eq!(body["model"], "openai/gpt-6-sol");
                assert_eq!(body["stream"], true);
                "data: {\"choices\":[{\"delta\":{\"content\":\"- Decided\"}}]}\n\n\
                 data: {\"choices\":[{\"delta\":{\"content\":\" X [T1]\"}}]}\n\ndata: [DONE]\n\n"
            }),
        );
        let url = serve(router).await;
        let client = Client::new(&url, "pss_test".into());
        let mut rx = client
            .stream_chat("openai/gpt-6-sol", &[Message::user("hi")])
            .await
            .unwrap();
        let mut text = String::new();
        while let Some(d) = rx.recv().await {
            text.push_str(&d.unwrap());
        }
        assert_eq!(text, "- Decided X [T1]");
    }

    #[tokio::test]
    async fn a_rejected_token_means_signed_out() {
        use axum::{http::StatusCode, routing::post};
        let router = axum::Router::new().route(
            "/v1/llm/chat/completions",
            post(|| async { (StatusCode::UNAUTHORIZED, "{\"error\":\"nope\"}") }),
        );
        let url = serve(router).await;
        let err = Client::new(&url, "x".into())
            .stream_chat("m", &[])
            .await
            .unwrap_err();
        assert!(matches!(err, LlmError::SignedOut));
    }
}
