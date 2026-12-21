//! Sign in with Google.
//!
//! The app runs the OAuth authorization-code flow with PKCE in the system
//! browser (loopback redirect), then hands the code to the server. The server
//! exchanges it with the client secret, checks the ID token's claims and the
//! allowlist, and answers with its own session token. Google's tokens are
//! never stored (nor are the calendar's, see `calendar_connect`), and the client secret never leaves the server.
//!
//! Session tokens are `pss_<payload>.<signature>`: a base64url JSON payload
//! (`email`, `iat`, `exp`) signed with HMAC-SHA256 under
//! `PORRIDGE_SESSION_SECRET`. The server keeps no session state, which suits
//! Lambda. A session ends when it expires, when its email leaves
//! `PORRIDGE_ALLOWED_EMAILS`, or when the session secret is rotated.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;

use crate::{ConfigError, Secret};

pub const DEFAULT_GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// How long a sign-in lasts before the app asks again.
pub const SESSION_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;
pub const SESSION_PREFIX: &str = "pss_";
/// Shortest accepted `PORRIDGE_SESSION_SECRET` (in characters).
pub const MIN_SESSION_SECRET_LEN: usize = 32;

const GOOGLE_ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];

#[derive(Debug, Clone)]
pub struct GoogleSignIn {
    pub client_id: String,
    pub client_secret: Secret,
    /// Lower-case emails allowed to sign in.
    pub allowed_emails: Vec<String>,
    pub session_secret: Secret,
    pub token_url: String,
}

