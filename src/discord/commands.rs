use std::collections::HashMap;

use poise::serenity_prelude::{self as serenity, ChannelId};

use crate::config::{save_toml, CharacterEntry};
use crate::discord::voice::{join_vc, leave_vc, speak_in_guild, SpeakRequest};
use crate::discord::{Context, Error};
use crate::text::pronounce::PronounceMode;

async fn autocomplete_character<'a>(
    ctx: Context<'a>,
    partial: &'a str,
) -> impl Iterator<Item = serenity::AutocompleteChoice> + 'a {
    let query = partial.to_ascii_lowercase();
    let chars = ctx.data().characters.read().await;
    chars
        .characters
        .iter()
        .filter(|(key, entry)| {
            key.to_ascii_lowercase().contains(&query)
                || entry.display_name.to_ascii_lowercase().contains(&query)
        })
        .take(25)
        .map(|(key, entry)| {
            serenity::AutocompleteChoice::new(
                format!("{} ({})", entry.display_name, entry.franchise),
                key.clone(),
            )
        })
        .collect::<Vec<_>>()
        .into_iter()
}

/// Join your current voice channel.
#[poise::command(slash_command, guild_only)]
pub async fn join(ctx: Context<'_>) -> Result<(), Error> {
    // Defer immediately so Discord's 3-second interaction window never expires during VC handshake.
    ctx.defer().await?;

    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?;
    let channel_id = {
        let guild = ctx.guild().ok_or("Guild not cached")?;
        guild
            .voice_states
            .get(&ctx.author().id)
            .and_then(|vs| vs.channel_id)
    };

    let Some(channel_id) = channel_id else {
        ctx.say("Nya~? You're not in a voice channel yet! Hop into one first and call me again, okay~?")
            .await?;
        return Ok(());
    };

    match join_vc(ctx.serenity_context(), guild_id, channel_id).await {
        Ok(()) => {
            ctx.say(format!(
                "Nyahello~! *hops into <#{channel_id}> and curls up* Ready to meow your messages, nya~!"
            ))
            .await?;
        }
        Err(err) => {
            ctx.say(format!(
                "Hiss~! I couldn't sneak into <#{channel_id}>, nya... ({err})"
            ))
            .await?;
        }
    }
    Ok(())
}

/// Leave the current voice channel.
#[poise::command(slash_command, guild_only)]
pub async fn leave(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?;
    let left = leave_vc(ctx.serenity_context(), ctx.data(), guild_id).await?;
    if left {
        ctx.say("*stretches and hops out of VC* Bye-bye for now, nya~!")
            .await?;
    } else {
        ctx.say("Nya? I'm not even in a voice channel right now~!")
            .await?;
    }
    Ok(())
}

/// Set or clear your personal spoken TTS nickname (instead of your long Discord username).
#[poise::command(slash_command, guild_only)]
pub async fn setnickname(
    ctx: Context<'_>,
    #[description = "Short nickname for TTS to say (leave empty to reset)"] name: Option<String>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let user_id = ctx.author().id.get();
    let reply = {
        let mut persisted = ctx.data().persisted.write().await;
        match name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
            Some(clean) => {
                let capped: String = clean.chars().take(32).collect();
                persisted.user_nicknames.insert(user_id, capped.clone());
                format!("Purr~! Whiskers will call you **{capped}** from now on, nya~")
            }
            None => {
                persisted.user_nicknames.remove(&user_id);
                "Okay, nya~! Forgot your custom nickname—I'll just use your Discord name again~"
                    .to_string()
            }
        }
    };
    ctx.data().save_persisted().await;
    ctx.say(reply).await?;
    Ok(())
}

/// Bind a text channel so normal messages sent there are spoken in VC (use // to chat silently).
#[poise::command(slash_command, guild_only)]
pub async fn setchannel(
    ctx: Context<'_>,
    #[description = "Text channel that triggers TTS (defaults to current channel)"]
    channel: Option<serenity::GuildChannel>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    let target: ChannelId = channel.map(|c| c.id).unwrap_or_else(|| ctx.channel_id());

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted.trigger_channels.insert(guild_id, target.get());
    }
    ctx.data().save_persisted().await;

    ctx.say(format!(
        "*perks ears* Listening closely to <#{target}> now, nya~! Start any message with `//` if you wanna whisper without me reading it~"
    ))
    .await?;
    Ok(())
}

