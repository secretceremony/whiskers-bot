use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use thiserror::Error;
use serde::{Deserialize, Serialize};

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse TOML in {path}: {source}")]
    Parse {
        path: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("failed to write config file {path}: {source}")]
    Write {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to serialize TOML: {0}")]
    Serialize(#[from] toml::ser::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterEntry {
    pub display_name: String,
    #[serde(default = "default_franchise")]
    pub franchise: String,
    #[serde(default = "default_provider")]
    pub provider: String,
    pub model_token: String,
    #[serde(default)]
    pub fish_reference_id: Option<String>,
    /// Optional default playback volume multiplier (0.1..=2.0; defaults to 1.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f32>,
    /// Optional default Fish Audio speech speed multiplier (0.5..=2.0; defaults to 1.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}

fn default_franchise() -> String {
    "Custom".to_string()
}

fn default_provider() -> String {
    "fakeyou".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CharactersConfig {
    #[serde(default)]
    pub characters: BTreeMap<String, CharacterEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PronunciationConfig {
    #[serde(default)]
    pub english_keep: HashSet<String>,
    #[serde(default)]
    pub slang_map: HashMap<String, String>,
    #[serde(default)]
    pub custom_overrides: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct BotEnvConfig {
    pub discord_token: String,
    pub fakeyou_username: Option<String>,
    pub fakeyou_password: Option<String>,
    pub fakeyou_api_token: Option<String>,
    pub fish_api_key: Option<String>,
    pub fish_default_reference_id: Option<String>,
    pub default_character: String,
    pub max_tts_chars: usize,
    pub user_cooldown_secs: u64,
}

impl BotEnvConfig {
    /// Load runtime credentials and limits from environment variables.
    pub fn from_env() -> Result<Self, String> {
        let discord_token = std::env::var("DISCORD_TOKEN")
            .map_err(|_| "DISCORD_TOKEN is not set in environment or .env".to_string())?;
        if discord_token.trim().is_empty() || discord_token == "your_discord_bot_token_here" {
            return Err("DISCORD_TOKEN must be set to a valid Discord bot token".to_string());
        }

        let opt_env = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        Ok(Self {
            discord_token,
            fakeyou_username: opt_env("FAKEYOU_USERNAME"),
            fakeyou_password: opt_env("FAKEYOU_PASSWORD"),
            fakeyou_api_token: opt_env("FAKEYOU_API_TOKEN"),
            fish_api_key: opt_env("FISH_API_KEY"),
            fish_default_reference_id: opt_env("FISH_DEFAULT_REFERENCE_ID"),
            default_character: opt_env("DEFAULT_CHARACTER")
                .unwrap_or_else(|| "cartman".to_string()),
            max_tts_chars: opt_env("MAX_TTS_CHARS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(500),
            user_cooldown_secs: opt_env("USER_COOLDOWN_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(3),
        })
    }
}

pub fn load_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ConfigError> {
    let raw = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.display().to_string(),
        source,
    })?;
    toml::from_str(&raw).map_err(|source| ConfigError::Parse {
        path: path.display().to_string(),
        source,
    })
}

pub fn save_toml<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
    let raw = toml::to_string_pretty(value)?;
    std::fs::write(path, raw).map_err(|source| ConfigError::Write {
        path: path.display().to_string(),
        source,
    })
}
