use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use poise::serenity_prelude::{self as serenity, ChannelId};

use crate::config::{save_toml, CharacterEntry};
use crate::discord::cards::{
    self, Status,
    Visibility::{Ephemeral, Public},
    REPO_URL,
};
use crate::discord::voice::{join_vc, leave_vc, speak_in_guild, SpeakRequest};
use crate::discord::{Context, Error};
use crate::state::SearchResultChoice;
use crate::text::pronounce::PronounceMode;

struct PresetLine {
    key: &'static str,
    character: &'static str,
    line: &'static str,
}

const PRESETS: &[PresetLine] = &[
    PresetLine {
        key: "authoritah",
        character: "cartman",
        line: "Respect my authoritah!",
    },
    PresetLine {
        key: "omg_kenny",
        character: "stan",
        line: "Oh my God, they killed Kenny!",
    },
    PresetLine {
        key: "bastards",
        character: "kyle",
        line: "You bastards!",
    },
    PresetLine {
        key: "storm",
        character: "vergil",
        line: "I am the storm that is approaching!",
    },
    PresetLine {
        key: "jackpot",
        character: "dante",
        line: "Jackpot!",
    },
    PresetLine {
        key: "yare",
        character: "jotaro",
        line: "Yare yare daze.",
    },
    PresetLine {
        key: "kono_dio",
        character: "dio",
        line: "Kono Dio da!",
    },
    PresetLine {
        key: "upupupu",
        character: "monokuma",
        line: "Upupupu! It's punishment time!",
    },
    PresetLine {
        key: "cipher",
        character: "bill",
        line: "Remember! Reality is an illusion, the universe is a hologram, buy gold, bye!",
    },
    PresetLine {
        key: "wonderhoy",
        character: "emu",
        line: "Wonderhoy!",
    },
    PresetLine {
        key: "yaha",
        character: "usagi",
        line: "Una! Yaha!",
    },
    PresetLine {
        key: "cake",
        character: "glados",
        line: "The cake is a lie.",
    },
    PresetLine {
        key: "plus_ultra",
        character: "allmight",
        line: "Go beyond! Plus Ultra!",
    },
    PresetLine {
        key: "im_ready",
        character: "spongebob",
        line: "I'm ready! I'm ready!",
    },
];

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
                || entry.franchise.to_ascii_lowercase().contains(&query)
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

async fn autocomplete_franchise<'a>(
    ctx: Context<'a>,
    partial: &'a str,
) -> impl Iterator<Item = serenity::AutocompleteChoice> + 'a {
    let query = partial.to_ascii_lowercase();
    let chars = ctx.data().characters.read().await;
    let mut franchises: Vec<String> = chars
        .characters
        .values()
        .map(|c| c.franchise.clone())
        .collect();
    franchises.sort();
    franchises.dedup();
    franchises
        .into_iter()
        .filter(|f| f.to_ascii_lowercase().contains(&query))
        .take(25)
        .map(|f| serenity::AutocompleteChoice::new(f.clone(), f))
        .collect::<Vec<_>>()
        .into_iter()
}

async fn autocomplete_preset<'a>(
    _ctx: Context<'a>,
    partial: &'a str,
) -> impl Iterator<Item = serenity::AutocompleteChoice> + 'a {
    let query = partial.to_ascii_lowercase();
    PRESETS
        .iter()
        .filter(|p| {
            p.key.contains(&query)
                || p.character.contains(&query)
                || p.line.to_ascii_lowercase().contains(&query)
        })
        .take(25)
        .map(|p| {
            serenity::AutocompleteChoice::new(
                format!("{} [{}] — {}", p.key, p.character, p.line),
                p.key,
            )
        })
        .collect::<Vec<_>>()
        .into_iter()
}

