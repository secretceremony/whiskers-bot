use std::sync::Arc;

use poise::serenity_prelude::{
    self as serenity, ButtonStyle, ChannelId, ComponentInteraction,
    ComponentInteractionDataKind as Kind, CreateActionRow, CreateButton, CreateInteractionResponse,
    CreateInteractionResponseMessage, CreateSelectMenu, CreateSelectMenuKind,
    CreateSelectMenuOption, UserId,
};
use serde_json::{json, Value};

use super::{container, separator, text, try_send_card, Theme, Visibility};
use crate::config::{save_toml, CharacterEntry, CharactersConfig};
use crate::discord::voice::{speak_in_guild, SpeakRequest};
use crate::discord::{Context, Error};
use crate::state::{AppState, SearchResultChoice, SearchSession, API_VOICE_KEY};
use crate::updates;

const CHARS_PREFIX: &str = "whiskers:chars:";
const PICK_PREFIX: &str = "whiskers:pick:";
const SEARCH_PREFIX: &str = "whiskers:search:";
const PAGE_SIZE: usize = 8;

/// Sorted unique list of franchises from `characters`.
fn sorted_franchises(chars: &CharactersConfig) -> Vec<String> {
    let mut list: Vec<String> = chars
        .characters
        .values()
        .map(|c| c.franchise.clone())
        .collect();
    list.sort();
    list.dedup();
    list
}

fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !slug.is_empty() {
            slug.push('_');
            prev_underscore = true;
        }
        if slug.len() >= 20 {
            break;
        }
    }
    while slug.ends_with('_') {
        slug.pop();
    }
    if slug.is_empty() {
        "custom_voice".to_string()
    } else {
        slug
    }
}

fn unique_character_key(chars: &CharactersConfig, base: &str) -> String {
    if !chars.characters.contains_key(base) {
        return base.to_string();
    }
    for n in 2..1000 {
        let candidate = format!("{base}_{n}");
        if !chars.characters.contains_key(&candidate) {
            return candidate;
        }
    }
    format!("{base}_custom")
}

fn deny_non_owner<'a>(
    ctx: &'a serenity::Context,
    click: &'a ComponentInteraction,
    command_hint: &str,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Error>> + Send + 'a>> {
    let hint = command_hint.to_string();
    Box::pin(async move {
        let message = CreateInteractionResponseMessage::new()
            .content(format!(
                "Only the person who opened this menu can use it. Run `{hint}` for your own."
            ))
            .ephemeral(true);
        click
            .create_response(ctx, CreateInteractionResponse::Message(message))
            .await?;
        Ok(())
    })
}

