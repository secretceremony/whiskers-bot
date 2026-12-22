use std::collections::HashMap;
use std::sync::Arc;

use poise::serenity_prelude::{self as serenity, ChannelId, FullEvent, Guild, UserId};

use crate::discord::cards;
use crate::discord::voice::{join_vc, leave_vc, speak_in_guild, SpeakRequest};
use crate::discord::Error;
use crate::state::{strip_command_prefix, AppState};
use crate::updates;

/// Central Serenity handler for help controls, trigger-channel TTS and voice activity.
pub async fn handle_event(
    ctx: &serenity::Context,
    event: &FullEvent,
    _framework: poise::FrameworkContext<'_, Arc<AppState>, Error>,
    state: &Arc<AppState>,
) -> Result<(), Error> {
    match event {
        FullEvent::InteractionCreate {
            interaction: serenity::Interaction::Component(click),
        } => {
            super::cards::handle(ctx, click, state).await?;
        }
        FullEvent::GuildCreate { guild, .. } => {
            on_guild_create(ctx, state, guild).await;
        }
        FullEvent::Message { new_message } => {
            on_message(ctx, state, new_message).await;
        }
        FullEvent::VoiceStateUpdate { old, new } => {
            on_voice_state_update(ctx, state, old.as_ref(), new).await;
        }
        _ => {}
    }
    Ok(())
}

fn vc_allowed_in_list(allowed_vcs: &[u64], channel_id: ChannelId) -> bool {
    allowed_vcs.is_empty() || allowed_vcs.contains(&channel_id.get())
}

/// Find an allowed voice channel with a non-bot user (preferring `preferred_user`'s VC if allowed).
fn find_occupied_vc(
    guild: &Guild,
    bot_user_id: UserId,
    preferred_user: Option<UserId>,
    allowed_vcs: &[u64],
) -> Option<ChannelId> {
    if let Some(uid) = preferred_user {
        if let Some(ch) = guild.voice_states.get(&uid).and_then(|vs| vs.channel_id) {
            if vc_allowed_in_list(allowed_vcs, ch) {
                return Some(ch);
            }
        }
    }

    guild.voice_states.values().find_map(|vs| {
        if vs.user_id == bot_user_id {
            return None;
        }
        let ch = vs.channel_id?;
        if !vc_allowed_in_list(allowed_vcs, ch) {
            return None;
        }
        let is_human = guild
            .members
            .get(&vs.user_id)
            .is_none_or(|m| !m.user.bot);
        is_human.then_some(ch)
    })
}

async fn maybe_announce_update(ctx: &serenity::Context, state: &Arc<AppState>, guild_id: u64) {
    {
        let mut seen = state.announced_guilds_this_run.write().await;
        if !seen.insert(guild_id) {
            return;
        }
    }

    let build_id = updates::current_build_id();
    let target_channel = {
        let guard = state.persisted.read().await;
        let enabled = guard
            .update_notices_enabled
            .get(&guild_id)
            .copied()
            .unwrap_or(true);
        if !enabled {
            return;
        }
        if guard
            .guild_announced_builds
            .get(&guild_id)
            .is_some_and(|v| v == &build_id)
        {
            return;
        }
        guard
            .update_channels
            .get(&guild_id)
            .copied()
            .or_else(|| guard.trigger_channels.get(&guild_id).copied())
    };

    let Some(channel_id) = target_channel else {
        return;
    };

    match cards::send_update_notice(ctx, ChannelId::new(channel_id)).await {
        Ok(()) => {
            {
                let mut guard = state.persisted.write().await;
                guard.guild_announced_builds.insert(guild_id, build_id);
            }
            state.save_persisted().await;
            tracing::info!("Sent update notice to channel {channel_id} in guild {guild_id}");
        }
        Err(err) => {
            tracing::warn!(
                "Failed to send update notice to channel {channel_id} in guild {guild_id}: {err}"
            );
        }
    }
}

async fn on_guild_create(ctx: &serenity::Context, state: &Arc<AppState>, guild: &Guild) {
    maybe_announce_update(ctx, state, guild.id.get()).await;

    if !state.is_auto_join_enabled(guild.id.get()).await {
        return;
    }
    let already_in_vc = songbird::get(ctx)
        .await
        .is_some_and(|mgr| mgr.get(guild.id).is_some());
    if already_in_vc {
        return;
    }

    let allowed_vcs = state.allowed_vcs(guild.id.get()).await;
    let bot_user_id = ctx.cache.current_user().id;
    if let Some(vc_id) = find_occupied_vc(guild, bot_user_id, None, &allowed_vcs) {
        tracing::info!(
            "Auto-joining VC {} in guild {} on startup (someone is inside)",
            vc_id.get(),
            guild.id.get()
        );
        if let Err(err) = join_vc(ctx, guild.id, vc_id).await {
            tracing::warn!("Startup auto-join failed in guild {}: {err}", guild.id.get());
        }
    }
}

