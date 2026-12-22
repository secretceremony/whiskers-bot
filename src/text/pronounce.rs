use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::PronunciationConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PronounceMode {
    /// Detect Indonesian tokens & slang automatically while leaving English words untouched.
    #[default]
    Auto,
    /// Force Indonesian phonetic respelling on all non-keep tokens.
    Indo,
    /// Send cleaned text directly without phonetic respelling.
    Raw,
}

impl std::fmt::Display for PronounceMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auto => write!(f, "auto"),
            Self::Indo => write!(f, "indo"),
            Self::Raw => write!(f, "raw"),
        }
    }
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"https?://\S+").expect("valid URL regex"))
}

fn custom_emoji_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<a?:([a-zA-Z0-9_]+):\d+>").expect("valid emoji regex"))
}

fn mention_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<@!?(\d+)>").expect("valid mention regex"))
}

fn channel_mention_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<#(\d+)>").expect("valid channel mention regex"))
}

fn whitespace_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").expect("valid whitespace regex"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanedText {
    pub text: String,
    pub truncated: bool,
    pub original_chars: usize,
}

/// Clean Discord-specific syntax (URLs, custom emojis, user mentions), cap length,
/// and report whether the message exceeded `max_chars`.
pub fn clean_discord_text_with_meta(
    raw: &str,
    mention_names: &HashMap<u64, String>,
    max_chars: usize,
) -> Option<CleanedText> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("//") {
        return None;
    }

    // Replace Discord <@id> mentions with TTS-friendly nicknames.
    let with_mentions = mention_regex().replace_all(trimmed, |caps: &regex::Captures<'_>| {
        caps.get(1)
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .and_then(|id| mention_names.get(&id))
            .cloned()
            .unwrap_or_else(|| "someone".to_string())
    });

    // Replace <#channel_id> with "channel".
    let with_channels = channel_mention_regex().replace_all(&with_mentions, "channel");
    // Strip URLs so the TTS doesn't spell out links.
    let without_urls = url_regex().replace_all(&with_channels, "");
    // Keep only the readable name of custom Discord emojis.
    let with_emojis = custom_emoji_regex().replace_all(&without_urls, "$1");
    let collapsed = whitespace_regex().replace_all(with_emojis.trim(), " ");

    let cleaned = collapsed.trim();
    if cleaned.is_empty() {
        return None;
    }

    let original_chars = cleaned.chars().count();
    let truncated = original_chars > max_chars;
    let text: String = cleaned.chars().take(max_chars).collect();
    Some(CleanedText {
        text,
        truncated,
        original_chars,
    })
}

/// Clean Discord-specific syntax (URLs, custom emojis, user mentions) and cap length.
#[cfg(test)]
pub fn clean_discord_text(
    raw: &str,
    mention_names: &HashMap<u64, String>,
    max_chars: usize,
) -> Option<String> {
    clean_discord_text_with_meta(raw, mention_names, max_chars).map(|c| c.text)
}

/// Normalize mixed English + Indonesian text into English-TTS-friendly phrasing.
pub fn normalize_for_tts(text: &str, mode: PronounceMode, cfg: &PronunciationConfig) -> String {
    if mode == PronounceMode::Raw {
        return text.to_string();
    }

    let mut out = Vec::new();
    for raw_token in text.split_whitespace() {
        out.push(normalize_token(raw_token, mode, cfg));
    }
    out.join(" ")
}

fn normalize_token(token: &str, mode: PronounceMode, cfg: &PronunciationConfig) -> String {
    let (prefix, core, suffix) = split_punctuation(token);
    if core.is_empty() || !core.chars().all(|c| c.is_ascii_alphabetic()) {
        return token.to_string();
    }

    let lower = core.to_ascii_lowercase();

    // 1. Custom dictionary overrides always win.
    if let Some(mapped) = cfg.custom_overrides.get(&lower) {
        return format!("{prefix}{mapped}{suffix}");
    }

    // 2. Indonesian slang / shorthand expansion.
    if let Some(mapped) = cfg.slang_map.get(&lower) {
        return format!("{prefix}{mapped}{suffix}");
    }

    // 3. Respect explicit English keep-words.
    if cfg.english_keep.contains(&lower) {
        return token.to_string();
    }

    // 4. In Auto mode, leave tokens that look clearly English untouched.
    if mode == PronounceMode::Auto && !looks_indonesian(&lower) {
        return token.to_string();
    }

    let respelled = indo_to_english_phonetic(&lower);
    format!("{prefix}{respelled}{suffix}")
}

fn split_punctuation(token: &str) -> (&str, &str, &str) {
    let start = token
        .find(|c: char| c.is_alphanumeric())
        .unwrap_or(token.len());
    let end = token
        .rfind(|c: char| c.is_alphanumeric())
        .map(|idx| idx + token[idx..].chars().next().map_or(0, char::len_utf8))
        .unwrap_or(start);

    if start >= end {
        (token, "", "")
    } else {
        (&token[..start], &token[start..end], &token[end..])
    }
}