/// Unbind the trigger channel for this server.
#[poise::command(slash_command, guild_only)]
pub async fn clearchannel(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    let removed = {
        let mut persisted = ctx.data().persisted.write().await;
        persisted.trigger_channels.remove(&guild_id).is_some()
    };
    ctx.data().save_persisted().await;

    if removed {
        ctx.say("Stopped watching the trigger channel, nya~!").await?;
    } else {
        ctx.say("Nya? There wasn't a trigger channel set here anyway~")
            .await?;
    }
    Ok(())
}

/// Pick your personal AI character voice (South Park + any custom added voices).
#[poise::command(slash_command, guild_only)]
pub async fn character(
    ctx: Context<'_>,
    #[description = "Character to speak as"]
    #[autocomplete = "autocomplete_character"]
    name: String,
) -> Result<(), Error> {
    ctx.defer().await?;
    let entry = {
        let chars = ctx.data().characters.read().await;
        chars.characters.get(&name).cloned()
    };

    let Some(entry) = entry else {
        ctx.say(format!(
            "Mrow? I don't know `{name}` yet, nya! Check `/characters` to see who I can purr-tend to be~"
        ))
        .await?;
        return Ok(());
    };

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted
            .user_characters
            .insert(ctx.author().id.get(), name.clone());
    }
    ctx.data().save_persisted().await;

    ctx.say(format!(
        "Purrfect~! You're speaking as **{}** (`{name}`) now, nya~",
        entry.display_name
    ))
    .await?;
    Ok(())
}

/// List all characters currently available in characters.toml.
#[poise::command(slash_command)]
pub async fn characters(ctx: Context<'_>) -> Result<(), Error> {
    let lines = {
        let chars = ctx.data().characters.read().await;
        chars
            .characters
            .iter()
            .map(|(key, entry)| {
                format!("• `{key}` — **{}** ({})", entry.display_name, entry.franchise)
            })
            .collect::<Vec<_>>()
    };

    if lines.is_empty() {
        ctx.say("Nya... `characters.toml` is totally empty right now~")
            .await?;
    } else {
        ctx.say(format!(
            "**Whiskers' Voice Box (nya~):**\n{}",
            lines.join("\n")
        ))
        .await?;
    }
    Ok(())
}

/// Search Fish Audio (live) and FakeYou (cached) voice catalogs to add new characters.
#[poise::command(slash_command)]
pub async fn searchvoice(
    ctx: Context<'_>,
    #[description = "Search query (e.g. deku, spongebob, randy)"] query: String,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let trimmed = query.trim();
    let q = trimmed.to_ascii_lowercase();

    let mut sections = Vec::new();

    if let Ok(fish_hits) = crate::tts::fish::FishAudioProvider::search_models(trimmed, 6).await {
        if !fish_hits.is_empty() {
            let lines = fish_hits
                .into_iter()
                .map(|v| format!("• **{}** (`{}`) — `{}`", v.title, v.language, v.token))
                .collect::<Vec<_>>()
                .join("\n");
            sections.push(format!("**Fish Audio (`provider = fish`):**\n{lines}"));
        }
    }

    let fy_matches = {
        let catalog = ctx.data().voice_catalog.read().await;
        catalog
            .iter()
            .filter(|v| v.title.to_ascii_lowercase().contains(&q))
            .take(5)
            .map(|v| format!("• **{}** (`{}`) — `{}`", v.title, v.language, v.token))
            .collect::<Vec<_>>()
    };
    if !fy_matches.is_empty() {
        sections.push(format!(
            "**FakeYou (`provider = fakeyou`):**\n{}",
            fy_matches.join("\n")
        ));
    }

    if sections.is_empty() {
        ctx.say(format!(
            "*sniffs around* Nya... couldn't find any voices matching `{query}`~"
        ))
        .await?;
    } else {
        ctx.say(format!(
            "{}\n\nPurr~ Use `/addcharacter` with a token to save one to my collar!",
            sections.join("\n\n")
        ))
        .await?;
    }
    Ok(())
}

