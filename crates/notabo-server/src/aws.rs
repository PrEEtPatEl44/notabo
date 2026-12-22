//! AWS: read secrets from SSM Parameter Store at startup.
//!
//! When `NOTABO_SSM_PREFIX` is set (e.g. `/notabo`), these SecureString
//! parameters fill in any setting not already given as an env var:
//!
//! | Parameter                    | Setting                  |
//! |------------------------------|--------------------------|
//! | `<prefix>/deepgram-api-key`  | `DEEPGRAM_API_KEY`       |
//! | `<prefix>/openrouter-api-key`| `OPENROUTER_API_KEY`     |
//! | `<prefix>/device-tokens`     | `NOTABO_DEVICE_TOKENS` |
//! | `<prefix>/google-client-id`  | `GOOGLE_CLIENT_ID`       |
//! | `<prefix>/google-client-secret` | `GOOGLE_CLIENT_SECRET` |
//! | `<prefix>/allowed-emails`    | `NOTABO_ALLOWED_EMAILS` |
//! | `<prefix>/session-secret`    | `NOTABO_SESSION_SECRET` |
//! | `<prefix>/meet-markers`      | `NOTABO_MEET_MARKERS`  |
//!
//! The values are created by hand with the AWS CLI, so they never pass through
//! Terraform or its state file.

use std::collections::HashMap;

use crate::{Config, ConfigError};

const PARAMS: [(&str, &str); 8] = [
    ("deepgram-api-key", "DEEPGRAM_API_KEY"),
    ("openrouter-api-key", "OPENROUTER_API_KEY"),
    ("device-tokens", "NOTABO_DEVICE_TOKENS"),
    ("google-client-id", "GOOGLE_CLIENT_ID"),
    ("google-client-secret", "GOOGLE_CLIENT_SECRET"),
    ("allowed-emails", "NOTABO_ALLOWED_EMAILS"),
    ("session-secret", "NOTABO_SESSION_SECRET"),
    ("meet-markers", "NOTABO_MEET_MARKERS"),
];

pub async fn config_from_env_and_ssm() -> Result<Config, ConfigError> {
    let mut values: HashMap<String, String> = HashMap::new();
    if let Ok(prefix) = std::env::var("NOTABO_SSM_PREFIX") {
        let prefix = prefix.trim_end_matches('/').to_string();
        let sdk = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        let ssm = aws_sdk_ssm::Client::new(&sdk);
        let mut pages = ssm
            .get_parameters_by_path()
            .path(&prefix)
            .with_decryption(true)
            .into_paginator()
            .send();
        while let Some(page) = pages.next().await {
            let page = page
                .map_err(|e| ConfigError(format!("reading SSM parameters under {prefix}: {e}")))?;
            for p in page.parameters() {
                let (Some(name), Some(value)) = (p.name(), p.value()) else {
                    continue;
                };
                let short = name.rsplit('/').next().unwrap_or(name);
                if let Some((_, env)) = PARAMS.iter().find(|(param, _)| *param == short) {
                    values.insert(env.to_string(), value.to_string());
                }
            }
        }
        tracing::info!(%prefix, found = values.len(), "loaded secrets from SSM");
    }
    // Env vars win, so a deployment can override one value without SSM.
    Config::from_lookup(|k| std::env::var(k).ok().or_else(|| values.get(k).cloned()))
}
