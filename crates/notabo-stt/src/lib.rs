//! Speech-to-text providers.
//!
//! Every provider takes 16 kHz mono PCM per channel and emits transcript
//! events. The app runs one stream per channel (mic = "Me", system = "Them").
//! Implementations land in their own stories:
//! - Deepgram streaming (default cloud provider)
//! - OpenRouter speech-to-text (batch fallback)
//! - Parakeet Ultra on this Mac (private mode, being tested)

pub mod deepgram;
pub mod parakeet;
pub mod token;

use async_trait::async_trait;
use notabo_core::Channel;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

pub const SAMPLE_RATE_HZ: u32 = 16_000;

#[derive(Debug, thiserror::Error)]
pub enum SttError {
    #[error("provider is not configured: {0}")]
    NotConfigured(String),
    #[error("provider connection failed: {0}")]
    Connection(String),
    #[error("provider returned an error: {0}")]
    Provider(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum SttConfig {
    Deepgram {
        model: String,
        language: Option<String>,
    },
    OpenRouter {
        model: String,
    },
    Local {
        model_path: String,
    },
}

/// One transcript update from a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttEvent {
    pub channel: Channel,
    pub speaker: Option<String>,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub is_final: bool,
}

/// Sends audio into a running stream. Dropping it ends the stream.
pub type AudioSender = mpsc::Sender<Vec<i16>>;
pub type EventReceiver = mpsc::Receiver<Result<SttEvent, SttError>>;

#[async_trait]
pub trait SttProvider: Send + Sync {
    /// Starts a streaming session for one audio channel.
    async fn start_stream(
        &self,
        channel: Channel,
    ) -> Result<(AudioSender, EventReceiver), SttError>;
}

/// Provider that returns nothing. Used in tests and before a key is set.
pub struct NullProvider;

#[async_trait]
impl SttProvider for NullProvider {
    async fn start_stream(
        &self,
        _channel: Channel,
    ) -> Result<(AudioSender, EventReceiver), SttError> {
        let (audio_tx, mut audio_rx) = mpsc::channel::<Vec<i16>>(64);
        let (_event_tx, event_rx) = mpsc::channel(64);
        tokio::spawn(async move { while audio_rx.recv().await.is_some() {} });
        Ok((audio_tx, event_rx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn null_provider_accepts_audio() {
        let (tx, _rx) = NullProvider.start_stream(Channel::Mic).await.unwrap();
        tx.send(vec![0; 1600]).await.unwrap();
    }
}