fn build_help_text(prefix_hint: &str) -> String {
    format!(
        "**Nyahello~! I'm Whiskers, your AI-character TTS catgirl~** :cat:\n\
        Use `/slash` commands or a text prefix (e.g. {prefix_hint})!\n\n\
        **Quick Start (3 steps):**\n\
        1. Hop into a voice channel (I auto-join, or use `/join`).\n\
        2. Pick your voice with `/character` (type a fandom like `sekai`, `dmc`, `dangan`, `chiikawa`, `jojo`, `gravity`, `south park`).\n\
        3. Type in the trigger channel! Start with `//` to whisper silently without TTS.\n\n\
        **Voice & Character Commands:**\n\
        • `/character [name]` (`char`) • `/characters [fandom]` (`chars`) • `/randomchar` (`random`)\n\
        • `/volume [percent] [char]` (`vol`) • `/speed [mult] [char]`\n\
        • `/setnickname [name]` (`nick`) — short name Whiskers announces for you\n\
        • `/say <text>` — speak once • `/sayas <char> <text>` — one-off voice • `/preset [key]` — catchphrases\n\
        • `/searchvoice <query>` & `/addcharacter` — search & equip Fish Audio / FakeYou live!\n\
        • `/skip` • `/stop` • `/myinfo` (`whoami`)\n\n\
        **Setup & Indo/EN Pronunciation:**\n\
        • `/join` • `/leave` • `/autojoin <true|false>` • `/allowvc` • `/removevc`\n\
        • `/setchannel` • `/clearchannel` • `/setupdatechannel` • `/clearupdatechannel` • `/setprefix`\n\
        • `/pronounce <auto|indo|raw>` • `/dict <word> <phonetic>`\n\n\
        **Pro Tips:**\n\
        • Add Fish Audio emotion cues right in chat: `(laughing)`, `(angry)`, `(whispering)`, `(sighing)`!\n\
        • Open-source repo: {REPO_URL}"
    )
}

/// Show Whiskers' quick guide, commands, tips, and GitHub repo link.
#[poise::command(slash_command, prefix_command, aliases("guide"))]
pub async fn help(ctx: Context<'_>) -> Result<(), Error> {
    let custom_prefix = ctx
        .data()
        .get_guild_prefix(ctx.guild_id().map(|g| g.get()))
        .await;
    if !cards::try_help(ctx, custom_prefix.as_deref()).await? {
        let prefix_hint = match custom_prefix {
            Some(p) => format!("`{p} help`"),
            None => "`wk help`, `ww say halo`".to_string(),
        };
        ctx.send(
            poise::CreateReply::default()
                .content(build_help_text(&prefix_hint))
                .allowed_mentions(serenity::CreateAllowedMentions::new()),
        )
        .await?;
    }
    Ok(())
}

