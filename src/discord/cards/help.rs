use poise::serenity_prelude::{
    ButtonStyle, CreateActionRow, CreateButton, CreateSelectMenu, CreateSelectMenuKind,
    CreateSelectMenuOption, UserId,
};
use serde_json::{json, Value};

use super::{container, separator, text};

pub(crate) const REPO_URL: &str = "https://github.com/secretceremony/whiskers-bot";
pub(super) const ID_PREFIX: &str = "whiskers:help:";

const DEFAULT_ACCENT: u32 = 0xE77DA7;

pub(super) struct Theme {
    pub(super) accent: u32,
    banner: Option<reqwest::Url>,
}

impl Theme {
    pub(super) fn new(color: Option<&str>, banner: Option<&str>) -> Self {
        let color = color.unwrap_or_default().trim();
        let hex = color.strip_prefix('#').unwrap_or(color);
        let accent = if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            u32::from_str_radix(hex, 16).unwrap_or(DEFAULT_ACCENT)
        } else {
            DEFAULT_ACCENT
        };
        let banner = banner
            .and_then(|s| reqwest::Url::parse(s.trim()).ok())
            .filter(|u| u.scheme() == "https" && u.username().is_empty() && u.password().is_none());
        Self { accent, banner }
    }

    pub(super) fn from_env() -> Self {
        Self::new(
            std::env::var("HELP_ACCENT_COLOR").ok().as_deref(),
            std::env::var("HELP_BANNER_URL").ok().as_deref(),
        )
    }
}

pub(super) struct Page {
    pub key: &'static str,
    label: &'static str,
    body: &'static str,
}

pub(super) const OVERVIEW: Page = Page {
    key: "overview",
    label: "Overview",
    body: "Nyahello! Let's give your messages a voice.\n\n\
           1. Hop into a voice channel. Use `/join` if I'm not there.\n\
           2. Choose a voice with `/character` or try `/randomchar`.\n\
           3. Send a message in the trigger channel, or try `/say hello`.\n\n\
           Start a message with `//` to chat silently.\n\
           Open `/help` again with a text prefix (alias: `guide`).",
};

pub(super) const PAGES: &[Page] = &[
    OVERVIEW,
    Page {
        key: "playback",
        label: "Voice & Playback",
        body: "`/join` · Bring Whiskers into your voice channel.\n\
               `/leave` · Disconnect from voice.\n\
               `/say <text>` · Speak once in your current voice.\n\
               `/sayas <char> <text>` · Switch voices for one line.\n\
               `/preset [key]` · List or play catchphrases (`meme`, `catchphrase`).\n\
               `/skip` · Skip the current clip.\n\
               `/stop` · Stop playback and clear the queue.\n\n\
               **Fish Audio tip:** Try `(laughing)` or `(whispering)` in your line.",
    },
    Page {
        key: "voices",
        label: "Characters & Voices",
        body: "`/characters [fandom]` · Browse voices with series filter & details (`chars`).\n\
               `/character [name]` · Pick a voice or open the Series -> Character menu (`char`).\n\
               `/randomchar` · Choose a voice at random (`random`).\n\
               `/volume [percent] [char]` · View or tune per-character volume (`vol`).\n\
               `/speed [multiplier] [char]` · View or tune Fish Audio speech speed (`0.5`–`2.0`).\n\n\
               `/searchvoice <query>` · Search Fish Audio & FakeYou and equip/save live.\n\
               `/addcharacter <key> <name> <token> [provider] [franchise]` · Save a voice manually.",
    },
    Page {
        key: "personal",
        label: "Personal Settings",
        body: "`/myinfo` · Check your voice, nickname, pronunciation and server settings (`whoami`).\n\
               `/setnickname [name]` · Set your spoken name or omit it to reset (`nick`).\n\
               `/pronounce <auto|indo|raw>` · Choose English and Indonesian, Indonesian only, or unprocessed text.",
    },
    Page {
        key: "server",
        label: "Server Configuration",
        body: "`/setchannel [#channel]` · Read messages here or in the specified channel.\n\
               `/clearchannel` · Turn off trigger-channel speech.\n\
               `/autojoin <true|false>` · Toggle automatic voice joins.\n\
               `/allowvc [#vc]` / `/removevc [#vc]` · Restrict Whiskers to selected VCs.\n\
               `/setupdatechannel [#channel]` / `/clearupdatechannel` · Configure update notices.\n\
               `/setprefix <prefix>` · Change the text prefix or use `default` to reset (`prefix`).\n\n\
               **Shared across servers**\n\
               `/dict <word> <phonetic>` · Teach the bot a pronunciation.",
    },
];

pub(super) fn render(owner: UserId, page: &Page, prefix: Option<&str>, theme: &Theme) -> Value {
    let examples = match prefix {
        Some(p) => format!("`{p} help`"),
        None => "`wk help` or `ww help`".to_owned(),
    };
    let options = PAGES
        .iter()
        .map(|p| CreateSelectMenuOption::new(p.label, p.key).default_selection(p.key == page.key))
        .collect();
    let menu = CreateActionRow::SelectMenu(
        CreateSelectMenu::new(
            format!("{ID_PREFIX}{owner}:page"),
            CreateSelectMenuKind::String { options },
        )
        .placeholder("Choose a category"),
    );
    let buttons = CreateActionRow::Buttons(vec![
        CreateButton::new_link(REPO_URL).label("GitHub"),
        CreateButton::new(format!("{ID_PREFIX}{owner}:close"))
            .label("Close")
            .style(ButtonStyle::Danger),
    ]);

    let mut items = Vec::new();
    if let Some(url) = &theme.banner {
        items.push(json!({"type": 12, "items": [{"media": {"url": url.as_str()}, "description": "Whiskers banner"}]}));
    }
    items.extend([
        text(format!("## Whiskers  ·  {}", page.label)),
        separator(),
        text(format!(
            "{}\n\n-# Text commands: {examples} · Aliases work with text prefixes.",
            page.body
        )),
        separator(),
        json!(menu),
        json!(buttons),
    ]);
    container(theme.accent, items)
}
