//! The Settings "Test" button: is the server reachable, is this Mac signed in
//! (session or device token accepted), and do the server's provider keys work? Provider keys never
//! reach the laptop; the server checks them (`GET /v1/providers/check`).

use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub ok: bool,
    pub message: String,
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

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConnectionReport {
    pub server: Check,
    pub deepgram: Check,
    pub openrouter: Check,
    /// The server refused the saved credential (expired or revoked sign-in).
    #[serde(skip)]
    pub signed_out: bool,
}

impl ConnectionReport {
    fn all(server: Check, providers: &str) -> Self {
        Self {
            server,
            deepgram: Check::fail(providers),
            openrouter: Check::fail(providers),
            signed_out: false,
        }
    }
}

#[derive(Deserialize)]
struct ProviderChecks {
    deepgram: Check,
    openrouter: Check,
}

pub async fn test(server_url: Option<&str>, device_token: Option<&str>) -> ConnectionReport {
    let Some(url) = server_url.map(|u| u.trim_end_matches('/')) else {
        return ConnectionReport::all(
            Check::fail("No server set. Add your Porridge server URL above."),
            "Needs a server connection",
        );
    };
    let http = match reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
    {
        Ok(c) => c,
        Err(e) => return ConnectionReport::all(Check::fail(e.to_string()), "Not checked"),
    };

    match http.get(format!("{url}/healthz")).send().await {
        Ok(r) if r.status().is_success() => {}
        Ok(r) => {
            return ConnectionReport::all(
                Check::fail(format!(
                    "The server answered {} at {url}/healthz",
                    r.status()
                )),
                "Not checked",
            );
        }
        Err(e) => {
            let why = if e.is_timeout() {
                "timed out"
            } else {
                "is unreachable"
            };
            return ConnectionReport::all(
                Check::fail(format!("The server at {url} {why}")),
                "Not checked",
            );
        }
    }

    let Some(token) = device_token else {
        return ConnectionReport::all(
            Check::ok("Server reachable. Sign in to use it."),
            "Needs sign-in",
        );
    };
    let resp = http
        .get(format!("{url}/v1/providers/check"))
        .bearer_auth(token)
        .send()
        .await;
    let resp = match resp {
        Ok(r) => r,
        Err(_) => {
            return ConnectionReport::all(
                Check::fail("The server stopped answering"),
                "Not checked",
            );
        }
    };
    match resp.status().as_u16() {
        401 => ConnectionReport {
            signed_out: true,
            ..ConnectionReport::all(
                Check::fail("Your sign-in expired or was revoked. Sign in again."),
                "Not checked",
            )
        },
        404 => ConnectionReport::all(
            Check::fail("The server is too old for this check. Update porridge-server."),
            "Not checked",
        ),
        200 => match resp.json::<ProviderChecks>().await {
            Ok(p) => ConnectionReport {
                server: Check::ok("Connected and signed in"),
                deepgram: p.deepgram,
                openrouter: p.openrouter,
                signed_out: false,
            },
            Err(_) => ConnectionReport::all(
                Check::fail("Unexpected answer from the server"),
                "Not checked",
            ),
        },
        code => ConnectionReport::all(
            Check::fail(format!("The server answered {code}")),
            "Not checked",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::get,
    };
    use serde_json::json;

    /// A stand-in porridge-server that accepts device token `good`.
    async fn mock_server(check_route: bool) -> String {
        let mut router = Router::new().route("/healthz", get(|| async { "ok" }));
        if check_route {
            router = router.route(
                "/v1/providers/check",
                get(|headers: HeaderMap| async move {
                    if headers.get("authorization").and_then(|v| v.to_str().ok())
                        != Some("Bearer good")
                    {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    Ok(Json(json!({
                        "deepgram": { "ok": false, "message": "needs the Member role" },
                        "openrouter": { "ok": true, "message": "OpenRouter key works" }
                    })))
                }),
            );
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn without_a_server_nothing_is_contacted() {
        let r = test(None, Some("good")).await;
        assert!(!r.server.ok && r.server.message.contains("No server"));
        assert!(!r.deepgram.ok && !r.openrouter.ok);
    }

    #[tokio::test]
    async fn unreachable_server() {
        let r = test(Some("http://127.0.0.1:9"), Some("good")).await;
        assert!(
            !r.server.ok && r.server.message.contains("unreachable"),
            "{r:?}"
        );
    }

    #[tokio::test]
    async fn reachable_but_no_token() {
        let url = mock_server(true).await;
        let r = test(Some(&url), None).await;
        assert!(r.server.ok, "{r:?}");
        assert!(r.deepgram.message.contains("sign-in"));
    }

    #[tokio::test]
    async fn rejected_token() {
        let url = mock_server(true).await;
        let r = test(Some(&url), Some("bad")).await;
        assert!(
            !r.server.ok && r.server.message.contains("Sign in again"),
            "{r:?}"
        );
        assert!(r.signed_out);
    }

    #[tokio::test]
    async fn reports_each_provider_from_the_server() {
        let url = mock_server(true).await;
        let r = test(Some(&format!("{url}/")), Some("good")).await;
        assert!(r.server.ok, "{r:?}");
        assert!(!r.deepgram.ok && r.deepgram.message.contains("Member"));
        assert!(r.openrouter.ok);
    }

    #[tokio::test]
    async fn server_without_the_check_route_is_too_old() {
        let url = mock_server(false).await;
        let r = test(Some(&url), Some("good")).await;
        assert!(
            !r.server.ok && r.server.message.contains("too old"),
            "{r:?}"
        );
    }
}