/// Show your current TTS character, nickname, pronunciation mode, and server settings.
#[poise::command(slash_command, prefix_command, aliases("whoami"))]
pub async fn myinfo(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let user_id = ctx.author().id.get();
    let guild_id = ctx.guild_id().map(|g| g.get());
    let fallback_name = ctx
        .author()
        .global_name
        .as_deref()
        .unwrap_or(&ctx.author().name);

    let nick = ctx.data().resolve_nickname(user_id, fallback_name).await;
    let resolved_char = ctx
        .data()
        .resolve_character(guild_id, user_id, None)
        .await;
    let char_info = match &resolved_char {
        Some((k, e)) => {
            let (vol, spd) = ctx
                .data()
                .resolve_character_audio(guild_id, k, e)
                .await;
            format!(
                "**{}** (`{k}`, {}, vol `{}%`, speed `{spd:.2}x`)",
                e.display_name,
                e.franchise,
                (vol * 100.0).round() as u32
            )
        }
        None => "None".to_string(),
    };

    let (mode, trigger_ch, auto_join, prefix, allowed_vcs_str, update_ch_str) = {
        let persisted = ctx.data().persisted.read().await;
        let mode = persisted
            .user_pronounce_modes
            .get(&user_id)
            .copied()
            .unwrap_or(PronounceMode::Auto);
        let trigger = guild_id
            .and_then(|g| persisted.trigger_channels.get(&g).copied())
            .map(|c| format!("<#{c}>"))
            .unwrap_or_else(|| "Not set (`/setchannel`)".to_string());
        let aj = guild_id
            .and_then(|g| persisted.auto_join.get(&g).copied())
            .unwrap_or(true);
        let px = guild_id
            .and_then(|g| persisted.guild_prefixes.get(&g).cloned())
            .unwrap_or_else(|| "wk / ww (default)".to_string());
        let vcs = guild_id
            .and_then(|g| persisted.allowed_voice_channels.get(&g))
            .filter(|v| !v.is_empty())
            .map(|v| {
                v.iter()
                    .map(|id| format!("<#{id}>"))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_else(|| "Any VC".to_string());
        let upd = match guild_id {
            Some(g) => {
                let enabled = persisted
                    .update_notices_enabled
                    .get(&g)
                    .copied()
                    .unwrap_or(true);
                if !enabled {
                    "Off (`/setupdatechannel`)".to_string()
                } else if let Some(ch) = persisted.update_channels.get(&g) {
                    format!("<#{ch}>")
                } else if let Some(ch) = persisted.trigger_channels.get(&g) {
                    format!("<#{ch}> (trigger channel)")
                } else {
                    "Not set (`/setupdatechannel`)".to_string()
                }
            }
            None => "N/A".to_string(),
        };
        (mode, trigger, aj, px, vcs, upd)
    };

    cards::rich(
        ctx,
        "Whiskers · Your TTS Profile",
        format!(
            "**Profile for {fallback_name}**\n\
        • **Character:** {char_info}\n\
        • **TTS Nickname:** `{nick}`\n\
        • **Pronunciation:** `{mode}`\n\n\
        **Server Settings**\n\
        • **Trigger Channel:** {trigger_ch}\n\
        • **Allowed VCs:** {allowed_vcs_str}\n\
        • **Update Notices:** {update_ch_str}\n\
        • **Auto-Join VC:** `{auto_join}` • **Prefix:** `{prefix}`"
        ),
        Ephemeral,
    )
    .await
}

/// Set or reset the server's text command prefix (default accepts both `wk` and `ww`).
#[poise::command(slash_command, prefix_command, guild_only, aliases("prefix"))]
pub async fn setprefix(
    ctx: Context<'_>,
    #[description = "New prefix (e.g. wk, ww, !, or 'default' to reset)"] prefix: String,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    let cleaned = prefix.trim();
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("default") || cleaned.eq_ignore_ascii_case("reset") {
        {
            let mut persisted = ctx.data().persisted.write().await;
            persisted.guild_prefixes.remove(&guild_id);
        }
        ctx.data().save_persisted().await;
        return cards::status(
            ctx,
            Status::Success,
            "Purr~ Reset prefix back to default **`wk`** & **`ww`**, nya~!",
            Public,
        )
        .await;
    }

    if cleaned.chars().count() > 8 || cleaned.contains(char::is_whitespace) {
        return cards::status(
            ctx,
            Status::Error,
            "Nya! Keep the prefix up to 8 characters with no spaces~",
            Public,
        )
        .await;
    }

    let stored = cleaned.to_string();
    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted.guild_prefixes.insert(guild_id, stored.clone());
    }
    ctx.data().save_persisted().await;
    cards::status(
        ctx,
        Status::Success,
        format!(
        "Purr~! Server prefix is now **`{stored}`**, nya~! (Slash commands `/` still work too~)"
    ),
        Public,
    )
    .await
}

/// Join your current voice channel.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn join(ctx: Context<'_>) -> Result<(), Error> {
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

    if !ctx.data().is_vc_allowed(guild_id.get(), channel_id.get()).await {
        let allowed = ctx.data().allowed_vcs(guild_id.get()).await;
        let list = allowed
            .iter()
            .map(|id| format!("<#{id}>"))
            .collect::<Vec<_>>()
            .join(", ");
        ctx.say(format!(
            "Mrow~ I'm only allowed in selected voice channels right now: {list}. Use `/allowvc` if you want to add <#{channel_id}>, nya!"
        ))
        .await?;
        return Ok(());
    }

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
#[poise::command(slash_command, prefix_command, guild_only)]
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
#[poise::command(slash_command, prefix_command, guild_only, aliases("nick"))]
pub async fn setnickname(
    ctx: Context<'_>,
    #[description = "Short nickname for TTS to say (leave empty to reset)"]
    #[rest]
    name: Option<String>,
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
    cards::status(ctx, Status::Success, reply, Public).await
}

/// Bind a text channel so normal messages sent there are spoken in VC (use // to chat silently).
#[poise::command(slash_command, prefix_command, guild_only)]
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

    cards::status(ctx, Status::Success, format!(
        "*perks ears* Listening closely to <#{target}> now, nya~! Start any message with `//` if you wanna whisper without me reading it~"
    ), Public).await
}

/// Unbind the trigger channel for this server.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn clearchannel(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    let removed = {
        let mut persisted = ctx.data().persisted.write().await;
        persisted.trigger_channels.remove(&guild_id).is_some()
    };
    ctx.data().save_persisted().await;

    if removed {
        cards::status(
            ctx,
            Status::Success,
            "Stopped watching the trigger channel, nya~!",
            Public,
        )
        .await
    } else {
        cards::status(
            ctx,
            Status::Warning,
            "Nya? There wasn't a trigger channel set here anyway~",
            Public,
        )
        .await
    }
}

