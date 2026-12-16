use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::tts::{TtsError, TtsProvider, VoiceInfo};

const FAKEYOU_API_BASE: &str = "https://api.fakeyou.com";
const FAKEYOU_CDN_BASES: &[&str] = &[
    "https://cdn-2.fakeyou.com",
    "https://storage.googleapis.com/vocodes-public",
];

pub struct FakeYouProvider {
    client: Client,
    api_token: Option<String>,
}

#[derive(Deserialize)]
struct VoiceListResponse {
    success: bool,
    #[serde(default)]
    models: Vec<FakeYouModel>,
}

#[derive(Deserialize)]
struct FakeYouModel {
    model_token: String,
    title: String,
    #[serde(default)]
    ietf_language_tag: String,
}

#[derive(Serialize)]
struct InferenceRequest<'a> {
    tts_model_token: &'a str,
    uuid_idempotency_token: String,
    inference_text: &'a str,
}

#[derive(Deserialize)]
struct InferenceResponse {
    success: bool,
    inference_job_token: Option<String>,
    error_reason: Option<String>,
}

#[derive(Deserialize)]
struct JobPollResponse {
    success: bool,
    state: Option<JobState>,
}

#[derive(Deserialize)]
struct JobState {
    status: String,
    maybe_public_bucket_wav_audio_path: Option<String>,
    maybe_extra_status_description: Option<String>,
}

#[derive(Serialize)]
struct LoginRequest<'a> {
    username_or_email: &'a str,
    password: &'a str,
}

#[derive(Deserialize)]
struct LoginResponse {
    success: bool,
    error_reason: Option<String>,
}

impl FakeYouProvider {
    pub fn new(api_token: Option<String>) -> Self {
        let client = Client::builder()
            .cookie_store(true)
            .user_agent("sp-tts-bot/0.1 (personal-discord-tts)")
            .timeout(Duration::from_secs(20))
            .build()
            .expect("reqwest client builds");

        Self { client, api_token }
    }

    /// Optional account login to get a session cookie (reduces anonymous IP throttling).
    pub async fn login(&self, username: &str, password: &str) -> Result<(), TtsError> {
        let resp = self
            .client
            .post(format!("{FAKEYOU_API_BASE}/v1/login"))
            .json(&LoginRequest {
                username_or_email: username,
                password,
            })
            .send()
            .await?
            .json::<LoginResponse>()
            .await?;

        if !resp.success {
            return Err(TtsError::Provider(
                resp.error_reason
                    .unwrap_or_else(|| "FakeYou login failed".to_string()),
            ));
        }
        Ok(())
    }

    /// Fetch the full voice list from FakeYou for local caching and /searchvoice.
    pub async fn fetch_voice_list(&self) -> Result<Vec<VoiceInfo>, TtsError> {
        let resp = self
            .client
            .get(format!("{FAKEYOU_API_BASE}/tts/list"))
            .send()
            .await?
            .json::<VoiceListResponse>()
            .await?;

        if !resp.success {
            return Err(TtsError::Provider(
                "FakeYou /tts/list returned success=false".to_string(),
            ));
        }

        Ok(resp
            .models
            .into_iter()
            .map(|m| VoiceInfo {
                token: m.model_token,
                title: m.title,
                language: m.ietf_language_tag,
            })
            .collect())
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.api_token {
            Some(token) => req.bearer_auth(token),
            None => req,
        }
    }

    async fn download_audio(&self, relative_path: &str) -> Result<Bytes, TtsError> {
        let normalized_path = if relative_path.starts_with('/') {
            relative_path.to_string()
        } else {
            format!("/{relative_path}")
        };

        let mut last_err = None;
        for base in FAKEYOU_CDN_BASES {
            let url = format!("{base}{normalized_path}");
            match self.client.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    return Ok(resp.bytes().await?);
                }
                Ok(resp) => {
                    last_err = Some(TtsError::Provider(format!(
                        "CDN {base} returned HTTP {}",
                        resp.status()
                    )));
                }
                Err(err) => {
                    last_err = Some(TtsError::Http(err));
                }
            }
        }

        Err(last_err.unwrap_or_else(|| TtsError::Provider("No CDN base succeeded".to_string())))
    }
}

#[async_trait]
impl TtsProvider for FakeYouProvider {
    async fn synthesize(&self, model_token: &str, text: &str) -> Result<Bytes, TtsError> {
        let payload = InferenceRequest {
            tts_model_token: model_token,
            uuid_idempotency_token: Uuid::new_v4().to_string(),
            inference_text: text,
        };

        let resp = self
            .apply_auth(self.client.post(format!("{FAKEYOU_API_BASE}/tts/inference")))
            .json(&payload)
            .send()
            .await?;

        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(TtsError::RateLimited("HTTP 429 from FakeYou".to_string()));
        }

        let start = resp.json::<InferenceResponse>().await?;
        let job_token = start.inference_job_token.ok_or_else(|| {
            TtsError::Provider(
                start
                    .error_reason
                    .unwrap_or_else(|| "Missing inference_job_token".to_string()),
            )
        })?;

        if !start.success || job_token == "synthetic_too_many_requests" {
            return Err(TtsError::RateLimited(format!(
                "FakeYou rejected job ({job_token})"
            )));
        }

        // Poll up to ~30 seconds (20 attempts * 1.5s).
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let poll = self
                .apply_auth(
                    self.client
                        .get(format!("{FAKEYOU_API_BASE}/tts/job/{job_token}")),
                )
                .send()
                .await?
                .json::<JobPollResponse>()
                .await?;

            if !poll.success {
                continue;
            }
            let Some(state) = poll.state else {
                continue;
            };

            match state.status.as_str() {
                "complete_success" => {
                    let path = state.maybe_public_bucket_wav_audio_path.ok_or_else(|| {
                        TtsError::Provider("Completed job missing audio path".to_string())
                    })?;
                    return self.download_audio(&path).await;
                }
                "complete_failure" | "dead" => {
                    let detail = state
                        .maybe_extra_status_description
                        .unwrap_or_else(|| state.status.clone());
                    return Err(TtsError::Provider(format!("FakeYou job failed: {detail}")));
                }
                _ => continue,
            }
        }

        Err(TtsError::Timeout)
    }
}
