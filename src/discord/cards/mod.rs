//! Use Serenity's existing transport and gateway for native Discord V2 messages.
mod help;
#[cfg(test)]
mod tests;

use super::Context;
use crate::state::AppState;
pub(super) use help::REPO_URL;
use help::{render, Page, Theme, ID_PREFIX, OVERVIEW, PAGES};
use poise::serenity_prelude::{
    self as serenity, ComponentInteraction, ComponentInteractionDataKind as Kind,
    CreateInteractionResponse, CreateInteractionResponseMessage, UserId,
};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

// Poise 0.6 only accepts action rows. Mirror its acknowledgement after a successful send.
async fn send(ctx: Context<'_>, data: Value) -> serenity::Result<()> {
    match ctx {
        Context::Prefix(_) => {
            ctx.http()
                .send_message(ctx.channel_id(), vec![], &data)
                .await?;
        }
        Context::Application(app) => {
            let response = json!({"type": 4, "data": data});
            ctx.http()
                .create_interaction_response(
                    app.interaction.id,
                    &app.interaction.token,
                    &response,
                    vec![],
                )
                .await?;
            app.has_sent_initial_response.store(true, Ordering::SeqCst);
        }
    }
    Ok(())
}

/// Only fall back on a definite rejection: a timeout or decode failure could mean
/// Discord already delivered the card.
pub(super) async fn try_help(ctx: Context<'_>, prefix: Option<&str>) -> serenity::Result<bool> {
    let data = render(ctx.author().id, &OVERVIEW, prefix, &Theme::from_env());
    match send(ctx, data).await {
        Ok(()) => Ok(true),
        Err(serenity::Error::Http(serenity::HttpError::UnsuccessfulRequest(r)))
            if r.status_code.as_u16() == 400 && matches!(r.error.code, 50035 | 50006) =>
        {
            tracing::warn!(
                code = r.error.code,
                "Discord rejected help card; using text"
            );
            Ok(false)
        }
        Err(err) => Err(err),
    }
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
    state: &AppState,
) -> serenity::Result<()> {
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
                .await
        }
        Some(Action::Close) => {
            click
                .create_response(ctx, CreateInteractionResponse::Acknowledge)
                .await?;
            click.delete_response(ctx).await
        }
        Some(Action::Show(page)) => {
            let prefix = state
                .get_guild_prefix(click.guild_id.map(|g| g.get()))
                .await;
            let data = render(actor, page, prefix.as_deref(), &Theme::from_env());
            let update = json!({"type": 7, "data": data});
            ctx.http
                .create_interaction_response(click.id, &click.token, &update, vec![])
                .await
        }
    }
}
