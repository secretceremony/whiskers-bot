//! Use Serenity's existing transport and gateway for native Discord V2 messages.
mod help;
mod interactive;
mod response;
#[cfg(test)]
mod tests;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::Context;
use crate::state::AppState;
pub(super) use help::REPO_URL;
use help::{render, Page, Theme, ID_PREFIX, OVERVIEW, PAGES};
pub(super) use interactive::{
    send_character_browser, send_search_picker, send_series_picker, send_update_notice,
};
use poise::serenity_prelude::{
    self as serenity, ComponentInteraction, ComponentInteractionDataKind as Kind,
    CreateInteractionResponse, CreateInteractionResponseMessage, UserId,
};
pub(super) use response::{rich, status, Status};
use serde_json::{json, Value};

const IS_COMPONENTS_V2: u32 = 1 << 15;

fn text(content: impl AsRef<str>) -> Value {
    json!({"type": 10, "content": content.as_ref()})
}

fn separator() -> Value {
    json!({"type": 14, "divider": true, "spacing": 1})
}

fn container(accent: u32, items: Vec<Value>) -> Value {
    json!({
        "flags": IS_COMPONENTS_V2,
        "allowed_mentions": {"parse": []},
        "components": [{"type": 17, "accent_color": accent, "components": items}]
    })
}

#[derive(Clone, Copy)]
pub(super) enum Visibility {
    Public,
    Ephemeral,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReplyRoute {
    Channel,
    Initial,
    Original,
    Followup,
}

impl ReplyRoute {
    fn slash(acknowledged: bool, first: bool) -> Self {
        match (acknowledged, first) {
            (_, false) => Self::Followup,
            (true, true) => Self::Original,
            (false, true) => Self::Initial,
        }
    }

    fn apply_visibility(self, data: &mut Value, visibility: Visibility) {
        // Edits inherit visibility from the defer. Prefix replies cannot be ephemeral.
        if matches!(self, Self::Initial | Self::Followup)
            && matches!(visibility, Visibility::Ephemeral)
        {
            data["flags"] = json!(data["flags"].as_u64().unwrap_or(0) | (1 << 6));
        }
    }
}

// Call once per command response, passing `first` on the first page only. If
// Poise has already acknowledged the command at that point, it was a defer.
async fn send(
    ctx: Context<'_>,
    mut data: Value,
    visibility: Visibility,
    first: bool,
) -> Result<(), super::Error> {
    let http = ctx.http();
    match ctx {
        Context::Prefix(_) => {
            ReplyRoute::Channel.apply_visibility(&mut data, visibility);
            http.send_message(ctx.channel_id(), vec![], &data).await?;
        }
        Context::Application(app) => {
            let route =
                ReplyRoute::slash(app.has_sent_initial_response.load(Ordering::SeqCst), first);
            route.apply_visibility(&mut data, visibility);
            let token = &app.interaction.token;
            match route {
                ReplyRoute::Initial => {
                    let response = json!({"type": 4, "data": data});
                    http.create_interaction_response(app.interaction.id, token, &response, vec![])
                        .await?;
                    app.has_sent_initial_response.store(true, Ordering::SeqCst);
                }
                ReplyRoute::Original => {
                    http.edit_original_interaction_response(token, &data, vec![])
                        .await?;
                }
                ReplyRoute::Followup => {
                    http.create_followup_message(token, &data, vec![]).await?;
                }
                ReplyRoute::Channel => unreachable!("slash replies do not use the channel route"),
            }
        }
    }
    Ok(())
}

/// Only fall back on a definite rejection: a timeout or decode failure could mean
/// Discord already delivered the card.
pub(super) async fn try_help(ctx: Context<'_>, prefix: Option<&str>) -> Result<bool, super::Error> {
    let data = render(ctx.author().id, &OVERVIEW, prefix, &Theme::from_env());
    try_send_card(ctx, data, Visibility::Public, true).await
}

async fn try_send_card(
    ctx: Context<'_>,
    data: Value,
    visibility: Visibility,
    first: bool,
) -> Result<bool, super::Error> {
    send(ctx, data, visibility, first)
        .await
        .map(|()| true)
        .or_else(card_rejected)
}

fn card_rejected(err: super::Error) -> Result<bool, super::Error> {
    if let Some(serenity::Error::Http(serenity::HttpError::UnsuccessfulRequest(r))) =
        err.downcast_ref::<serenity::Error>()
    {
        if r.status_code.as_u16() == 400 && matches!(r.error.code, 50035 | 50006) {
            tracing::warn!(code = r.error.code, "Discord rejected card; using text");
            return Ok(false);
        }
    }
    Err(err)
}

enum Action {
    Show(&'static Page),
    Close,
    Denied,
}

// Only the bot-issued custom_id identifies the requester, never the selected values.
fn action(id: &str, kind: &Kind, actor: UserId) -> Option<Action> {
    let (owner, control) = id.strip_prefix(ID_PREFIX)?.split_once(':')?;
    if owner.parse::<u64>().ok()? != actor.get() {
        return Some(Action::Denied);
    }
    match (control, kind) {
        ("close", Kind::Button) => Some(Action::Close),
        ("page", Kind::StringSelect { values }) => {
            let [key] = values.as_slice() else {
                return None;
            };
            PAGES.iter().find(|p| p.key == key).map(Action::Show)
        }
        _ => None,
    }
}

pub(super) async fn handle(
    ctx: &serenity::Context,
    click: &ComponentInteraction,
    state: &Arc<AppState>,
) -> Result<(), super::Error> {
    if interactive::handle(ctx, click, state).await? {
        return Ok(());
    }
    let actor = click.user.id;
    match action(&click.data.custom_id, &click.data.kind, actor) {
        None => Ok(()),
        Some(Action::Denied) => {
            let message = CreateInteractionResponseMessage::new()
                .content(
                    "Only the person who opened this menu can use it. Run `/help` for your own.",
                )
                .ephemeral(true);
            click
                .create_response(ctx, CreateInteractionResponse::Message(message))
                .await?;
            Ok(())
        }
        Some(Action::Close) => {
            click
                .create_response(ctx, CreateInteractionResponse::Acknowledge)
                .await?;
            click.delete_response(ctx).await?;
            Ok(())
        }
        Some(Action::Show(page)) => {
            let prefix = state
                .get_guild_prefix(click.guild_id.map(|g| g.get()))
                .await;
            let data = render(actor, page, prefix.as_deref(), &Theme::from_env());
            let update = json!({"type": 7, "data": data});
            ctx.http
                .create_interaction_response(click.id, &click.token, &update, vec![])
                .await?;
            Ok(())
        }
    }
}