/// Heuristic to distinguish Indonesian words from English words in mixed sentences.
fn looks_indonesian(word: &str) -> bool {
    if word.len() <= 2 {
        return false;
    }

    // Distinctly English clusters/suffixes stay English.
    const ENGLISH_MARKERS: &[&str] = &[
        "th", "sh", "ch", "wh", "qu", "oo", "ee", "ck", "ght", "tion", "sion", "ing", "ment",
        "ness", "able", "ible", "ous", "ph",
    ];
    if ENGLISH_MARKERS.iter().any(|m| word.contains(m)) {
        return false;
    }
    if word.contains('w') && (word.starts_with("wh") || word.ends_with("ew") || word.ends_with("ow")) {
        return false;
    }
    if word.contains('y') && word.ends_with('y') && word.len() > 3 {
        return false;
    }

    // Strong Indonesian orthographic/morphological markers.
    const INDO_PREFIXES: &[&str] = &["meng", "meny", "mem", "men", "ber", "ter", "per", "di", "ke", "se"];
    const INDO_SUFFIXES: &[&str] = &["nya", "kan", "lah", "kah", "dong", "sih", "pun"];
    const INDO_CLUSTERS: &[&str] = &["ng", "ny", "sy", "kh", "ai", "au", "oi"];

    if INDO_CLUSTERS.iter().any(|c| word.contains(c))
        || INDO_SUFFIXES.iter().any(|s| word.ends_with(s) && word.len() > s.len() + 2)
        || INDO_PREFIXES.iter().any(|p| word.starts_with(p) && word.len() > p.len() + 3)
    {
        return true;
    }

    // Words ending in open vowels 'a', 'i', 'u' or starting with 'c'+vowel (rare in English).
    word.starts_with("ca")
        || word.starts_with("ci")
        || word.starts_with("cu")
        || word.starts_with("ce")
        || word.starts_with("co")
        || word.ends_with('a')
        || word.ends_with('i')
        || word.ends_with('u')
}

/// Convert Indonesian orthography into rough English phonetic spelling.
fn indo_to_english_phonetic(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let mut out = String::with_capacity(word.len() * 2);
    let mut i = 0;

    while i < chars.len() {
        let cur = chars[i];
        let next = chars.get(i + 1).copied();

        match (cur, next) {
            ('s', Some('y')) => {
                out.push_str("sh");
                i += 2;
            }
            ('k', Some('h')) => {
                out.push('h');
                i += 2;
            }
            ('n', Some('g')) => {
                out.push_str("ng");
                i += 2;
            }
            ('n', Some('y')) => {
                out.push_str("ny");
                i += 2;
            }
            ('a', Some('i')) => {
                out.push_str("eye");
                i += 2;
            }
            ('a', Some('u')) => {
                out.push_str("ow");
                i += 2;
            }
            ('c', _) => {
                out.push_str("ch");
                i += 1;
            }
            ('u', _) => {
                out.push_str("oo");
                i += 1;
            }
            ('i', _) => {
                out.push_str("ee");
                i += 1;
            }
            ('a', _) => {
                out.push_str("ah");
                i += 1;
            }
            _ => {
                out.push(cur);
                i += 1;
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cfg() -> PronunciationConfig {
        let mut cfg = PronunciationConfig::default();
        cfg.english_keep.insert("bro".into());
        cfg.english_keep.insert("check".into());
        cfg.slang_map.insert("yg".into(), "yahng".into());
        cfg.slang_map.insert("bgt".into(), "bah-ngeut".into());
        cfg.slang_map.insert("nggak".into(), "ung-gah".into());
        cfg.custom_overrides
            .insert("jakarta".into(), "jah-kahr-tah".into());
        cfg
    }

    #[test]
    fn mixed_indo_english_sentence_preserves_english() {
        let cfg = sample_cfg();
        let res = normalize_for_tts(
            "bro check yg ini, jakarta lucu bgt nggak",
            PronounceMode::Auto,
            &cfg,
        );
        assert_eq!(
            res,
            "bro check yahng eenee, jah-kahr-tah loochoo bah-ngeut ung-gah"
        );
    }

    #[test]
    fn clean_discord_text_skips_silent_prefix_and_urls() {
        let mentions = HashMap::from([(42, "Budi".to_string())]);
        assert_eq!(clean_discord_text("// secret chat", &mentions, 200), None);
        assert_eq!(
            clean_discord_text("halo <@42> lihat https://example.com <:kekw:12345>", &mentions, 200),
            Some("halo Budi lihat kekw".to_string())
        );

        let clipped = clean_discord_text_with_meta(&"a".repeat(520), &mentions, 500).unwrap();
        assert!(clipped.truncated);
        assert_eq!(clipped.original_chars, 520);
        assert_eq!(clipped.text.chars().count(), 500);
    }
}