async fn on_message(ctx: &serenity::Context, state: &Arc<AppState>, msg: &serenity::Message) {
    if msg.author.bot {
        return;
    }
    let Some(guild_id) = msg.guild_id else {
        return;
    };

    // Only react if this channel is configured as the guild's TTS trigger channel.
    let is_trigger_channel = {
        let guard = state.persisted.read().await;
        guard.trigger_channels.get(&guild_id.get()).copied() == Some(msg.channel_id.get())
    };
    if !is_trigger_channel {
        return;
    }

    // Respect silent prefix and bot command prefixes early before auto-joining or consuming cooldown.
    let trimmed = msg.content.trim();
    if trimmed.is_empty() || trimmed.starts_with("//") {
        return;
    }

    let custom_prefix = state.get_guild_prefix(Some(guild_id.get())).await;
    if strip_command_prefix(custom_prefix.as_deref(), trimmed).is_some() {
        return;
    }

    let bot_id = ctx.cache.current_user().id.get();
    if trimmed.starts_with(&format!("<@{bot_id}>")) || trimmed.starts_with(&format!("<@!{bot_id}>")) {
        return;
    }

    let in_vc = songbird::get(ctx)
        .await
        .is_some_and(|mgr| mgr.get(guild_id).is_some());
    if !in_vc {
        if !state.is_auto_join_enabled(guild_id.get()).await {
            return;
        }
        let allowed_vcs = state.allowed_vcs(guild_id.get()).await;
        let bot_user_id = ctx.cache.current_user().id;
        let target_vc = ctx
            .cache
            .guild(guild_id)
            .and_then(|g| find_occupied_vc(&g, bot_user_id, Some(msg.author.id), &allowed_vcs));
        let Some(vc_id) = target_vc else {
            return;
        };
        if let Err(err) = join_vc(ctx, guild_id, vc_id).await {
            tracing::warn!("Auto-join on message failed in guild {}: {err}", guild_id.get());
            return;
        }
    }

    let user_id = msg.author.id.get();
    if let Err(wait_secs) = state.check_and_stamp_cooldown(user_id).await {
        tracing::debug!("Cooldown active for user {user_id} ({wait_secs}s left)");
        return;
    }

    // Build mention -> TTS nickname lookup for @mentions in the message.
    let mut mention_names = HashMap::new();
    for user in &msg.mentions {
        let fallback = user.global_name.as_deref().unwrap_or(&user.name);
        let nick = state.resolve_nickname(user.id.get(), fallback).await;
        mention_names.insert(user.id.get(), nick);
    }

    let fallback_name = msg
        .author
        .global_name
        .as_deref()
        .unwrap_or(&msg.author.name);

    match speak_in_guild(
        ctx,
        state,
        SpeakRequest {
            guild_id,
            user_id,
            fallback_display_name: fallback_name,
            raw_text: &msg.content,
            mention_names: &mention_names,
            character_override: None,
            announce_speaker_if_changed: true,
        },
    )
    .await
    {
        Ok(outcome) => {
            if outcome.truncated {
                let _ = msg
                    .reply(
                        ctx,
                        format!(
                            "Mrow~ Your message was **{}** chars (limit is **{}**), so I clipped the rest, nya~",
                            outcome.original_chars, outcome.max_chars
                        ),
                    )
                    .await;
            }
        }
        Err(err) => {
            tracing::warn!("Trigger TTS failed in guild {}: {err}", guild_id.get());
        }
    }
}

async fn on_voice_state_update(
    ctx: &serenity::Context,
    state: &Arc<AppState>,
    old_state: Option<&serenity::VoiceState>,
    new_state: &serenity::VoiceState,
) {
    let Some(guild_id) = new_state.guild_id else {
        return;
    };
    let Some(manager) = songbird::get(ctx).await else {
        return;
    };

    let bot_user_id = ctx.cache.current_user().id;
    let Some(call_lock) = manager.get(guild_id) else {
        // Bot is not in a VC yet: auto-join when a human enters or switches into an allowed VC.
        if new_state.user_id == bot_user_id
            || new_state.member.as_ref().is_some_and(|m| m.user.bot)
        {
            return;
        }
        let old_ch = old_state.and_then(|o| o.channel_id);
        let Some(target_vc) = new_state.channel_id else {
            return;
        };
        if old_ch == Some(target_vc) || !state.is_auto_join_enabled(guild_id.get()).await {
            return;
        }
        if !state.is_vc_allowed(guild_id.get(), target_vc.get()).await {
            return;
        }
        tracing::info!(
            "Auto-joining VC {} in guild {} (user {} joined)",
            target_vc.get(),
            guild_id.get(),
            new_state.user_id.get()
        );
        if let Err(err) = join_vc(ctx, guild_id, target_vc).await {
            tracing::warn!("Auto-join failed in guild {}: {err}", guild_id.get());
        }
        return;
    };

    let bot_channel_id = {
        let call = call_lock.lock().await;
        call.current_channel()
            .map(|c| ChannelId::new(c.0.get()))
    };
    let Some(bot_channel_id) = bot_channel_id else {
        return;
    };

    let humans_remaining = ctx.cache.guild(guild_id).map(|guild| {
        guild
            .voice_states
            .values()
            .filter(|vs| vs.channel_id == Some(bot_channel_id) && vs.user_id != bot_user_id)
            .filter(|vs| {
                guild
                    .members
                    .get(&vs.user_id)
                    .is_none_or(|m| !m.user.bot)
            })
            .count()
    });

    if humans_remaining == Some(0) {
        tracing::info!("Voice channel empty in guild {}, leaving", guild_id.get());
        let _ = leave_vc(ctx, state, guild_id).await;
    }
}