/// Pick your personal AI character voice (or omit `name` for an interactive Series -> Character menu).
#[poise::command(slash_command, prefix_command, guild_only, aliases("char"))]
pub async fn character(
    ctx: Context<'_>,
    #[description = "Character key or fandom search (leave empty for Series -> Character menu)"]
    #[autocomplete = "autocomplete_character"]
    name: Option<String>,
) -> Result<(), Error> {
    let Some(raw_name) = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) else {
        return cards::send_series_picker(ctx).await;
    };

    ctx.defer().await?;
    let lookup = raw_name.to_ascii_lowercase();
    let resolved = {
        let chars = ctx.data().characters.read().await;
        chars
            .characters
            .get(&lookup)
            .cloned()
            .map(|e| (lookup.clone(), e))
            .or_else(|| {
                chars
                    .characters
                    .iter()
                    .find(|(_, e)| e.display_name.eq_ignore_ascii_case(&lookup))
                    .map(|(k, e)| (k.clone(), e.clone()))
            })
    };

    let Some((resolved_key, entry)) = resolved else {
        return cards::status(ctx, Status::Warning, format!(
            "Mrow? I don't know `{raw_name}` yet, nya! Check `/characters` to see who I can purr-tend to be~"
        ), Public).await;
    };

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted
            .user_characters
            .insert(ctx.author().id.get(), resolved_key.clone());
    }
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        format!(
            "Purrfect~! You're speaking as **{}** (`{resolved_key}`, *{}*) now, nya~",
            entry.display_name, entry.franchise
        ),
        Public,
    )
    .await
}

/// Pick a random character voice from Whiskers' voice box!
#[poise::command(slash_command, prefix_command, guild_only, aliases("random"))]
pub async fn randomchar(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer().await?;
    let picked = {
        let chars = ctx.data().characters.read().await;
        let keys: Vec<(&String, &CharacterEntry)> = chars.characters.iter().collect();
        if keys.is_empty() {
            None
        } else {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(0);
            let idx = (nanos ^ (ctx.author().id.get() as usize)) % keys.len();
            let (k, e) = keys[idx];
            Some((k.clone(), e.clone()))
        }
    };

    let Some((key, entry)) = picked else {
        return cards::status(
            ctx,
            Status::Warning,
            "Nya... `characters.toml` is empty right now~",
            Public,
        )
        .await;
    };

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted
            .user_characters
            .insert(ctx.author().id.get(), key.clone());
    }
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        format!(
            "*rolls dice across the floor* Nya~! Fate picked **{}** (`{key}`, *{}*) for you!",
            entry.display_name, entry.franchise
        ),
        Public,
    )
    .await
}

/// Browse available characters in an interactive detailed card (optionally filter by fandom).
#[poise::command(slash_command, prefix_command, aliases("chars"))]
pub async fn characters(
    ctx: Context<'_>,
    #[description = "Optional fandom filter (e.g. South Park, Project SEKAI, Danganronpa)"]
    #[autocomplete = "autocomplete_franchise"]
    #[rest]
    franchise: Option<String>,
) -> Result<(), Error> {
    let filter = franchise
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty());

    cards::send_character_browser(ctx, filter.as_deref()).await
}

