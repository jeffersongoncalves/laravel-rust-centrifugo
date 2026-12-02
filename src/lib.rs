//! Centrifugo client for Laravel for Rust: broadcast events through the server HTTP API and
//! sign HS256 connection/subscription JWTs for the browser client.
//!
//! Laravel for Rust's broadcasting only ships Reverb/Log drivers, so this is a standalone
//! service rather than a broadcast connection.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::client::{self, PendingRequest};
use serde_json::{Value, json};
use sha2::Sha256;

/// Package config, read from `CENTRIFUGO_*` env vars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CentrifugoConfig {
    /// Server HTTP API. `CENTRIFUGO_API_URL`, default `http://127.0.0.1:8000/api`.
    pub api_url: String,
    /// `CENTRIFUGO_API_KEY` (sent as `X-API-Key`).
    pub api_key: String,
    /// `CENTRIFUGO_TOKEN_HMAC_SECRET`, shared with Centrifugo's `token_hmac_secret_key`.
    pub token_secret: String,
    /// Token lifetime in seconds. `CENTRIFUGO_TOKEN_TTL`, default 3600.
    pub token_ttl: i64,
}

impl Default for CentrifugoConfig {
    fn default() -> Self {
        Self {
            api_url: "http://127.0.0.1:8000/api".into(),
            api_key: String::new(),
            token_secret: String::new(),
            token_ttl: 3600,
        }
    }
}

/// A failed call.
#[derive(Debug)]
pub enum CentrifugoError {
    /// Missing token secret.
    Config(String),
    /// Non-2xx answer or an `error` in the body.
    Api {
        status: u16,
        body: String,
    },
    Http(client::Error),
}

impl fmt::Display for CentrifugoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(message) => f.write_str(message),
            Self::Api { status, body } => {
                write!(f, "Centrifugo broadcast failed ({status}): {body}")
            }
            Self::Http(error) => write!(f, "Centrifugo request failed: {error}"),
        }
    }
}

impl std::error::Error for CentrifugoError {}

pub type Result<T> = std::result::Result<T, CentrifugoError>;

/// Centrifugo client.
#[derive(Debug, Clone, Default)]
pub struct Centrifugo {
    config: CentrifugoConfig,
}

#[allow(clippy::missing_errors_doc)]
impl Centrifugo {
    #[must_use]
    pub fn new(config: CentrifugoConfig) -> Self {
        Self { config }
    }

    /// Call any server API method (`publish`, `presence`, `history`, `disconnect`, ...).
    pub async fn api(&self, method: &str, body: Value) -> Result<Value> {
        let response = PendingRequest::new()
            .header("X-API-Key", &self.config.api_key)
            .accept_json()
            .timeout(std::time::Duration::from_secs(5))
            .post(format!(
                "{}/{method}",
                self.config.api_url.trim_end_matches('/')
            ))
            .json(body)
            .send()
            .await
            .map_err(CentrifugoError::Http)?;
        let json: Value = response.json().unwrap_or(Value::Null);
        if response.failed() || !json["error"].is_null() {
            return Err(CentrifugoError::Api {
                status: response.status().as_u16(),
                body: response.text().into_owned(),
            });
        }
        Ok(json)
    }

    /// Broadcast `{event, data}` to channels, like Laravel's broadcaster. No channels = no call.
    pub async fn broadcast(&self, channels: &[&str], event: &str, mut data: Value) -> Result<()> {
        if channels.is_empty() {
            return Ok(());
        }
        if let Some(map) = data.as_object_mut() {
            map.remove("socket");
        }
        self.api(
            "broadcast",
            json!({ "channels": channels, "data": { "event": event, "data": data } }),
        )
        .await
        .map(|_| ())
    }

    /// JWT for the client connection (`sub` = user id).
    pub fn connection_token(&self, user_id: &str) -> Result<String> {
        self.sign(json!({ "sub": user_id, "exp": self.expires_at() }))
    }

    /// JWT for a private channel subscription.
    pub fn subscription_token(&self, user_id: &str, channel: &str) -> Result<String> {
        self.sign(json!({ "sub": user_id, "channel": channel, "exp": self.expires_at() }))
    }

    fn expires_at(&self) -> i64 {
        laravel::time::Timestamp::now().as_second() + self.config.token_ttl
    }

    fn sign(&self, claims: Value) -> Result<String> {
        if self.config.token_secret.is_empty() {
            return Err(CentrifugoError::Config(
                "Centrifugo token secret is not configured (CENTRIFUGO_TOKEN_HMAC_SECRET).".into(),
            ));
        }
        Ok(sign_hs256(&claims, &self.config.token_secret))
    }
}

/// `base64url(header).base64url(claims).base64url(hmac_sha256)`.
#[must_use]
pub fn sign_hs256(claims: &Value, secret: &str) -> String {
    let unsigned = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(unsigned.as_bytes());
    format!(
        "{unsigned}.{}",
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    )
}

/// Laravel's user id format: model class with `\` → `.`, then `.id` (e.g. `App.Models.User.1`).
#[must_use]
pub fn user_id(model: &str, id: impl fmt::Display) -> String {
    format!("{}.{id}", model.replace('\\', "."))
}

/// Reads `CENTRIFUGO_*` env vars and registers a shared [`Centrifugo`].
pub struct CentrifugoServiceProvider;

impl ServiceProvider for CentrifugoServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let defaults = CentrifugoConfig::default();
        config.set(CentrifugoConfig {
            api_url: env.get("CENTRIFUGO_API_URL").unwrap_or(defaults.api_url),
            api_key: env.get("CENTRIFUGO_API_KEY").unwrap_or_default(),
            token_secret: env.get("CENTRIFUGO_TOKEN_HMAC_SECRET").unwrap_or_default(),
            token_ttl: env
                .get("CENTRIFUGO_TOKEN_TTL")
                .unwrap_or(defaults.token_ttl),
        });
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<CentrifugoConfig>().clone();
        app.instance(Centrifugo::new(config));
    }
}
