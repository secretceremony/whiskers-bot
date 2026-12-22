use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::config::{BotEnvConfig, CharacterEntry, CharactersConfig, PronunciationConfig};
use crate::text::pronounce::PronounceMode;
use crate::tts::{TtsRouter, VoiceInfo};

const DEFAULT_PREFIXES: &[&str] = &["wk", "ww"];
pub const API_VOICE_KEY: &str = "__api__";

#[derive(Debug, Clone)]
pub struct SearchResultChoice {
    pub provider: String,
    pub voice: VoiceInfo,
}

#[derive(Debug, Clone)]
pub struct SearchSession {
    pub query: String,
    pub choices: Vec<SearchResultChoice>,
    pub selected_idx: Option<usize>,
}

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
    /// User ID -> chosen character key from characters.toml (or API_VOICE_KEY).
    #[serde(default)]
    pub user_characters: HashMap<u64, String>,
    /// User ID -> directly equipped API voice when picked from /searchvoice.
    #[serde(default)]
    pub user_custom_voices: HashMap<u64, CharacterEntry>,
    /// User ID -> pronunciation mode ("auto", "indo", "raw").
    #[serde(default)]
    pub user_pronounce_modes: HashMap<u64, PronounceMode>,
    /// Guild ID -> whether Whiskers automatically joins a VC when someone is inside (defaults to true).
    #[serde(default)]
    pub auto_join: HashMap<u64, bool>,
    /// Guild ID -> allowed voice channel IDs (empty = all voice channels allowed).
    #[serde(default)]
    pub allowed_voice_channels: HashMap<u64, Vec<u64>>,
    /// Guild ID -> custom command prefix (if None, accepts default `wk` and `ww`).
    #[serde(default)]
    pub guild_prefixes: HashMap<u64, String>,
    /// Guild ID -> (character key -> playback volume multiplier, 0.1..=2.0).
    #[serde(default)]
    pub guild_character_volumes: HashMap<u64, HashMap<String, f32>>,
    /// Guild ID -> (character key -> Fish Audio speed multiplier, 0.5..=2.0).
    #[serde(default)]
    pub guild_character_speeds: HashMap<u64, HashMap<String, f32>>,
    /// Guild ID -> dedicated channel ID for bot update notices.
    #[serde(default)]
    pub update_channels: HashMap<u64, u64>,
    /// Guild ID -> whether startup update notices are enabled (defaults to true when a channel is available).
    #[serde(default)]
    pub update_notices_enabled: HashMap<u64, bool>,
    /// Guild ID -> last build ID announced in that guild.
    #[serde(default)]
    pub guild_announced_builds: HashMap<u64, String>,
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
    pub search_sessions: RwLock<HashMap<String, SearchSession>>,
    pub announced_guilds_this_run: RwLock<HashSet<u64>>,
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

    /// Return the list of restricted VCs for a guild (empty means all VCs are allowed).
    pub async fn allowed_vcs(&self, guild_id: u64) -> Vec<u64> {
        self.persisted
            .read()
            .await
            .allowed_voice_channels
            .get(&guild_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Returns true if `channel_id` is allowed in `guild_id` (or if no restriction is set).
    pub async fn is_vc_allowed(&self, guild_id: u64, channel_id: u64) -> bool {
        let guard = self.persisted.read().await;
        match guard.allowed_voice_channels.get(&guild_id) {
            Some(list) if !list.is_empty() => list.contains(&channel_id),
            _ => true,
        }
    }

    /// Resolve effective `(volume, speed)` for a character in a guild.
    pub async fn resolve_character_audio(
        &self,
        guild_id: Option<u64>,
        char_key: &str,
        entry: &CharacterEntry,
    ) -> (f32, f32) {
        let guard = self.persisted.read().await;
        let volume = guild_id
            .and_then(|g| guard.guild_character_volumes.get(&g))
            .and_then(|m| m.get(char_key).copied())
            .or(entry.volume)
            .unwrap_or(1.0)
            .clamp(0.05, 2.0);
        let speed = guild_id
            .and_then(|g| guard.guild_character_speeds.get(&g))
            .and_then(|m| m.get(char_key).copied())
            .or(entry.speed)
            .unwrap_or(1.0)
            .clamp(0.5, 2.0);
        (volume, speed)
    }

    /// Store a `/searchvoice` session in memory, trimming old sessions to cap memory.
    pub async fn save_search_session(&self, session_id: String, session: SearchSession) {
        let mut guard = self.search_sessions.write().await;
        if guard.len() >= 100 {
            guard.clear();
        }
        guard.insert(session_id, session);
    }

    /// Return the custom guild prefix if set (None means default `wk` and `ww`).
    pub async fn get_guild_prefix(&self, guild_id: Option<u64>) -> Option<String> {
        let gid = guild_id?;
        self.persisted
            .read()
            .await
            .guild_prefixes
            .get(&gid)
            .cloned()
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

        if override_key.is_none() && key == API_VOICE_KEY {
            if let Some(custom) = persisted.user_custom_voices.get(&user_id) {
                return Some((API_VOICE_KEY.to_string(), custom.clone()));
            }
        }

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

/// Strip a command prefix (`wk`, `ww`, or custom guild prefix) from `content`.
/// Alphanumeric prefixes require whitespace or `!` after them so words like `wkwk` are not matched.
pub fn strip_command_prefix<'a>(
    custom_prefix: Option<&str>,
    content: &'a str,
) -> Option<(&'a str, &'a str)> {
    let candidates: Vec<&str> = match custom_prefix {
        Some(p) if !p.is_empty() => vec![p],
        _ => DEFAULT_PREFIXES.to_vec(),
    };

    for prefix in candidates {
        if content.len() < prefix.len() || !content.is_char_boundary(prefix.len()) {
            continue;
        }
        if !content[..prefix.len()].eq_ignore_ascii_case(prefix) {
            continue;
        }

        let after_prefix = &content[prefix.len()..];
        let ends_alnum = prefix
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric());

        let rest = if ends_alnum {
            if let Some(after_bang) = after_prefix.strip_prefix('!') {
                after_bang.trim_start()
            } else if after_prefix.starts_with(char::is_whitespace) {
                after_prefix.trim_start()
            } else {
                continue;
            }
        } else {
            after_prefix.trim_start()
        };

        if rest.is_empty() {
            continue;
        }

        let split_idx = content.len() - rest.len();
        return Some(content.split_at(split_idx));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::{strip_command_prefix, PersistedState};
    use crate::config::{load_toml, CharacterEntry, CharactersConfig};
    use std::path::Path;

    #[test]
    fn default_prefixes_match_with_boundary_and_ignore_wkwk() {
        assert_eq!(strip_command_prefix(None, "wk help"), Some(("wk ", "help")));
        assert_eq!(
            strip_command_prefix(None, "WW say halo"),
            Some(("WW ", "say halo"))
        );
        assert_eq!(
            strip_command_prefix(None, "wk!join"),
            Some(("wk!", "join"))
        );
        assert_eq!(strip_command_prefix(None, "wkwk ngakak"), None);
        assert_eq!(strip_command_prefix(None, "wk"), None);
    }

    #[test]
    fn custom_symbol_prefix_matches_directly() {
        assert_eq!(
            strip_command_prefix(Some("!"), "!say hi"),
            Some(("!", "say hi"))
        );
        assert_eq!(strip_command_prefix(Some("!"), "wk help"), None);
    }

    #[test]
    fn characters_toml_loads_all_requested_voices() {
        let cfg: CharactersConfig = load_toml(Path::new("characters.toml")).unwrap();
        for key in [
            "kiyo",
            "kiibo",
            "glados",
            "deku",
            "bakugo",
            "todoroki",
            "allmight",
            "uraraka",
            "spongebob",
            "mickey",
            "prabowo",
            "jokowi",
            "usagi",
        ] {
            assert!(cfg.characters.contains_key(key), "missing character {key}");
        }
    }

    #[test]
    fn persisted_state_defaults_backward_compatibly() {
        let state: PersistedState = serde_json::from_str("{}").unwrap();
        assert!(state.allowed_voice_channels.is_empty());
        assert!(state.guild_character_volumes.is_empty());
        assert!(state.guild_character_speeds.is_empty());
        assert!(state.update_channels.is_empty());

        let entry = CharacterEntry {
            display_name: "Test".into(),
            franchise: "Test".into(),
            provider: "fish".into(),
            model_token: "abc".into(),
            fish_reference_id: Some("abc".into()),
            volume: Some(0.8),
            speed: Some(1.2),
        };
        assert_eq!(entry.volume, Some(0.8));
        assert_eq!(entry.speed, Some(1.2));
    }
}