/// Play a quick iconic catchphrase in VC (or list presets if omitted).
#[poise::command(slash_command, prefix_command, guild_only, aliases("meme", "catchphrase"))]
pub async fn preset(
    ctx: Context<'_>,
    #[description = "Catchphrase preset key"]
    #[autocomplete = "autocomplete_preset"]
    key: Option<String>,
) -> Result<(), Error> {
    let Some(raw_key) = key.map(|k| k.trim().to_ascii_lowercase()).filter(|k| !k.is_empty()) else {
        let list = PRESETS
            .iter()
            .map(|p| format!("• `{}` (`{}`) — *\"{}\"*", p.key, p.character, p.line))
            .collect::<Vec<_>>()
            .join("\n");
        return cards::rich(ctx, "Whiskers' Soundboard Presets", list, Public).await;
    };

    let Some(found) = PRESETS.iter().find(|p| p.key == raw_key) else {
        ctx.say(format!(
            "Nya? Unknown preset `{raw_key}`~ Run `/preset` without arguments to see the list!"
        ))
        .await?;
        return Ok(());
    };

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
            raw_text: found.line,
            mention_names: &HashMap::new(),
            character_override: Some(found.character),
            announce_speaker_if_changed: false,
        },
    )
    .await
    {
        Ok(outcome) => {
            let clip_note = if outcome.truncated {
                format!(
                    "\n⚠️ Clipped from **{}** to **{}** chars.",
                    outcome.original_chars, outcome.max_chars
                )
            } else {
                String::new()
            };
            ctx.say(format!(
                "Purr~ Played `{}` as `{}` via `{}`, nya~!{clip_note}",
                found.key, found.character, outcome.backend
            ))
            .await?;
        }
        Err(err) => {
            ctx.say(format!("Mrow... couldn't play preset, nya: {err}"))
                .await?;
        }
    }
    Ok(())
}

/// Search Fish Audio (live) and FakeYou (cached) voice catalogs and equip/save directly.
#[poise::command(slash_command, prefix_command)]
pub async fn searchvoice(
    ctx: Context<'_>,
    #[description = "Search query (e.g. deku, spongebob, prabowo)"]
    #[rest]
    query: String,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let trimmed = query.trim();
    let q = trimmed.to_ascii_lowercase();

    let mut choices = Vec::new();

    if let Ok(fish_hits) = crate::tts::fish::FishAudioProvider::search_models(trimmed, 6).await {
        for v in fish_hits {
            choices.push(SearchResultChoice {
                provider: "fish".to_string(),
                voice: v,
            });
        }
    }

    {
        let catalog = ctx.data().voice_catalog.read().await;
        for v in catalog
            .iter()
            .filter(|v| v.title.to_ascii_lowercase().contains(&q))
            .take(4)
        {
            choices.push(SearchResultChoice {
                provider: "fakeyou".to_string(),
                voice: v.clone(),
            });
        }
    }

    if choices.is_empty() {
        cards::status(
            ctx,
            Status::Warning,
            format!("*sniffs around* Nya... couldn't find any voices matching `{query}`~"),
            Ephemeral,
        )
        .await
    } else {
        cards::send_search_picker(ctx, trimmed.to_string(), choices).await
    }
}

/// Add a new character from Fish Audio or FakeYou into characters.toml without restarting.
#[poise::command(slash_command, prefix_command, guild_only)]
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
        return cards::status(
            ctx,
            Status::Error,
            "Nya! The character key can't be empty~",
            Public,
        )
        .await;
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
        volume: None,
        speed: None,
    };

    {
        let mut chars = ctx.data().characters.write().await;
        chars.characters.insert(clean_key.clone(), entry.clone());
        save_toml(&ctx.data().characters_path, &*chars)?;
    }

    cards::status(ctx, Status::Success, format!(
        "*bats at yarn* Saved **{}** (`{clean_key}`, `{chosen_provider}`) to `characters.toml`, nya~!",
        entry.display_name
    ), Public).await
}

/// Speak a line once in VC using your active character.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn say(
    ctx: Context<'_>,
    #[description = "Text to speak (supports English + Indonesian)"]
    #[rest]
    text: String,
) -> Result<(), Error> {
    speak_command_inner(ctx, text, None).await
}

/// Speak a one-off line in VC as a specific character without changing your default.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn sayas(
    ctx: Context<'_>,
    #[description = "Character to speak as"]
    #[autocomplete = "autocomplete_character"]
    character: String,
    #[description = "Text to speak (supports English + Indonesian)"]
    #[rest]
    text: String,
) -> Result<(), Error> {
    speak_command_inner(ctx, text, Some(character)).await
}

async fn speak_command_inner(
    ctx: Context<'_>,
    text: String,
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
        Ok(outcome) => {
            let clip_note = if outcome.truncated {
                format!(
                    "\n⚠️ Your message was **{}** chars (limit is **{}**), so I clipped the end, nya~",
                    outcome.original_chars, outcome.max_chars
                )
            } else {
                String::new()
            };
            ctx.say(format!(
                "Purr~ Queued your line via `{}`, nya~!{clip_note}",
                outcome.backend
            ))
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
#[poise::command(slash_command, prefix_command)]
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
            return cards::status(
                ctx,
                Status::Error,
                "Nya? Pick one of `auto`, `indo`, or `raw`, please~",
                Public,
            )
            .await;
        }
    };

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted
            .user_pronounce_modes
            .insert(ctx.author().id.get(), parsed);
    }
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        format!("Gotcha, nya~! Pronunciation mode is now `{parsed}`~"),
        Public,
    )
    .await
}

