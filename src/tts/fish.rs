use std::io::{Error as IoError, ErrorKind as IoErrorKind, Result as IoResult, SeekFrom};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use songbird::input::core::io::MediaSource;
use songbird::input::{AsyncAdapterStream, AsyncMediaSource, AudioStream, Input, LiveInput};
use tokio::io::{AsyncRead, AsyncSeek, AsyncWriteExt, DuplexStream, ReadBuf};

use crate::tts::{TtsError, TtsProvider, VoiceInfo};

const FISH_TTS_URL: &str = "https://api.fish.audio/v1/tts";
const FISH_MODEL_SEARCH_URL: &str = "https://api.fish.audio/model";
const FISH_FREE_MODEL: &str = "s2.1-pro-free";
const STREAM_BUFFER_BYTES: usize = 64 * 1024;

pub struct FishAudioProvider {
    client: Client,
    api_key: String,
}

#[derive(Serialize)]
struct FishProsody {
    #[serde(skip_serializing_if = "Option::is_none")]
    speed: Option<f32>,
}

#[derive(Serialize)]
struct FishTtsRequest<'a> {
    text: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference_id: Option<&'a str>,
    format: &'a str,
    latency: &'a str,
    chunk_length: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    prosody: Option<FishProsody>,
}

#[derive(Deserialize)]
struct FishModelSearchResponse {
    #[serde(default)]
    items: Vec<FishModelItem>,
}

#[derive(Deserialize)]
struct FishModelItem {
    #[serde(rename = "_id")]
    id: String,
    title: String,
    #[serde(default)]
    languages: Vec<String>,
}

/// Bridges an incoming Tokio `DuplexStream` into Songbird's `AsyncAdapterStream`.
struct StreamingBodySource {
    inner: DuplexStream,
}

impl AsyncRead for StreamingBodySource {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<IoResult<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncSeek for StreamingBodySource {
    fn start_seek(self: Pin<&mut Self>, _position: SeekFrom) -> IoResult<()> {
        Err(IoError::new(
            IoErrorKind::Unsupported,
            "HTTP TTS stream is not seekable",
        ))
    }

    fn poll_complete(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<IoResult<u64>> {
        Poll::Ready(Err(IoError::new(
            IoErrorKind::Unsupported,
            "HTTP TTS stream is not seekable",
        )))
    }
}

#[async_trait]
impl AsyncMediaSource for StreamingBodySource {
    fn is_seekable(&self) -> bool {
        false
    }

    async fn byte_len(&self) -> Option<u64> {
        None
    }
}

impl FishAudioProvider {
    pub fn new(api_key: String) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(25))
            .build()
            .expect("reqwest client builds");
        Self { client, api_key }
    }

    /// Search Fish Audio's public community voice library by title.
    pub async fn search_models(query: &str, limit: usize) -> Result<Vec<VoiceInfo>, TtsError> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .build()?;
        let resp = client
            .get(FISH_MODEL_SEARCH_URL)
            .query(&[("title", query), ("page_size", &limit.to_string())])
            .send()
            .await?
            .json::<FishModelSearchResponse>()
            .await?;

        Ok(resp
            .items
            .into_iter()
            .map(|item| VoiceInfo {
                token: item.id,
                title: item.title,
                language: if item.languages.is_empty() {
                    "multi".to_string()
                } else {
                    item.languages.join(",")
                },
            })
            .collect())
    }

    async fn send_tts_request(
        &self,
        reference_id: Option<&str>,
        text: &str,
        speed: Option<f32>,
    ) -> Result<Response, TtsError> {
        let prosody = speed
            .map(|s| s.clamp(0.5, 2.0))
            .filter(|&s| (s - 1.0).abs() > 0.01)
            .map(|s| FishProsody { speed: Some(s) });

        // Use streaming WAV (44.1kHz 16-bit mono PCM) + balanced latency + 120-char chunks
        // so audio plays at TTFB without MP3 encode/decode overhead.
        let resp = self
            .client
            .post(FISH_TTS_URL)
            .bearer_auth(&self.api_key)
            .header("model", FISH_FREE_MODEL)
            .json(&FishTtsRequest {
                text,
                reference_id,
                format: "wav",
                latency: "balanced",
                chunk_length: 120,
                prosody,
            })
            .send()
            .await?;

        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(TtsError::RateLimited("Fish Audio HTTP 429".to_string()));
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(TtsError::Provider(format!(
                "Fish Audio HTTP {status}: {body}"
            )));
        }

        Ok(resp)
    }

    /// Stream Fish Audio chunks directly into a live Songbird `Input` as they arrive.
    pub async fn synthesize_stream_with_ref(
        &self,
        reference_id: Option<&str>,
        text: &str,
        speed: Option<f32>,
    ) -> Result<Input, TtsError> {
        let mut resp = self.send_tts_request(reference_id, text, speed).await?;
        let (mut writer, reader) = tokio::io::duplex(STREAM_BUFFER_BYTES);

        tokio::spawn(async move {
            while let Ok(Some(chunk)) = resp.chunk().await {
                if writer.write_all(&chunk).await.is_err() {
                    break;
                }
            }
        });

        let adapter =
            AsyncAdapterStream::new(Box::new(StreamingBodySource { inner: reader }), STREAM_BUFFER_BYTES);
        let input_stream: Box<dyn MediaSource> = Box::new(adapter);
        Ok(Input::Live(
            LiveInput::Raw(AudioStream {
                input: input_stream,
            }),
            None,
        ))
    }

    pub async fn synthesize_with_ref(
        &self,
        reference_id: Option<&str>,
        text: &str,
    ) -> Result<Bytes, TtsError> {
        let resp = self.send_tts_request(reference_id, text, None).await?;
        Ok(resp.bytes().await?)
    }
}

#[async_trait]
impl TtsProvider for FishAudioProvider {
    async fn synthesize(&self, model_token: &str, text: &str) -> Result<Bytes, TtsError> {
        let ref_id = if model_token.is_empty() {
            None
        } else {
            Some(model_token)
        };
        self.synthesize_with_ref(ref_id, text).await
    }
}
