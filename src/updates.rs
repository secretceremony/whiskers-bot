/// Version tag & human-friendly release highlights announced on startup when updated.
pub const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GIT_SHA: &str = env!("WHISKERS_GIT_SHA");
pub const GIT_SUBJECT: &str = env!("WHISKERS_GIT_SUBJECT");

pub const RELEASE_HIGHLIGHTS: &[&str] = &[
    "Added new characters: **Korekiyo** & **Kiibo** (Danganronpa), **GLaDOS** (Portal), **MHA** cast (Deku, Bakugo, Todoroki, All Might, Uraraka), **SpongeBob**, **Mickey Mouse**, **Prabowo**, and **Jokowi**!",
    "Added `/volume` and `/speed` commands + per-character defaults so noisy or slow voices can be tuned.",
    "Raised TTS text limit to **500 chars** with a chat warning when a message gets clipped.",
    "Added `/allowvc` & `/removevc` so Whiskers only joins selected voice channels.",
    "Upgraded `/characters`, `/character` (Series -> Character picker), and `/searchvoice` (one-click equip/save from API) with interactive Discord menus!",
    "Added automatic update notices (configure with `/setupdatechannel` / `/clearupdatechannel`).",
];

/// Unique build identifier used to detect when the bot has been updated.
pub fn current_build_id() -> String {
    format!("{PACKAGE_VERSION}+{GIT_SHA}")
}

pub fn format_update_notice() -> String {
    let bullets = RELEASE_HIGHLIGHTS
        .iter()
        .map(|line| format!("• {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "**Build:** `v{PACKAGE_VERSION}` (`{GIT_SHA}` — *{GIT_SUBJECT}*)\n\n{bullets}"
    )
}