/// Teach the pronunciation dictionary a custom word -> phonetic spelling.
#[poise::command(slash_command, prefix_command)]
pub async fn dict(
    ctx: Context<'_>,
    #[description = "Word as typed (e.g. anjir)"] word: String,
    #[description = "Phonetic spelling (e.g. ahn-jeer)"]
    #[rest]
    phonetic: String,
) -> Result<(), Error> {
    ctx.defer().await?;
    let key = word.trim().to_ascii_lowercase();
    let val = phonetic.trim().to_string();
    if key.is_empty() || val.is_empty() {
        return cards::status(
            ctx,
            Status::Error,
            "Nya! Both `word` and `phonetic` need something in them~",
            Public,
        )
        .await;
    }

    {
        let mut p_cfg = ctx.data().pronunciation.write().await;
        p_cfg.custom_overrides.insert(key.clone(), val.clone());
        save_toml(&ctx.data().pronunciation_path, &*p_cfg)?;
    }

    cards::status(
        ctx,
        Status::Success,
        format!("*writes on paw pad* Learned `{key}` -> `{val}`, nya~!"),
        Public,
    )
    .await
}

/// Skip the currently playing TTS clip.
#[poise::command(slash_command, prefix_command, guild_only)]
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
#[poise::command(slash_command, prefix_command, guild_only)]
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
#[poise::command(slash_command, prefix_command, guild_only)]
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

    let message = if enabled {
        "Purr~! Auto-join is **ON**, nya! I'll hop in whenever someone's in VC~"
    } else {
        "Okay, nya~ Auto-join is **OFF**. Just call `/join` when you want me!"
    };
    cards::status(ctx, Status::Success, message, Public).await
}

async fn resolve_target_character(
    ctx: Context<'_>,
    character: Option<String>,
) -> Option<(String, CharacterEntry)> {
    let guild_id = ctx.guild_id().map(|g| g.get());
    let user_id = ctx.author().id.get();
    if let Some(raw) = character.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()) {
        let lookup = raw.to_ascii_lowercase();
        let chars = ctx.data().characters.read().await;
        if let Some(entry) = chars.characters.get(&lookup) {
            return Some((lookup, entry.clone()));
        }
        return chars
            .characters
            .iter()
            .find(|(_, e)| e.display_name.eq_ignore_ascii_case(&lookup))
            .map(|(k, e)| (k.clone(), e.clone()));
    }
    ctx.data().resolve_character(guild_id, user_id, None).await
}

/// View or adjust a character's playback volume (10-200%, or 0 to reset) for this server.
#[poise::command(slash_command, prefix_command, guild_only, aliases("vol"))]
pub async fn volume(
    ctx: Context<'_>,
    #[description = "Volume percent (10-200, or 0 to reset to default)"] percent: Option<u16>,
    #[description = "Character key (defaults to your active character)"]
    #[autocomplete = "autocomplete_character"]
    character: Option<String>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    let Some((char_key, entry)) = resolve_target_character(ctx, character).await else {
        return cards::status(
            ctx,
            Status::Warning,
            "Mrow? I couldn't find that character, nya~",
            Public,
        )
        .await;
    };

    let Some(pct) = percent else {
        let (vol, spd) = ctx
            .data()
            .resolve_character_audio(Some(guild_id), &char_key, &entry)
            .await;
        return cards::status(
            ctx,
            Status::Success,
            format!(
                "**{}** (`{char_key}`) is currently at **{}%** volume and **{spd:.2}x** speed in this server~",
                entry.display_name,
                (vol * 100.0).round() as u32
            ),
            Public,
        )
        .await;
    };

    if pct == 0 {
        {
            let mut persisted = ctx.data().persisted.write().await;
            if let Some(map) = persisted.guild_character_volumes.get_mut(&guild_id) {
                map.remove(&char_key);
            }
        }
        ctx.data().save_persisted().await;
        let (vol, _) = ctx
            .data()
            .resolve_character_audio(Some(guild_id), &char_key, &entry)
            .await;
        return cards::status(
            ctx,
            Status::Success,
            format!(
                "Reset **{}** (`{char_key}`) back to default volume (**{}%**), nya~",
                entry.display_name,
                (vol * 100.0).round() as u32
            ),
            Public,
        )
        .await;
    }

    if !(10..=200).contains(&pct) {
        return cards::status(
            ctx,
            Status::Error,
            "Nya! Pick a volume between **10** and **200** percent (or **0** to reset)~",
            Public,
        )
        .await;
    }

    let mult = pct as f32 / 100.0;
    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted
            .guild_character_volumes
            .entry(guild_id)
            .or_default()
            .insert(char_key.clone(), mult);
    }
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        format!(
            "Purr~ Set **{}** (`{char_key}`) volume to **{pct}%** in this server, nya~!",
            entry.display_name
        ),
        Public,
    )
    .await
}

