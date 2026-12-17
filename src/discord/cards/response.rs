use serde_json::{json, Value};

use super::{container, separator, text, try_send_card, Context, Theme, Visibility};
use crate::discord::Error;

// Leave room for a heading in the legacy 2,000-character text fallback.
const BODY_LIMIT: usize = 1900;

#[derive(Clone, Copy)]
pub(in crate::discord) enum Status {
    Success,
    Warning,
    Error,
}

impl Status {
    fn style(self) -> (&'static str, u32) {
        match self {
            Self::Success => ("Success", 0x32946A),
            Self::Warning => ("Warning", 0xC38824),
            Self::Error => ("Error", 0xC84853),
        }
    }
}

pub(super) fn rich_payload(accent: u32, title: &str, body: &str) -> Value {
    container(
        accent,
        vec![text(format!("## {title}")), separator(), text(body)],
    )
}

pub(super) fn status_payload(status: Status, body: &str) -> Value {
    let (label, accent) = status.style();
    container(accent, vec![text(format!("**{label}**\n{body}"))])
}

pub(super) fn plain(title: &str, body: &str) -> Value {
    json!({"content": format!("**{title}**\n{body}"), "allowed_mentions": {"parse": []}})
}

pub(super) fn chunks(mut rest: &str) -> Vec<&str> {
    let mut pages = Vec::new();
    while !rest.is_empty() {
        let mut units = 0;
        let end = rest.char_indices().find_map(|(i, c)| {
            units += c.len_utf16();
            (units > BODY_LIMIT).then_some(i)
        });
        let Some(end) = end else {
            pages.push(rest);
            break;
        };
        // Prefer a line or a character-entry boundary unless it leaves most of the page empty.
        let bounded = &rest[..end];
        let split = bounded
            .rfind('\n')
            .map(|i| i + 1)
            .into_iter()
            .chain(bounded.rfind(" • ").map(|i| i + " • ".len()))
            .max()
            .filter(|&i| i >= end / 2)
            .unwrap_or(end);
        let (page, remaining) = rest.split_at(split);
        pages.push(page);
        rest = remaining;
    }
    pages
}

async fn reply(
    ctx: Context<'_>,
    title: &str,
    body: &str,
    visibility: Visibility,
    render: impl Fn(&str) -> Value,
) -> Result<(), Error> {
    for (i, page) in chunks(body).into_iter().enumerate() {
        let first = i == 0;
        if !try_send_card(ctx, render(page), visibility, first).await? {
            super::send(ctx, plain(title, page), visibility, first).await?;
        }
    }
    Ok(())
}

pub(in crate::discord) async fn rich(
    ctx: Context<'_>,
    title: &str,
    body: impl AsRef<str>,
    visibility: Visibility,
) -> Result<(), Error> {
    let accent = Theme::from_env().accent;
    reply(ctx, title, body.as_ref(), visibility, |page| {
        rich_payload(accent, title, page)
    })
    .await
}

pub(in crate::discord) async fn status(
    ctx: Context<'_>,
    tone: Status,
    body: impl AsRef<str>,
    visibility: Visibility,
) -> Result<(), Error> {
    reply(ctx, tone.style().0, body.as_ref(), visibility, |page| {
        status_payload(tone, page)
    })
    .await
}
