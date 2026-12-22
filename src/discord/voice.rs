use std::collections::HashMap;
use std::sync::Arc;

use poise::serenity_prelude::{ChannelId, Context as SerenityContext, GuildId};
use songbird::input::Input;
use songbird::tracks::Track;

use crate::state::AppState;
use crate::text::pronounce::{clean_discord_text_with_meta, normalize_for_tts, PronounceMode};

/// Join the given voice channel in a guild.
pub async fn join_vc(
    ctx: &SerenityContext,
    guild_id: GuildId,
    channel_id: ChannelId,
) -> Result<(), String> {
    let manager = songbird::get(ctx)
        .await
        .ok_or_else(|| "Songbird voice manager not initialized".to_string())?
        .clone();

    manager
        .join(guild_id, channel_id)
        .await
        .map(|_| ())
        .map_err(|err| format!("Failed to join voice channel: {err}"))
}

/// Leave the voice channel in a guild and reset speaker-announcement state.
pub async fn leave_vc(
    ctx: &SerenityContext,
    state: &AppState,
    guild_id: GuildId,
) -> Result<bool, String> {
    let manager = songbird::get(ctx)
        .await
        .ok_or_else(|| "Songbird voice manager not initialized".to_string())?
        .clone();

    state.clear_last_speaker(guild_id.get()).await;
    if manager.get(guild_id).is_none() {
        return Ok(false);
    }

    manager
        .remove(guild_id)
        .await
        .map_err(|err| format!("Failed to leave voice channel: {err}"))?;
    Ok(true)
}

/// Enqueue an audio input onto the guild's sequential Songbird queue with the given volume.
pub async fn enqueue_audio(
    ctx: &SerenityContext,
    guild_id: GuildId,
    input: Input,
    volume: f32,
) -> Result<(), String> {
    let manager = songbird::get(ctx)
        .await
        .ok_or_else(|| "Songbird voice manager not initialized".to_string())?
        .clone();

    let call = manager
        .get(guild_id)
        .ok_or_else(|| "Bot is not connected to a voice channel".to_string())?;

    let mut handler = call.lock().await;
    let track = Track::from(input).volume(volume.clamp(0.05, 2.0));
    handler.enqueue(track).await;
    Ok(())
}

/// Parameters for synthesizing and queueing speech in a guild voice channel.
pub struct SpeakRequest<'a> {
    pub guild_id: GuildId,
    pub user_id: u64,
    pub fallback_display_name: &'a str,
    pub raw_text: &'a str,
    pub mention_names: &'a HashMap<u64, String>,
    pub character_override: Option<&'a str>,
    pub announce_speaker_if_changed: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct SpeakOutcome {
    pub backend: &'static str,
    pub truncated: bool,
    pub original_chars: usize,
    pub max_chars: usize,
}

/// Shared pipeline used by both trigger-channel messages and `/say`:
/// cleans text, applies speaker-change prefix + Indo/English normalization,
/// synthesizes via Fish Audio (or FakeYou fallback), and queues in Songbird with per-character volume.
pub async fn speak_in_guild(
    ctx: &SerenityContext,
    state: &Arc<AppState>,
    req: SpeakRequest<'_>,
) -> Result<SpeakOutcome, String> {
    let max_chars = state.env.max_tts_chars;
    let cleaned = clean_discord_text_with_meta(req.raw_text, req.mention_names, max_chars)
        .ok_or_else(|| "Message was empty or ignored".to_string())?;

    let Some((char_key, character)) = state
        .resolve_character(
            Some(req.guild_id.get()),
            req.user_id,
            req.character_override,
        )
        .await
    else {
        return Err("No characters configured in characters.toml".to_string());
    };

    let (volume, speed) = state
        .resolve_character_audio(Some(req.guild_id.get()), &char_key, &character)
        .await;

    let mode = {
        let guard = state.persisted.read().await;
        guard
            .user_pronounce_modes
            .get(&req.user_id)
            .copied()
            .unwrap_or(PronounceMode::Auto)
    };

    let normalized_body = {
        let p_cfg = state.pronunciation.read().await;
        normalize_for_tts(&cleaned.text, mode, &p_cfg)
    };

    let (raw_speech, normalized_speech) = if req.announce_speaker_if_changed
        && state
            .should_announce_speaker(req.guild_id.get(), req.user_id)
            .await
    {
        let nick = state
            .resolve_nickname(req.user_id, req.fallback_display_name)
            .await;
        (
            format!("{nick} says, {}", cleaned.text),
            format!("{nick} says, {normalized_body}"),
        )
    } else {
        (cleaned.text, normalized_body)
    };

    let (audio, backend) = state
        .tts
        .synthesize_for_character(&character, &raw_speech, &normalized_speech, Some(speed))
        .await
        .map_err(|err| format!("TTS synthesis failed: {err}"))?;

    enqueue_audio(ctx, req.guild_id, audio, volume).await?;
    Ok(SpeakOutcome {
        backend,
        truncated: cleaned.truncated,
        original_chars: cleaned.original_chars,
        max_chars,
    })
}