/// View or adjust a character's Fish Audio speech speed (0.5-2.0, or 0 to reset) for this server.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn speed(
    ctx: Context<'_>,
    #[description = "Speed multiplier (0.5-2.0, or 0 to reset; applies to Fish Audio)"]
    multiplier: Option<f32>,
    #[description = "Character key (defaults to your active character)"]
    #[autocomplete = "autocomplete_character"]
    character: Option<String>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    let Some((char_key, entry)) = resolve_target_character(ctx, character).await else {
        return cards::status(
            ctx,
            Status::Warning,
            "Mrow? I couldn't find that character, nya~",
            Public,
        )
        .await;
    };

    let Some(spd) = multiplier else {
        let (vol, current_spd) = ctx
            .data()
            .resolve_character_audio(Some(guild_id), &char_key, &entry)
            .await;
        return cards::status(
            ctx,
            Status::Success,
            format!(
                "**{}** (`{char_key}`) is currently at **{current_spd:.2}x** speed and **{}%** volume (Fish Audio voices support custom speed)~",
                entry.display_name,
                (vol * 100.0).round() as u32
            ),
            Public,
        )
        .await;
    };

    if spd == 0.0 {
        {
            let mut persisted = ctx.data().persisted.write().await;
            if let Some(map) = persisted.guild_character_speeds.get_mut(&guild_id) {
                map.remove(&char_key);
            }
        }
        ctx.data().save_persisted().await;
        let (_, default_spd) = ctx
            .data()
            .resolve_character_audio(Some(guild_id), &char_key, &entry)
            .await;
        return cards::status(
            ctx,
            Status::Success,
            format!(
                "Reset **{}** (`{char_key}`) back to default speed (**{default_spd:.2}x**), nya~",
                entry.display_name
            ),
            Public,
        )
        .await;
    }

    if !spd.is_finite() || !(0.5..=2.0).contains(&spd) {
        return cards::status(
            ctx,
            Status::Error,
            "Nya! Pick a speed between **0.5** and **2.0** (or **0** to reset)~",
            Public,
        )
        .await;
    }

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted
            .guild_character_speeds
            .entry(guild_id)
            .or_default()
            .insert(char_key.clone(), spd);
    }
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        format!(
            "Purr~ Set **{}** (`{char_key}`) speech speed to **{spd:.2}x** (Fish Audio), nya~!",
            entry.display_name
        ),
        Public,
    )
    .await
}

