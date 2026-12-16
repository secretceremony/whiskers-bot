use std::collections::HashMap;
use std::sync::Arc;

use poise::serenity_prelude::{ChannelId, Context as SerenityContext, GuildId};
use songbird::input::Input;

use crate::state::AppState;
use crate::text::pronounce::{clean_discord_text, normalize_for_tts, PronounceMode};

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

/// Enqueue an audio input onto the guild's sequential Songbird queue.
pub async fn enqueue_audio(
    ctx: &SerenityContext,
    guild_id: GuildId,
    input: Input,
) -> Result<(), String> {
    let manager = songbird::get(ctx)
        .await
        .ok_or_else(|| "Songbird voice manager not initialized".to_string())?
        .clone();

    let call = manager
        .get(guild_id)
        .ok_or_else(|| "Bot is not connected to a voice channel".to_string())?;

    let mut handler = call.lock().await;
    handler.enqueue_input(input).await;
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

/// Shared pipeline used by both trigger-channel messages and `/say`:
/// cleans text, applies speaker-change prefix + Indo/English normalization,
/// synthesizes via FakeYou (or Fish Audio fallback), and queues in Songbird.
pub async fn speak_in_guild(
    ctx: &SerenityContext,
    state: &Arc<AppState>,
    req: SpeakRequest<'_>,
) -> Result<&'static str, String> {
    let cleaned = clean_discord_text(req.raw_text, req.mention_names, state.env.max_tts_chars)
        .ok_or_else(|| "Message was empty or ignored".to_string())?;

    let Some((_char_key, character)) = state
        .resolve_character(
            Some(req.guild_id.get()),
            req.user_id,
            req.character_override,
        )
        .await
    else {
        return Err("No characters configured in characters.toml".to_string());
    };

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
        normalize_for_tts(&cleaned, mode, &p_cfg)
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
            format!("{nick} says, {cleaned}"),
            format!("{nick} says, {normalized_body}"),
        )
    } else {
        (cleaned, normalized_body)
    };

    let (audio, backend) = state
        .tts
        .synthesize_for_character(&character, &raw_speech, &normalized_speech)
        .await
        .map_err(|err| format!("TTS synthesis failed: {err}"))?;

    enqueue_audio(ctx, req.guild_id, audio).await?;
    Ok(backend)
}