/// Add a new character from Fish Audio or FakeYou into characters.toml without restarting.
#[poise::command(slash_command, guild_only)]
pub async fn addcharacter(
    ctx: Context<'_>,
    #[description = "Short key (e.g. deku, randy)"] key: String,
    #[description = "Display name (e.g. Izuku Midoriya)"] display_name: String,
    #[description = "Voice ID / token (from /searchvoice)"] model_token: String,
    #[description = "Provider: fish (recommended) or fakeyou"] provider: Option<String>,
    #[description = "Show / franchise label"] franchise: Option<String>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let clean_key = key.trim().to_ascii_lowercase().replace(' ', "_");
    if clean_key.is_empty() {
        ctx.say("Nya! The character key can't be empty~").await?;
        return Ok(());
    }

    let chosen_provider = provider
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| p == "fish" || p == "fakeyou" || p == "auto")
        .unwrap_or_else(|| "fish".to_string());
    let clean_token = model_token.trim().to_string();

    let entry = CharacterEntry {
        display_name: display_name.trim().to_string(),
        franchise: franchise
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| "Custom".to_string()),
        provider: chosen_provider.clone(),
        model_token: clean_token.clone(),
        fish_reference_id: if chosen_provider == "fish" {
            Some(clean_token)
        } else {
            None
        },
    };

    {
        let mut chars = ctx.data().characters.write().await;
        chars.characters.insert(clean_key.clone(), entry.clone());
        save_toml(&ctx.data().characters_path, &*chars)?;
    }

    ctx.say(format!(
        "*bats at yarn* Saved **{}** (`{clean_key}`, `{chosen_provider}`) to `characters.toml`, nya~!",
        entry.display_name
    ))
    .await?;
    Ok(())
}

/// Speak a line once in VC using your active character (or an override).
#[poise::command(slash_command, guild_only)]
pub async fn say(
    ctx: Context<'_>,
    #[description = "Text to speak (supports English + Indonesian)"] text: String,
    #[description = "Optional one-off character override"]
    #[autocomplete = "autocomplete_character"]
    character: Option<String>,
) -> Result<(), Error> {
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?;
    let user_id = ctx.author().id.get();

    if let Err(wait_secs) = ctx.data().check_and_stamp_cooldown(user_id).await {
        ctx.say(format!(
            "Whoa, slow down kitty~! Wait {wait_secs}s before making me talk again, nya~"
        ))
        .await?;
        return Ok(());
    }

    ctx.defer_ephemeral().await?;

    let fallback_name = ctx
        .author()
        .global_name
        .as_deref()
        .unwrap_or(&ctx.author().name);

    match speak_in_guild(
        ctx.serenity_context(),
        ctx.data(),
        SpeakRequest {
            guild_id,
            user_id,
            fallback_display_name: fallback_name,
            raw_text: &text,
            mention_names: &HashMap::new(),
            character_override: character.as_deref(),
            announce_speaker_if_changed: false,
        },
    )
    .await
    {
        Ok(backend) => {
            ctx.say(format!("Purr~ Queued your line via `{backend}`, nya~!"))
                .await?;
        }
        Err(err) => {
            ctx.say(format!("Mrow... I couldn't say that, nya: {err}"))
                .await?;
        }
    }

    Ok(())
}