/// Restrict Whiskers to join only selected voice channel(s) (defaults to your current VC).
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn allowvc(
    ctx: Context<'_>,
    #[description = "Voice channel to allow (defaults to your current VC)"]
    #[channel_types("Voice", "Stage")]
    channel: Option<serenity::GuildChannel>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();

    let target_vc = match channel {
        Some(ch) => Some(ch.id),
        None => {
            let guild = ctx.guild().ok_or("Guild not cached")?;
            guild
                .voice_states
                .get(&ctx.author().id)
                .and_then(|vs| vs.channel_id)
        }
    };

    let Some(vc_id) = target_vc else {
        let current = ctx.data().allowed_vcs(guild_id).await;
        let msg = if current.is_empty() {
            "Currently I can join **any** voice channel! Hop into a VC or pass a channel to `/allowvc #vc` to restrict me, nya~".to_string()
        } else {
            let list = current
                .iter()
                .map(|id| format!("<#{id}>"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("Allowed voice channels right now: {list}. Pass a channel or join a VC to add another~")
        };
        return cards::status(ctx, Status::Warning, msg, Public).await;
    };

    let list = {
        let mut persisted = ctx.data().persisted.write().await;
        let entry = persisted.allowed_voice_channels.entry(guild_id).or_default();
        if !entry.contains(&vc_id.get()) {
            entry.push(vc_id.get());
        }
        entry
            .iter()
            .map(|id| format!("<#{id}>"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        format!("Gotcha, nya~! Whiskers will only join selected VCs now: {list}"),
        Public,
    )
    .await
}

/// Remove a VC from the allowed list, or clear all restrictions so Whiskers can join any VC.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn removevc(
    ctx: Context<'_>,
    #[description = "Voice channel to remove (leave empty to allow ALL VCs again)"]
    #[channel_types("Voice", "Stage")]
    channel: Option<serenity::GuildChannel>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();

    let message = {
        let mut persisted = ctx.data().persisted.write().await;
        match channel {
            Some(ch) => {
                let mut removed = false;
                let mut remaining_str = String::new();
                if let Some(list) = persisted.allowed_voice_channels.get_mut(&guild_id) {
                    let before = list.len();
                    list.retain(|&id| id != ch.id.get());
                    removed = list.len() != before;
                    if list.is_empty() {
                        persisted.allowed_voice_channels.remove(&guild_id);
                    } else {
                        remaining_str = list
                            .iter()
                            .map(|id| format!("<#{id}>"))
                            .collect::<Vec<_>>()
                            .join(", ");
                    }
                }
                if !removed {
                    format!("<#{}> wasn't in the allowed VC list anyway, nya~", ch.id)
                } else if remaining_str.is_empty() {
                    format!("Removed <#{}> — no restrictions left, so I can join **any** VC again, nya~!", ch.id)
                } else {
                    format!("Removed <#{}>! Remaining allowed VCs: {remaining_str}", ch.id)
                }
            }
            None => {
                persisted.allowed_voice_channels.remove(&guild_id);
                "Cleared all VC restrictions! Whiskers can join **any** voice channel again, nya~!"
                    .to_string()
            }
        }
    };
    ctx.data().save_persisted().await;

    cards::status(ctx, Status::Success, message, Public).await
}

/// Set the text channel where Whiskers posts update notices on new builds.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn setupdatechannel(
    ctx: Context<'_>,
    #[description = "Channel for update notices (defaults to current channel)"]
    channel: Option<serenity::GuildChannel>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    let target = channel.map(|c| c.id).unwrap_or_else(|| ctx.channel_id());

    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted.update_channels.insert(guild_id, target.get());
        persisted.update_notices_enabled.insert(guild_id, true);
    }
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        format!("Purr~! I'll post update notices in <#{target}> whenever Whiskers gets updated, nya~"),
        Public,
    )
    .await
}

/// Turn off automatic bot update notices for this server.
#[poise::command(slash_command, prefix_command, guild_only)]
pub async fn clearupdatechannel(ctx: Context<'_>) -> Result<(), Error> {
    ctx.defer().await?;
    let guild_id = ctx.guild_id().ok_or("Must be used in a server")?.get();
    {
        let mut persisted = ctx.data().persisted.write().await;
        persisted.update_channels.remove(&guild_id);
        persisted.update_notices_enabled.insert(guild_id, false);
    }
    ctx.data().save_persisted().await;

    cards::status(
        ctx,
        Status::Success,
        "Okay, nya~ Automatic update notices are **OFF** for this server.",
        Public,
    )
    .await
}

pub fn all_commands() -> Vec<poise::Command<std::sync::Arc<crate::state::AppState>, Error>> {
    vec![
        help(),
        myinfo(),
        setprefix(),
        join(),
        leave(),
        autojoin(),
        allowvc(),
        removevc(),
        setnickname(),
        setchannel(),
        clearchannel(),
        setupdatechannel(),
        clearupdatechannel(),
        character(),
        characters(),
        randomchar(),
        volume(),
        speed(),
        preset(),
        searchvoice(),
        addcharacter(),
        say(),
        sayas(),
        pronounce(),
        dict(),
        skip(),
        stop(),
    ]
}

#[cfg(test)]
mod tests {
    use super::build_help_text;

    #[test]
    fn help_text_fits_discord_message_limit() {
        let msg = build_help_text("`wk help`, `ww say halo`");
        assert!(
            msg.len() <= 2000,
            "help text length {} exceeded 2000",
            msg.len()
        );
    }
}
