pub mod fakeyou;
pub mod fish;

use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use songbird::input::Input;
use thiserror::Error;

use crate::config::CharacterEntry;
use crate::tts::fakeyou::FakeYouProvider;
use crate::tts::fish::FishAudioProvider;

#[derive(Debug, Clone)]
pub struct VoiceInfo {
    pub token: String,
    pub title: String,
    pub language: String,
}

#[derive(Debug, Error)]
pub enum TtsError {
    #[error("rate limited by TTS provider: {0}")]
    RateLimited(String),
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("provider returned error: {0}")]
    Provider(String),
    #[error("TTS job timed out")]
    Timeout,
}

#[async_trait]
pub trait TtsProvider: Send + Sync {
    async fn synthesize(&self, model_token: &str, text: &str) -> Result<Bytes, TtsError>;
}

/// Routes synthesis between Fish Audio (s2.1-pro-free streaming) and FakeYou.
pub struct TtsRouter {
    pub fakeyou: Arc<FakeYouProvider>,
    pub fish: Option<Arc<FishAudioProvider>>,
    pub fish_default_reference_id: Option<String>,
}

impl TtsRouter {
    pub fn new(
        fakeyou: FakeYouProvider,
        fish: Option<FishAudioProvider>,
        fish_default_reference_id: Option<String>,
    ) -> Self {
        Self {
            fakeyou: Arc::new(fakeyou),
            fish: fish.map(Arc::new),
            fish_default_reference_id,
        }
    }

    /// Synthesize speech according to character `provider` ("fish", "fakeyou", or "auto").
    /// In "auto" mode, Fish Audio (`s2.1-pro-free` streaming) is preferred when `FISH_API_KEY` is set.
    pub async fn synthesize_for_character(
        &self,
        character: &CharacterEntry,
        raw_text: &str,
        normalized_text: &str,
        speed: Option<f32>,
    ) -> Result<(Input, &'static str), TtsError> {
        let prefer_fish = character.provider.eq_ignore_ascii_case("fish")
            || (character.provider.eq_ignore_ascii_case("auto")
                && self.fish.is_some()
                && (character.fish_reference_id.is_some()
                    || self.fish_default_reference_id.is_some()));

        if prefer_fish {
            if let Some(fish) = &self.fish {
                let ref_id = character
                    .fish_reference_id
                    .as_deref()
                    .or_else(|| {
                        if character.provider.eq_ignore_ascii_case("fish") {
                            Some(character.model_token.as_str())
                        } else {
                            self.fish_default_reference_id.as_deref()
                        }
                    });
                match fish.synthesize_stream_with_ref(ref_id, raw_text, speed).await {
                    Ok(input) => return Ok((input, "fish")),
                    Err(err) if !character.model_token.is_empty() => {
                        tracing::warn!("Fish Audio failed ({err}); falling back to FakeYou");
                        let audio = self
                            .fakeyou
                            .synthesize(&character.model_token, normalized_text)
                            .await?;
                        return Ok((audio.into(), "fakeyou-fallback"));
                    }
                    Err(err) => return Err(err),
                }
            }
        }

        match self.fakeyou.synthesize(&character.model_token, normalized_text).await {
            Ok(bytes) => Ok((bytes.into(), "fakeyou")),
            Err(err) => {
                if let Some(fish) = &self.fish {
                    tracing::warn!(
                        "FakeYou failed ({err}); falling back to Fish Audio s2.1-pro-free"
                    );
                    let ref_id = character
                        .fish_reference_id
                        .as_deref()
                        .or(self.fish_default_reference_id.as_deref());
                    let input = fish.synthesize_stream_with_ref(ref_id, raw_text, speed).await?;
                    return Ok((input, "fish-fallback"));
                }
                Err(err)
            }
        }
    }
}
