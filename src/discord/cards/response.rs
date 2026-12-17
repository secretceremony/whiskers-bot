use std::collections::BTreeMap;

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

fn prefix_end(text: &str, limit: usize) -> usize {
    let mut units = 0;
    text.char_indices()
        .find_map(|(i, c)| {
            units += c.len_utf16();
            (units > limit).then_some(i)
        })
        .unwrap_or(text.len())
}

pub(super) fn chunks(mut rest: &str) -> Vec<&str> {
    let mut pages = Vec::new();
    while !rest.is_empty() {
        let end = prefix_end(rest, BODY_LIMIT);
        if end == rest.len() {
            pages.push(rest);
            break;
        }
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

// Pack complete fandom sections onto a page when possible. Split longer sections
// between entries, and add separators only when two entries share a section.
pub(super) fn catalog_pages(groups: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    fn push_section(pages: &mut Vec<String>, section: String) {
        if let Some(page) = pages.last_mut() {
            if page.encode_utf16().count() + 2 + section.encode_utf16().count() <= BODY_LIMIT {
                page.push_str("\n\n");
                page.push_str(&section);
                return;
            }
        }
        pages.push(section);
    }

    const SEPARATOR: &str = " • ";
    let mut pages = Vec::new();
    for (fandom, entries) in groups.iter().filter(|(_, entries)| !entries.is_empty()) {
        // Keep room for entries even if a custom fandom name is exceptionally long.
        let end = prefix_end(fandom, BODY_LIMIT / 2);
        let ellipsis = if end < fandom.len() { "…" } else { "" };
        let heading = format!("**{}{ellipsis}** ({}):\n", &fandom[..end], entries.len());
        let entry_limit = BODY_LIMIT - heading.encode_utf16().count();
        let mut section = heading.clone();

        for entry in entries {
            let mut rest = entry.as_str();
            let separator = if section.len() == heading.len() {
                ""
            } else {
                SEPARATOR
            };
            if section.encode_utf16().count()
                + separator.encode_utf16().count()
                + rest.encode_utf16().count()
                <= BODY_LIMIT
            {
                section.push_str(separator);
                section.push_str(rest);
                continue;
            }
            if section.len() > heading.len() {
                push_section(&mut pages, std::mem::replace(&mut section, heading.clone()));
            }
            // A single oversized entry still gets the heading on each fragment.
            loop {
                let end = prefix_end(rest, entry_limit);
                if end == rest.len() {
                    break;
                }
                let (part, tail) = rest.split_at(end);
                section.push_str(part);
                push_section(&mut pages, std::mem::replace(&mut section, heading.clone()));
                rest = tail;
            }
            section.push_str(rest);
        }
        push_section(&mut pages, section);
    }
    pages
}

async fn reply(
    ctx: Context<'_>,
    title: &str,
    pages: impl IntoIterator<Item = impl AsRef<str>>,
    visibility: Visibility,
    render: impl Fn(&str) -> Value,
) -> Result<(), Error> {
    for (i, page) in pages.into_iter().enumerate() {
        let page = page.as_ref();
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
    rich_pages(ctx, title, chunks(body.as_ref()), visibility).await
}

pub(in crate::discord) async fn character_catalog(
    ctx: Context<'_>,
    groups: &BTreeMap<String, Vec<String>>,
) -> Result<(), Error> {
    rich_pages(
        ctx,
        "Whiskers' Voice Box",
        catalog_pages(groups),
        Visibility::Public,
    )
    .await
}

async fn rich_pages(
    ctx: Context<'_>,
    title: &str,
    pages: impl IntoIterator<Item = impl AsRef<str>>,
    visibility: Visibility,
) -> Result<(), Error> {
    let accent = Theme::from_env().accent;
    reply(ctx, title, pages, visibility, |page| {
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
    reply(
        ctx,
        tone.style().0,
        chunks(body.as_ref()),
        visibility,
        |page| status_payload(tone, page),
    )
    .await
}
