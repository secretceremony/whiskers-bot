use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::config::{BotEnvConfig, CharactersConfig, PronunciationConfig};
use crate::text::pronounce::PronounceMode;
use crate::tts::{TtsRouter, VoiceInfo};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PersistedState {
    /// Guild ID -> bound text channel ID for automatic TTS.
    #[serde(default)]
    pub trigger_channels: HashMap<u64, u64>,
    /// Guild ID -> default character key for users who haven't picked one.
    #[serde(default)]
    pub guild_default_character: HashMap<u64, String>,
    /// User ID -> short spoken TTS nickname.
    #[serde(default)]
    pub user_nicknames: HashMap<u64, String>,
    /// User ID -> chosen character key from characters.toml.
    #[serde(default)]
    pub user_characters: HashMap<u64, String>,
    /// User ID -> pronunciation mode ("auto", "indo", "raw").
    #[serde(default)]
    pub user_pronounce_modes: HashMap<u64, PronounceMode>,
    /// Guild ID -> whether Whiskers automatically joins a VC when someone is inside (defaults to true).
    #[serde(default)]
    pub auto_join: HashMap<u64, bool>,
}

/// Shared application state accessible from both Poise commands and Serenity events.
pub struct AppState {
    pub env: BotEnvConfig,
    pub characters_path: PathBuf,
    pub pronunciation_path: PathBuf,
    pub state_path: PathBuf,
    pub characters: RwLock<CharactersConfig>,
    pub pronunciation: RwLock<PronunciationConfig>,
    pub persisted: RwLock<PersistedState>,
    pub voice_catalog: RwLock<Vec<VoiceInfo>>,
    pub last_speaker_by_guild: RwLock<HashMap<u64, u64>>,
    pub user_last_tts: RwLock<HashMap<u64, Instant>>,
    pub tts: Arc<TtsRouter>,
}

impl AppState {
    pub fn load_persisted(path: &PathBuf) -> PersistedState {
        match std::fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => PersistedState::default(),
        }
    }

    pub async fn save_persisted(&self) {
        let guard = self.persisted.read().await;
        if let Ok(json) = serde_json::to_string_pretty(&*guard) {
            if let Err(err) = tokio::fs::write(&self.state_path, json).await {
                tracing::warn!("Failed to persist {}: {err}", self.state_path.display());
            }
        }
    }

    /// Returns true if auto-joining VCs is enabled for this guild (defaults to true).
    pub async fn is_auto_join_enabled(&self, guild_id: u64) -> bool {
        self.persisted
            .read()
            .await
            .auto_join
            .get(&guild_id)
            .copied()
            .unwrap_or(true)
    }

    /// Resolve a user's spoken TTS nickname, falling back to their Discord display name.
    pub async fn resolve_nickname(&self, user_id: u64, fallback_display_name: &str) -> String {
        let guard = self.persisted.read().await;
        guard
            .user_nicknames
            .get(&user_id)
            .cloned()
            .unwrap_or_else(|| fallback_display_name.to_string())
    }

    /// Returns true if the speaker changed since the last queued message in this guild.
    pub async fn should_announce_speaker(&self, guild_id: u64, user_id: u64) -> bool {
        let mut guard = self.last_speaker_by_guild.write().await;
        let changed = guard.get(&guild_id).copied() != Some(user_id);
        if changed {
            guard.insert(guild_id, user_id);
        }
        changed
    }

    /// Reset last speaker tracking (e.g. when leaving VC or clearing queue).
    pub async fn clear_last_speaker(&self, guild_id: u64) {
        self.last_speaker_by_guild.write().await.remove(&guild_id);
    }

    /// Enforce per-user cooldown to stay friendly with free-tier rate limits.
    pub async fn check_and_stamp_cooldown(&self, user_id: u64) -> Result<(), u64> {
        let cooldown = Duration::from_secs(self.env.user_cooldown_secs);
        if cooldown.is_zero() {
            return Ok(());
        }
        let mut guard = self.user_last_tts.write().await;
        let now = Instant::now();
        if let Some(prev) = guard.get(&user_id) {
            let elapsed = now.saturating_duration_since(*prev);
            if elapsed < cooldown {
                let remaining = (cooldown - elapsed).as_secs().max(1);
                return Err(remaining);
            }
        }
        guard.insert(user_id, now);
        Ok(())
    }

    /// Resolve the active character key and entry for a user in a guild.
    pub async fn resolve_character(
        &self,
        guild_id: Option<u64>,
        user_id: u64,
        override_key: Option<&str>,
    ) -> Option<(String, crate::config::CharacterEntry)> {
        let persisted = self.persisted.read().await;
        let chars = self.characters.read().await;

        let key = override_key
            .map(str::to_string)
            .or_else(|| persisted.user_characters.get(&user_id).cloned())
            .or_else(|| guild_id.and_then(|g| persisted.guild_default_character.get(&g).cloned()))
            .unwrap_or_else(|| self.env.default_character.clone());

        chars
            .characters
            .get(&key)
            .cloned()
            .map(|entry| (key, entry))
            .or_else(|| {
                chars
                    .characters
                    .iter()
                    .next()
                    .map(|(k, v)| (k.clone(), v.clone()))
            })
    }
}