impl GoogleSignIn {
    /// Reads `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`,
    /// `PORRIDGE_ALLOWED_EMAILS`, `PORRIDGE_SESSION_SECRET` and the optional
    /// `GOOGLE_TOKEN_URL`. Returns `None` when no client ID is set (sign-in
    /// off), and an error when sign-in is half configured.
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Option<Self>, ConfigError> {
        let value = |name: &str| {
            get(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let Some(client_id) = value("GOOGLE_CLIENT_ID") else {
            return Ok(None);
        };
        let missing = |name: &str, why: &str| {
            ConfigError(format!(
                "GOOGLE_CLIENT_ID is set, so {name} is needed {why}"
            ))
        };
        let client_secret = value("GOOGLE_CLIENT_SECRET")
            .ok_or_else(|| missing("GOOGLE_CLIENT_SECRET", "to finish sign-in"))?;
        let session_secret = value("PORRIDGE_SESSION_SECRET")
            .ok_or_else(|| missing("PORRIDGE_SESSION_SECRET", "to sign sessions"))?;
        if session_secret.chars().count() < MIN_SESSION_SECRET_LEN {
            return Err(ConfigError(format!(
                "PORRIDGE_SESSION_SECRET must be at least {MIN_SESSION_SECRET_LEN} characters \
                 (try `openssl rand -hex 32`)"
            )));
        }
        let allowed_emails: Vec<String> = value("PORRIDGE_ALLOWED_EMAILS")
            .unwrap_or_default()
            .split(',')
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        if allowed_emails.is_empty() {
            return Err(missing(
                "PORRIDGE_ALLOWED_EMAILS",
                "(comma-separated); otherwise nobody can sign in",
            ));
        }
        Ok(Some(Self {
            client_id,
            client_secret: Secret::new(client_secret),
            allowed_emails,
            session_secret: Secret::new(session_secret),
            token_url: value("GOOGLE_TOKEN_URL").unwrap_or_else(|| DEFAULT_GOOGLE_TOKEN_URL.into()),
        }))
    }

    pub fn is_allowed(&self, email: &str) -> bool {
        let email = email.to_ascii_lowercase();
        self.allowed_emails.contains(&email)
    }

    fn mac(&self) -> Hmac<Sha256> {
        Hmac::<Sha256>::new_from_slice(self.session_secret.expose().as_bytes())
            .expect("HMAC takes keys of any length")
    }

    /// A new session token for `email`, valid for `SESSION_TTL_SECONDS`.
    pub fn issue_session(&self, email: &str, now: u64) -> (String, u64) {
        let exp = now + SESSION_TTL_SECONDS;
        let payload = serde_json::to_vec(&SessionClaims {
            email: email.to_ascii_lowercase(),
            iat: now,
            exp,
        })
        .expect("claims serialize");
        let body = format!("{SESSION_PREFIX}{}", B64.encode(payload));
        let mut mac = self.mac();
        mac.update(body.as_bytes());
        let sig = B64.encode(mac.finalize().into_bytes());
        (format!("{body}.{sig}"), exp)
    }

    /// The signed-in email, if `token` is a valid, unexpired session for an
    /// email that is still allowed.
    pub fn verify_session(&self, token: &str, now: u64) -> Option<String> {
        let (body, sig) = token.rsplit_once('.')?;
        let payload = body.strip_prefix(SESSION_PREFIX)?;
        let sig = B64.decode(sig).ok()?;
        let mut mac = self.mac();
        mac.update(body.as_bytes());
        // Constant-time comparison.
        mac.verify_slice(&sig).ok()?;
        let claims: SessionClaims = serde_json::from_slice(&B64.decode(payload).ok()?).ok()?;
        (claims.exp > now && self.is_allowed(&claims.email)).then_some(claims.email)
    }
}

#[derive(Serialize, Deserialize)]
struct SessionClaims {
    email: String,
    iat: u64,
    exp: u64,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Why a Google ID token was refused.
#[derive(Debug, PartialEq)]
pub enum Rejected {
    Malformed,
    WrongIssuer,
    WrongAudience,
    Expired,
    EmailNotVerified,
    NotAllowed(String),
}

impl Rejected {
    pub fn message(&self) -> String {
        match self {
            Rejected::NotAllowed(email) => {
                format!("{email} isn't allowed to use this Porridge server")
            }
            Rejected::EmailNotVerified => "Your Google account's email isn't verified".into(),
            _ => "Google's answer couldn't be verified; try signing in again".into(),
        }
    }
}

/// Checks the claims of an ID token received straight from Google's token
/// endpoint over TLS, and returns the (lower-case) email.
///
/// The signature isn't checked: OpenID Connect Core 3.1.3.7 lets a client use
/// TLS server validation in place of the signature when the ID token comes
/// directly from the token endpoint, as it does here. The claims still are.
pub fn check_id_token(id_token: &str, cfg: &GoogleSignIn, now: u64) -> Result<String, Rejected> {
    let mut parts = id_token.split('.');
    let payload = parts.nth(1).ok_or(Rejected::Malformed)?;
    let claims: Value = B64
        .decode(payload.trim_end_matches('='))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(Rejected::Malformed)?;

    let iss = claims["iss"].as_str().unwrap_or_default();
    if !GOOGLE_ISSUERS.contains(&iss) {
        return Err(Rejected::WrongIssuer);
    }
    let aud_ok = match &claims["aud"] {
        Value::String(a) => *a == cfg.client_id,
        Value::Array(list) => list.iter().any(|a| a.as_str() == Some(&cfg.client_id)),
        _ => false,
    };
    if !aud_ok {
        return Err(Rejected::WrongAudience);
    }
    if claims["exp"].as_u64().is_none_or(|exp| exp <= now) {
        return Err(Rejected::Expired);
    }
    let email = claims["email"]
        .as_str()
        .ok_or(Rejected::Malformed)?
        .to_ascii_lowercase();
    // Google sends a boolean; some older responses used the string "true".
    let verified = matches!(&claims["email_verified"], Value::Bool(true))
        || claims["email_verified"].as_str() == Some("true");
    if !verified {
        return Err(Rejected::EmailNotVerified);
    }
    if !cfg.is_allowed(&email) {
        return Err(Rejected::NotAllowed(email));
    }
    Ok(email)
}

/// Only loopback redirects are accepted: the desktop app listens on
/// 127.0.0.1 (or localhost) for Google's redirect.
pub fn is_loopback_redirect(uri: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:", "http://[::1]:"]
        .iter()
        .any(|p| uri.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> GoogleSignIn {
        GoogleSignIn {
            client_id: "client-1.apps.googleusercontent.com".into(),
            client_secret: Secret::new("gcs"),
            allowed_emails: vec!["owner@example.com".into()],
            session_secret: Secret::new("s".repeat(40)),
            token_url: DEFAULT_GOOGLE_TOKEN_URL.into(),
        }
    }

    fn id_token(claims: Value) -> String {
        format!(
            "{}.{}.sig",
            B64.encode(br#"{"alg":"RS256"}"#),
            B64.encode(claims.to_string())
        )
    }

    fn good_claims() -> Value {
        serde_json::json!({
            "iss": "https://accounts.google.com",
            "aud": "client-1.apps.googleusercontent.com",
            "exp": 2_000,
            "email": "Owner@Example.com",
            "email_verified": true
        })
    }

    #[test]
    fn accepts_a_good_id_token() {
        assert_eq!(
            check_id_token(&id_token(good_claims()), &cfg(), 1_000),
            Ok("owner@example.com".into())
        );
    }

    #[test]
    fn rejects_bad_id_tokens() {
        let with = |key: &str, v: Value| {
            let mut c = good_claims();
            c[key] = v;
            check_id_token(&id_token(c), &cfg(), 1_000)
        };
        assert_eq!(
            with("iss", "https://evil.example".into()),
            Err(Rejected::WrongIssuer)
        );
        assert_eq!(
            with("aud", "other-client".into()),
            Err(Rejected::WrongAudience)
        );
        assert_eq!(with("exp", 999.into()), Err(Rejected::Expired));
        assert_eq!(
            with("email_verified", false.into()),
            Err(Rejected::EmailNotVerified)
        );
        assert_eq!(
            with("email", "someone@example.com".into()),
            Err(Rejected::NotAllowed("someone@example.com".into()))
        );
        assert_eq!(
            check_id_token("not-a-jwt", &cfg(), 1_000),
            Err(Rejected::Malformed)
        );
    }

    #[test]
    fn session_round_trip_and_revocation() {
        let c = cfg();
        let (token, exp) = c.issue_session("owner@example.com", 1_000);
        assert!(token.starts_with(SESSION_PREFIX));
        assert_eq!(exp, 1_000 + SESSION_TTL_SECONDS);
        assert_eq!(
            c.verify_session(&token, 1_001).as_deref(),
            Some("owner@example.com")
        );

        // Expired.
        assert_eq!(c.verify_session(&token, exp), None);
        // Email removed from the allowlist.
        let mut removed = cfg();
        removed.allowed_emails = vec!["other@example.com".into()];
        assert_eq!(removed.verify_session(&token, 1_001), None);
        // Session secret rotated.
        let mut rotated = cfg();
        rotated.session_secret = Secret::new("t".repeat(40));
        assert_eq!(rotated.verify_session(&token, 1_001), None);
    }

    #[test]
    fn tampered_sessions_are_rejected() {
        let c = cfg();
        let (token, _) = c.issue_session("owner@example.com", 1_000);
        let (body, sig) = token.rsplit_once('.').unwrap();
        // Swap in a payload for another email, keeping the old signature.
        let forged = format!(
            "{SESSION_PREFIX}{}.{sig}",
            B64.encode(br#"{"email":"owner@example.com","iat":1000,"exp":99999999999}"#)
        );
        assert_eq!(c.verify_session(&forged, 1_001), None);
        assert_eq!(c.verify_session(&format!("{body}.AAAA"), 1_001), None);
        assert_eq!(c.verify_session(body, 1_001), None);
        assert_eq!(c.verify_session("pdt_device", 1_001), None);
    }

    #[test]
    fn config_needs_every_part() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert!(GoogleSignIn::from_lookup(&env(&[])).unwrap().is_none());
        let err = GoogleSignIn::from_lookup(&env(&[("GOOGLE_CLIENT_ID", "id")])).unwrap_err();
        assert!(err.0.contains("GOOGLE_CLIENT_SECRET"), "{err}");
        let short = GoogleSignIn::from_lookup(&env(&[
            ("GOOGLE_CLIENT_ID", "id"),
            ("GOOGLE_CLIENT_SECRET", "s"),
            ("PORRIDGE_SESSION_SECRET", "short"),
            ("PORRIDGE_ALLOWED_EMAILS", "a@b.c"),
        ]))
        .unwrap_err();
        assert!(short.0.contains("at least"), "{short}");
        let nobody = GoogleSignIn::from_lookup(&env(&[
            ("GOOGLE_CLIENT_ID", "id"),
            ("GOOGLE_CLIENT_SECRET", "s"),
            (
                "PORRIDGE_SESSION_SECRET",
                "0123456789abcdef0123456789abcdef",
            ),
        ]))
        .unwrap_err();
        assert!(nobody.0.contains("PORRIDGE_ALLOWED_EMAILS"), "{nobody}");
        let ok = GoogleSignIn::from_lookup(&env(&[
            ("GOOGLE_CLIENT_ID", "id"),
            ("GOOGLE_CLIENT_SECRET", "s"),
            (
                "PORRIDGE_SESSION_SECRET",
                "0123456789abcdef0123456789abcdef",
            ),
            ("PORRIDGE_ALLOWED_EMAILS", " A@B.c , d@e.f "),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(ok.allowed_emails, vec!["a@b.c", "d@e.f"]);
        assert!(format!("{ok:?}").contains("<redacted>"));
        assert!(!format!("{ok:?}").contains("0123456789abcdef"));
    }

    #[test]
    fn only_loopback_redirects() {
        assert!(is_loopback_redirect("http://127.0.0.1:53121"));
        assert!(is_loopback_redirect("http://localhost:8765/cb"));
        assert!(!is_loopback_redirect("https://evil.example/cb"));
        assert!(!is_loopback_redirect("http://127.0.0.1.evil.example/"));
    }
}