async fn update_card(
    ctx: &serenity::Context,
    click: &ComponentInteraction,
    data: Value,
) -> Result<(), Error> {
    let update = json!({"type": 7, "data": data});
    ctx.http
        .create_interaction_response(click.id, &click.token, &update, vec![])
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 1. Detailed Character Catalog Browser (/characters)
// ---------------------------------------------------------------------------

pub(in crate::discord) async fn render_character_browser(
    state: &AppState,
    guild_id: Option<u64>,
    owner: UserId,
    series_idx: usize,
    page: usize,
) -> Value {
    let chars = state.characters.read().await;
    let franchises = sorted_franchises(&chars);
    let active_franchise = series_idx.checked_sub(1).and_then(|i| franchises.get(i));

    let mut entries: Vec<(&String, &CharacterEntry)> = chars
        .characters
        .iter()
        .filter(|(_, e)| active_franchise.is_none_or(|f| &e.franchise == f))
        .collect();
    entries.sort_by(|a, b| a.1.franchise.cmp(&b.1.franchise).then(a.0.cmp(b.0)));

    let total = entries.len();
    let total_pages = total.max(1).div_ceil(PAGE_SIZE);
    let page = page.min(total_pages.saturating_sub(1));
    let start = page * PAGE_SIZE;
    let slice = &entries[start..(start + PAGE_SIZE).min(total)];

    let mut lines = Vec::with_capacity(slice.len());
    for (key, entry) in slice {
        let (vol, spd) = state
            .resolve_character_audio(guild_id, key, entry)
            .await;
        let mut tags = vec![format!("`{}`", entry.provider)];
        let vol_pct = (vol * 100.0).round() as u32;
        if vol_pct != 100 {
            tags.push(format!("vol `{vol_pct}%`"));
        }
        if (spd - 1.0).abs() > 0.01 {
            tags.push(format!("speed `{spd:.2}x`"));
        }
        lines.push(format!(
            "• **{}** (`{key}`) — *{}* · {}",
            entry.display_name,
            entry.franchise,
            tags.join(" · ")
        ));
    }

    let heading_scope = active_franchise
        .map(String::as_str)
        .unwrap_or("All Series");
    let body = if lines.is_empty() {
        "No characters matched this series.".to_string()
    } else {
        lines.join("\n")
    };

    let mut options = vec![
        CreateSelectMenuOption::new(format!("All Series ({})", chars.characters.len()), "0")
            .default_selection(series_idx == 0),
    ];
    for (idx, f) in franchises.iter().take(24).enumerate() {
        let count = chars
            .characters
            .values()
            .filter(|e| &e.franchise == f)
            .count();
        let val = (idx + 1).to_string();
        options.push(
            CreateSelectMenuOption::new(format!("{f} ({count})"), val)
                .default_selection(series_idx == idx + 1),
        );
    }

    let select_row = CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            format!("{CHARS_PREFIX}{owner}:series"),
            CreateSelectMenuKind::String { options },
        )
        .placeholder("Filter by series / fandom"),
    );

    let prev_page = page.saturating_sub(1);
    let next_page = (page + 1).min(total_pages.saturating_sub(1));
    let buttons = CreateActionRow::Buttons(vec![
        CreateButton::new(format!("{CHARS_PREFIX}{owner}:prev:{prev_page}:{series_idx}"))
            .label("Prev")
            .style(ButtonStyle::Secondary)
            .disabled(page == 0),
        CreateButton::new(format!("{CHARS_PREFIX}{owner}:next:{next_page}:{series_idx}"))
            .label("Next")
            .style(ButtonStyle::Secondary)
            .disabled(page + 1 >= total_pages),
        CreateButton::new(format!("{CHARS_PREFIX}{owner}:close"))
            .label("Close")
            .style(ButtonStyle::Danger),
    ]);

    let theme = Theme::from_env();
    container(
        theme.accent,
        vec![
            text(format!("## Whiskers' Voice Box · {heading_scope}")),
            separator(),
            text(format!(
                "{body}\n\n-# Page {}/{} · {total} character(s) · Use `/character <key>` or `/volume` / `/speed` to customize.",
                page + 1,
                total_pages
            )),
            separator(),
            json!(select_row),
            json!(buttons),
        ],
    )
}

