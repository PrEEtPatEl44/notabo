//! `porridge-server`: run the backend, or create a device token.
//!
//! ```sh
//! porridge-server                          # serve on $PORT (default 8080)
//! porridge-server new-device-token laptop  # print a new token and its config entry
//! ```

use porridge_server::{app, new_device_token};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("serve") => serve().await,
        Some("new-device-token") => {
            let name = args
                .get(1)
                .ok_or("usage: porridge-server new-device-token <name>")?;
            if name.contains([',', ':']) {
                return Err("device names can't contain ',' or ':'".into());
            }
            let (token, hash) = new_device_token();
            println!(
                "Device token (give this to the app; it is not stored anywhere):\n  {token}\n"
            );
            println!("Add this entry to PORRIDGE_DEVICE_TOKENS on the server:\n  {name}:{hash}");
            Ok(())
        }
        Some(other) => Err(format!(
            "unknown command `{other}`; try `serve` or `new-device-token <name>`"
        )
        .into()),
    }
}

async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    #[cfg(feature = "aws")]
    let config = porridge_server::aws::config_from_env_and_ssm().await?;
    #[cfg(not(feature = "aws"))]
    let config = porridge_server::Config::from_lookup(|k| std::env::var(k).ok())?;

    if config.devices.is_empty() && config.google.is_none() {
        tracing::warn!(
            "no device tokens and no Google sign-in configured: every authenticated route will answer 401"
        );
    }
    if !config.devices.is_empty() && config.google.is_some() {
        tracing::warn!(
            devices = config.devices.len(),
            "device tokens are configured alongside Google sign-in: they bypass the email allowlist"
        );
    }
    tracing::info!(
        deepgram = config.deepgram_api_key.is_some(),
        openrouter = config.openrouter_api_key.is_some(),
        devices = config.devices.len(),
        google_sign_in = config.google.is_some(),
        allowed_emails = config.google.as_ref().map_or(0, |g| g.allowed_emails.len()),
        "configuration loaded"
    );

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!(port, "porridge-server listening");
    axum::serve(listener, app(config))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}