/// Set your pronunciation normalization mode: auto (EN+ID), indo, or raw.
#[poise::command(slash_command)]
pub async fn pronounce(
    ctx: Context<'_>,
    #[description = "auto | indo | raw"] mode: String,
) -> Result<(), Error> {
    ctx.defer().await?;
    let parsed = match mode.trim().to_ascii_lowercase().as_str() {
        "auto" => PronounceMode::Auto,
        "indo" => PronounceMode::Indo,
        "raw" => PronounceMode::Raw,
        _ => {
            ctx.say("Nya? Pick one of `auto`, `indo`, or `raw`, please~")
                .await?;
            return Ok(());
        }
    };

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted
            .user_pronounce_modes
            .insert(ctx.author().id.get(), parsed);
    }
    ctx.data().save_persisted().await;

    ctx.say(format!(
        "Gotcha, nya~! Pronunciation mode is now `{parsed}`~"
    ))
    .await?;
    Ok(())
}

/// Teach the pronunciation dictionary a custom word -> phonetic spelling.
#[poise::command(slash_command)]
pub async fn dict(
    ctx: Context<'_>,
    #[description = "Word as typed (e.g. anjir)"] word: String,
    #[description = "Phonetic spelling (e.g. ahn-jeer)"] phonetic: String,
) -> Result<(), Error> {
    ctx.defer().await?;
    let key = word.trim().to_ascii_lowercase();
    let val = phonetic.trim().to_string();
    if key.is_empty() || val.is_empty() {
        ctx.say("Nya! Both `word` and `phonetic` need something in them~")
            .await?;
        return Ok(());
    }

    {
        let mut p_cfg = ctx.data().pronunciation.write().await;
        p_cfg.custom_overrides.insert(key.clone(), val.clone());
        save_toml(&ctx.data().pronunciation_path, &*p_cfg)?;
    }

    ctx.say(format!(
        "*writes on paw pad* Learned `{key}` -> `{val}`, nya~!"
    ))
    .await?;
    Ok(())
}

/// Skip the currently playing TTS clip.
#[poise::command(slash_command, guild_only)]
pub async fn skip(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?;
    let Some(manager) = songbird::get(ctx.serenity_context()).await else {
        ctx.say("Hiss~ Voice manager isn't ready right now, nya...")
            .await?;
        return Ok(());
    };
    if let Some(call_lock) = manager.get(guild_id) {
        let call = call_lock.lock().await;
        let _ = call.queue().skip();
        ctx.say("*bats the track away* Skipped that clip, nya~!")
            .await?;
    } else {
        ctx.say("Nya? I'm not even in a voice channel~").await?;
    }
    Ok(())
}

/// Stop playback and clear the TTS queue.
#[poise::command(slash_command, guild_only)]
pub async fn stop(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?;
    let Some(manager) = songbird::get(ctx.serenity_context()).await else {
        ctx.say("Hiss~ Voice manager isn't ready right now, nya...")
            .await?;
        return Ok(());
    };
    if let Some(call_lock) = manager.get(guild_id) {
        let call = call_lock.lock().await;
        call.queue().stop();
        drop(call);
        ctx.data().clear_last_speaker(guild_id.get()).await;
        ctx.say("*stops and shakes fur* All quiet now, nya~! Cleared the queue~")
            .await?;
    } else {
        ctx.say("Nya? I'm not even in a voice channel~").await?;
    }
    Ok(())
}

/// Toggle whether Whiskers automatically joins a voice channel when someone is inside.
#[poise::command(slash_command, guild_only)]
pub async fn autojoin(
    ctx: Context<'_>,
    #[description = "true to auto-join when someone enters VC, false for manual /join only"]
    enabled: bool,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted.auto_join.insert(guild_id, enabled);
    }
    ctx.data().save_persisted().await;

    if enabled {
        ctx.say("Purr~! Auto-join is **ON**, nya! I'll hop in whenever someone's in VC~")
            .await?;
    } else {
        ctx.say("Okay, nya~ Auto-join is **OFF**. Just call `/join` when you want me!")
            .await?;
    }
    Ok(())
}

pub fn all_commands() -> Vec<poise::Command<std::sync::Arc<crate::state::AppState>, Error>> {
    vec![
        join(),
        leave(),
        autojoin(),
        setnickname(),
        setchannel(),
        clearchannel(),
        character(),
        characters(),
        searchvoice(),
        addcharacter(),
        say(),
        pronounce(),
        dict(),
        skip(),
        stop(),
    ]
}