pub(in crate::discord) async fn send_character_browser(
    ctx: Context<'_>,
    franchise_filter: Option<&str>,
) -> Result<(), Error> {
    let series_idx = if let Some(filter) = franchise_filter {
        let q = filter.to_ascii_lowercase();
        let chars = ctx.data().characters.read().await;
        let franchises = sorted_franchises(&chars);
        franchises
            .iter()
            .position(|f| f.to_ascii_lowercase().contains(&q))
            .map(|i| i + 1)
            .unwrap_or(0)
    } else {
        0
    };

    let data = render_character_browser(
        ctx.data(),
        ctx.guild_id().map(|g| g.get()),
        ctx.author().id,
        series_idx,
        0,
    )
    .await;

    if !try_send_card(ctx, data, Visibility::Public, true).await? {
        ctx.say("Mrow~ Couldn't display the character card right now, nya.")
            .await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 2. Two-Step Series -> Character Picker (/character without args)
// ---------------------------------------------------------------------------

pub(in crate::discord) async fn render_series_picker(
    state: &AppState,
    owner: UserId,
    series_idx: usize,
    status_note: Option<&str>,
) -> Value {
    let chars = state.characters.read().await;
    let franchises = sorted_franchises(&chars);
    let safe_series_idx = series_idx.min(franchises.len().saturating_sub(1));
    let selected_series = franchises.get(safe_series_idx).cloned().unwrap_or_default();

    let series_options: Vec<CreateSelectMenuOption> = franchises
        .iter()
        .take(25)
        .enumerate()
        .map(|(i, f)| {
            let count = chars
                .characters
                .values()
                .filter(|e| &e.franchise == f)
                .count();
            CreateSelectMenuOption::new(format!("{f} ({count})"), i.to_string())
                .default_selection(i == safe_series_idx)
        })
        .collect();

    let mut series_chars: Vec<(&String, &CharacterEntry)> = chars
        .characters
        .iter()
        .filter(|(_, e)| e.franchise == selected_series)
        .collect();
    series_chars.sort_by(|a, b| a.1.display_name.cmp(&b.1.display_name));

    let char_options: Vec<CreateSelectMenuOption> = series_chars
        .into_iter()
        .take(25)
        .map(|(key, e)| {
            CreateSelectMenuOption::new(
                format!("{} ({key})", e.display_name),
                key.clone(),
            )
            .description(format!("Provider: {}", e.provider))
        })
        .collect();

    let series_row = CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            format!("{PICK_PREFIX}{owner}:series"),
            CreateSelectMenuKind::String {
                options: series_options,
            },
        )
        .placeholder("1. Choose a series / fandom"),
    );

    let mut items = vec![
        text("## Whiskers · Pick Your Voice"),
        separator(),
        text(match status_note {
            Some(note) => note.to_string(),
            None => format!(
                "Step 1: Pick a **series** below (currently viewing **{selected_series}**).\n\
                 Step 2: Pick a **character** from that series to equip it immediately!"
            ),
        }),
        separator(),
        json!(series_row),
    ];

    if !char_options.is_empty() {
        let char_row = CreateActionRow::SelectMenu(
            CreateSelectMenu::new(
                format!("{PICK_PREFIX}{owner}:char"),
                CreateSelectMenuKind::String {
                    options: char_options,
                },
            )
            .placeholder(format!("2. Choose a {selected_series} character")),
        );
        items.push(json!(char_row));
    }

    let buttons = CreateActionRow::Buttons(vec![
        CreateButton::new(format!("{PICK_PREFIX}{owner}:random"))
            .label("Random")
            .style(ButtonStyle::Primary),
        CreateButton::new(format!("{PICK_PREFIX}{owner}:close"))
            .label("Close")
            .style(ButtonStyle::Danger),
    ]);
    items.push(json!(buttons));

    container(Theme::from_env().accent, items)
}

pub(in crate::discord) async fn send_series_picker(ctx: Context<'_>) -> Result<(), Error> {
    let data = render_series_picker(ctx.data(), ctx.author().id, 0, None).await;
    if !try_send_card(ctx, data, Visibility::Public, true).await? {
        ctx.say("Use `/character <name>` or `/characters` to pick a voice, nya~")
            .await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 3. Interactive /searchvoice API Picker
// ---------------------------------------------------------------------------

fn render_search_card(
    owner: UserId,
    session_id: &str,
    session: &SearchSession,
    note: Option<&str>,
) -> Value {
    let mut lines = Vec::new();
    let mut options = Vec::new();

    for (idx, choice) in session.choices.iter().take(25).enumerate() {
        let marker = if session.selected_idx == Some(idx) {
            "▶ "
        } else {
            ""
        };
        lines.push(format!(
            "{marker}**{}. {}** (`{}`, `{}`) — `{}`",
            idx + 1,
            choice.voice.title,
            choice.provider,
            choice.voice.language,
            choice.voice.token
        ));
        options.push(
            CreateSelectMenuOption::new(
                format!("{}. {}", idx + 1, choice.voice.title)
                    .chars()
                    .take(100)
                    .collect::<String>(),
                idx.to_string(),
            )
            .description(
                format!("{} · {}", choice.provider, choice.voice.language)
                    .chars()
                    .take(100)
                    .collect::<String>(),
            )
            .default_selection(session.selected_idx == Some(idx)),
        );
    }

    let select_row = CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            format!("{SEARCH_PREFIX}{owner}:{session_id}:select"),
            CreateSelectMenuKind::String { options },
        )
        .placeholder("Pick a voice to equip immediately from API"),
    );

    let has_selection = session.selected_idx.is_some();
    let buttons = CreateActionRow::Buttons(vec![
        CreateButton::new(format!("{SEARCH_PREFIX}{owner}:{session_id}:save"))
            .label("Save to Server List")
            .style(ButtonStyle::Success)
            .disabled(!has_selection),
        CreateButton::new(format!("{SEARCH_PREFIX}{owner}:{session_id}:preview"))
            .label("Test in VC")
            .style(ButtonStyle::Primary)
            .disabled(!has_selection),
        CreateButton::new(format!("{SEARCH_PREFIX}{owner}:{session_id}:close"))
            .label("Close")
            .style(ButtonStyle::Danger),
    ]);

    let footer = note
        .map(|n| format!("\n\n{n}"))
        .unwrap_or_else(|| "\n\n-# Pick a voice below to equip it right away without editing `characters.toml`!".to_string());

    container(
        Theme::from_env().accent,
        vec![
            text(format!("## Whiskers · Voice Search (`{}`)", session.query)),
            separator(),
            text(format!("{}{}", lines.join("\n"), footer)),
            separator(),
            json!(select_row),
            json!(buttons),
        ],
    )
}

pub(in crate::discord) async fn send_search_picker(
    ctx: Context<'_>,
    query: String,
    choices: Vec<SearchResultChoice>,
) -> Result<(), Error> {
    let session_id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    let session = SearchSession {
        query,
        choices,
        selected_idx: None,
    };
    let data = render_search_card(ctx.author().id, &session_id, &session, None);
    ctx.data().save_search_session(session_id, session).await;

    if !try_send_card(ctx, data, Visibility::Ephemeral, true).await? {
        ctx.say("Couldn't display search card, nya~").await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. Startup Update Notice Card
// ---------------------------------------------------------------------------

pub(in crate::discord) async fn send_update_notice(
    ctx: &serenity::Context,
    channel_id: ChannelId,
) -> Result<(), Box<serenity::Error>> {
    let data = container(
        Theme::from_env().accent,
        vec![
            text("## Whiskers Just Got Updated!"),
            separator(),
            text(updates::format_update_notice()),
            separator(),
            text("-# Manage update notices with `/setupdatechannel` or `/clearupdatechannel`."),
        ],
    );
    ctx.http
        .send_message(channel_id, vec![], &data)
        .await
        .map_err(Box::new)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 5. Shared Interaction Handler
// ---------------------------------------------------------------------------

pub(in crate::discord) async fn handle(
    ctx: &serenity::Context,
    click: &ComponentInteraction,
    state: &Arc<AppState>,
) -> Result<bool, Error> {
    let id = click.data.custom_id.as_str();

    if let Some(rest) = id.strip_prefix(CHARS_PREFIX) {
        handle_chars_browser(ctx, click, state, rest).await?;
        return Ok(true);
    }
    if let Some(rest) = id.strip_prefix(PICK_PREFIX) {
        handle_series_picker(ctx, click, state, rest).await?;
        return Ok(true);
    }
    if let Some(rest) = id.strip_prefix(SEARCH_PREFIX) {
        handle_search_picker(ctx, click, state, rest).await?;
        return Ok(true);
    }

    Ok(false)
}

async fn handle_chars_browser(
    ctx: &serenity::Context,
    click: &ComponentInteraction,
    state: &AppState,
    rest: &str,
) -> Result<(), Error> {
    let mut parts = rest.split(':');
    let Some(owner_str) = parts.next() else {
        return Ok(());
    };
    let Ok(owner_id) = owner_str.parse::<u64>() else {
        return Ok(());
    };
    if owner_id != click.user.id.get() {
        return deny_non_owner(ctx, click, "/characters").await;
    }

    let action = parts.next().unwrap_or("");
    let guild_id = click.guild_id.map(|g| g.get());
    match (action, &click.data.kind) {
        ("close", Kind::Button) => {
            click
                .create_response(ctx, CreateInteractionResponse::Acknowledge)
                .await?;
            click.delete_response(ctx).await?;
        }
        ("series", Kind::StringSelect { values }) => {
            let series_idx = values
                .first()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let data =
                render_character_browser(state, guild_id, click.user.id, series_idx, 0).await;
            update_card(ctx, click, data).await?;
        }
        ("prev" | "next", Kind::Button) => {
            let page = parts
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let series_idx = parts
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let data =
                render_character_browser(state, guild_id, click.user.id, series_idx, page).await;
            update_card(ctx, click, data).await?;
        }
        _ => {}
    }
    Ok(())
}

async fn handle_series_picker(
    ctx: &serenity::Context,
    click: &ComponentInteraction,
    state: &AppState,
    rest: &str,
) -> Result<(), Error> {
    let mut parts = rest.split(':');
    let Some(owner_str) = parts.next() else {
        return Ok(());
    };
    let Ok(owner_id) = owner_str.parse::<u64>() else {
        return Ok(());
    };
    if owner_id != click.user.id.get() {
        return deny_non_owner(ctx, click, "/character").await;
    }

    let action = parts.next().unwrap_or("");
    match (action, &click.data.kind) {
        ("close", Kind::Button) => {
            click
                .create_response(ctx, CreateInteractionResponse::Acknowledge)
                .await?;
            click.delete_response(ctx).await?;
        }
        ("series", Kind::StringSelect { values }) => {
            let series_idx = values
                .first()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let data = render_series_picker(state, click.user.id, series_idx, None).await;
            update_card(ctx, click, data).await?;
        }
        ("char", Kind::StringSelect { values }) => {
            let Some(chosen_key) = values.first() else {
                return Ok(());
            };
            let entry_opt = {
                let chars = state.characters.read().await;
                chars.characters.get(chosen_key).cloned()
            };
            let Some(entry) = entry_opt else {
                return Ok(());
            };
            let series_idx = {
                let chars = state.characters.read().await;
                sorted_franchises(&chars)
                    .iter()
                    .position(|f| f == &entry.franchise)
                    .unwrap_or(0)
            };
            {
                let mut persisted = state.persisted.write().await;
                persisted
                    .user_characters
                    .insert(click.user.id.get(), chosen_key.clone());
            }
            state.save_persisted().await;
            let note = format!(
                "Purrfect~! You're speaking as **{}** (`{chosen_key}`, *{}*) now, nya~",
                entry.display_name, entry.franchise
            );
            let data =
                render_series_picker(state, click.user.id, series_idx, Some(&note)).await;
            update_card(ctx, click, data).await?;
        }
        ("random", Kind::Button) => {
            let picked = {
                let chars = state.characters.read().await;
                let keys: Vec<(&String, &CharacterEntry)> = chars.characters.iter().collect();
                if keys.is_empty() {
                    None
                } else {
                    let nanos = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.subsec_nanos() as usize)
                        .unwrap_or(0);
                    let idx = (nanos ^ (click.user.id.get() as usize)) % keys.len();
                    let (k, e) = keys[idx];
                    Some((k.clone(), e.clone()))
                }
            };
            if let Some((key, entry)) = picked {
                let series_idx = {
                    let chars = state.characters.read().await;
                    sorted_franchises(&chars)
                        .iter()
                        .position(|f| f == &entry.franchise)
                        .unwrap_or(0)
                };
                {
                    let mut persisted = state.persisted.write().await;
                    persisted
                        .user_characters
                        .insert(click.user.id.get(), key.clone());
                }
                state.save_persisted().await;
                let note = format!(
                    "*rolls dice* Fate picked **{}** (`{key}`, *{}*) for you, nya~!",
                    entry.display_name, entry.franchise
                );
                let data =
                    render_series_picker(state, click.user.id, series_idx, Some(&note)).await;
                update_card(ctx, click, data).await?;
            }
        }
        _ => {}
    }
    Ok(())
}

async fn handle_search_picker(
    ctx: &serenity::Context,
    click: &ComponentInteraction,
    state: &Arc<AppState>,
    rest: &str,
) -> Result<(), Error> {
    let mut parts = rest.split(':');
    let Some(owner_str) = parts.next() else {
        return Ok(());
    };
    let Ok(owner_id) = owner_str.parse::<u64>() else {
        return Ok(());
    };
    if owner_id != click.user.id.get() {
        return deny_non_owner(ctx, click, "/searchvoice").await;
    }

    let Some(session_id) = parts.next() else {
        return Ok(());
    };
    let action = parts.next().unwrap_or("");

    if action == "close" && matches!(click.data.kind, Kind::Button) {
        click
            .create_response(ctx, CreateInteractionResponse::Acknowledge)
            .await?;
        let _ = click.delete_response(ctx).await;
        return Ok(());
    }

    let mut session = {
        let guard = state.search_sessions.read().await;
        guard.get(session_id).cloned()
    };
    let Some(ref mut sess) = session else {
        let msg = CreateInteractionResponseMessage::new()
            .content("This search expired—run `/searchvoice` again, nya~")
            .ephemeral(true);
        click
            .create_response(ctx, CreateInteractionResponse::Message(msg))
            .await?;
        return Ok(());
    };

    match (action, &click.data.kind) {
        ("select", Kind::StringSelect { values }) => {
            let Some(idx) = values.first().and_then(|v| v.parse::<usize>().ok()) else {
                return Ok(());
            };
            let Some(choice) = sess.choices.get(idx).cloned() else {
                return Ok(());
            };
            sess.selected_idx = Some(idx);
            let entry = CharacterEntry {
                display_name: choice.voice.title.clone(),
                franchise: "API Search".to_string(),
                provider: choice.provider.clone(),
                model_token: choice.voice.token.clone(),
                fish_reference_id: if choice.provider == "fish" {
                    Some(choice.voice.token.clone())
                } else {
                    None
                },
                volume: None,
                speed: None,
            };
            {
                let mut persisted = state.persisted.write().await;
                persisted
                    .user_custom_voices
                    .insert(click.user.id.get(), entry);
                persisted
                    .user_characters
                    .insert(click.user.id.get(), API_VOICE_KEY.to_string());
            }
            state.save_persisted().await;
            state
                .save_search_session(session_id.to_string(), sess.clone())
                .await;

            let note = format!(
                "Equipped **{}** (`{}`) directly from API! Click **Save to Server List** if you want to keep it in `/characters`.",
                choice.voice.title, choice.provider
            );
            let data = render_search_card(click.user.id, session_id, sess, Some(&note));
            update_card(ctx, click, data).await?;
        }
        ("save", Kind::Button) => {
            let Some(idx) = sess.selected_idx else {
                return Ok(());
            };
            let Some(choice) = sess.choices.get(idx).cloned() else {
                return Ok(());
            };
            let saved_key = {
                let mut chars = state.characters.write().await;
                let base = sanitize_slug(&choice.voice.title);
                let key = unique_character_key(&chars, &base);
                let entry = CharacterEntry {
                    display_name: choice.voice.title.clone(),
                    franchise: "Custom".to_string(),
                    provider: choice.provider.clone(),
                    model_token: choice.voice.token.clone(),
                    fish_reference_id: if choice.provider == "fish" {
                        Some(choice.voice.token.clone())
                    } else {
                        None
                    },
                    volume: None,
                    speed: None,
                };
                chars.characters.insert(key.clone(), entry);
                save_toml(&state.characters_path, &*chars)?;
                key
            };
            {
                let mut persisted = state.persisted.write().await;
                persisted
                    .user_characters
                    .insert(click.user.id.get(), saved_key.clone());
            }
            state.save_persisted().await;

            let note = format!(
                "Saved **{}** as `{saved_key}` in `characters.toml` and equipped it, nya~!",
                choice.voice.title
            );
            let data = render_search_card(click.user.id, session_id, sess, Some(&note));
            update_card(ctx, click, data).await?;
        }
        ("preview", Kind::Button) => {
            let Some(guild_id) = click.guild_id else {
                let msg = CreateInteractionResponseMessage::new()
                    .content("Voice preview only works inside a server voice channel, nya~")
                    .ephemeral(true);
                click
                    .create_response(ctx, CreateInteractionResponse::Message(msg))
                    .await?;
                return Ok(());
            };
            click
                .create_response(ctx, CreateInteractionResponse::Acknowledge)
                .await?;
            let fallback = click
                .user
                .global_name
                .as_deref()
                .unwrap_or(&click.user.name);
            let empty_mentions = std::collections::HashMap::new();
            let note = match speak_in_guild(
                ctx,
                state,
                SpeakRequest {
                    guild_id,
                    user_id: click.user.id.get(),
                    fallback_display_name: fallback,
                    raw_text: "Nyahello! Testing this voice now.",
                    mention_names: &empty_mentions,
                    character_override: None,
                    announce_speaker_if_changed: false,
                },
            )
            .await
            {
                Ok(outcome) => format!("Played voice preview via `{}` in VC, nya~!", outcome.backend),
                Err(err) => format!("Couldn't play preview in VC: {err}"),
            };
            let data = render_search_card(click.user.id, session_id, sess, Some(&note));
            ctx.http
                .edit_original_interaction_response(&click.token, &data, vec![])
                .await?;
        }
        _ => {}
    }
    Ok(())
}
