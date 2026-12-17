use super::*;
use crate::discord::commands::all_commands;

#[test]
fn menu_covers_the_registered_commands_and_prefix_aliases() {
    let mut text = String::new();
    let theme = Theme::new(Some("bad"), Some("https://example.org/banner.png"));
    for page in PAGES {
        let payload = render(UserId::new(42), page, Some("cat"), &theme);
        let card = &payload["components"][0];
        assert_eq!(card["accent_color"], 0xE77DA7);
        let children = &card["components"];
        assert_eq!(children[0]["type"], 12);
        assert_eq!(
            children[0]["items"][0]["media"]["url"],
            "https://example.org/banner.png"
        );
        let body = children[3]["content"].as_str().unwrap();
        assert!(body.contains("`cat help`") && !body.contains("wk help"));
        text.push_str(body);
        let options = children[5]["components"][0]["options"].as_array().unwrap();
        let selected: Vec<_> = options.iter().filter(|o| o["default"] == true).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0]["value"], page.key);
    }
    for cmd in all_commands() {
        assert!(cmd.prefix_action.is_some() && cmd.slash_action.is_some());
        assert!(
            text.contains(&format!("`/{} ", cmd.name))
                || text.contains(&format!("`/{}`", cmd.name)),
            "{}",
            cmd.name
        );
        for alias in cmd.aliases {
            assert!(text.contains(&format!("`{alias}`")), "{alias}");
        }
    }
}

#[test]
fn only_the_requester_can_navigate_or_close() {
    let owner = UserId::new(42);
    let other = UserId::new(420);
    let data = render(
        owner,
        &OVERVIEW,
        None,
        &Theme::new(None, Some("file:///private")),
    );
    let children = &data["components"][0]["components"];
    let select = children[4]["components"][0]["custom_id"].as_str().unwrap();
    let close = children[5]["components"][1]["custom_id"].as_str().unwrap();
    let pick = Kind::StringSelect {
        values: vec!["voices".into()],
    };
    assert!(matches!(action(select, &pick, owner), Some(Action::Show(p)) if p.key == "voices"));
    assert!(matches!(
        action(close, &Kind::Button, owner),
        Some(Action::Close)
    ));
    assert!(matches!(action(select, &pick, other), Some(Action::Denied)));
    assert!(matches!(
        action(close, &Kind::Button, other),
        Some(Action::Denied)
    ));
    assert!(action("other:42:close", &Kind::Button, owner).is_none());
    assert!(action(select, &Kind::Button, owner).is_none());
    for values in [
        vec![],
        vec!["bad".into()],
        vec!["overview".into(), "personal".into()],
    ] {
        assert!(action(select, &Kind::StringSelect { values }, owner).is_none());
    }
}

#[test]
fn overview_is_a_native_card_that_serenity_can_receive() {
    let theme = Theme::new(Some("#123abc"), None);
    let data = render(UserId::new(42), &OVERVIEW, None, &theme);
    assert_eq!(data["flags"], 32768);
    assert!(data.get("content").is_none() && data.get("embeds").is_none());
    assert_eq!(data["allowed_mentions"]["parse"], json!([]));
    let card = &data["components"][0];
    assert_eq!(card["type"], 17);
    assert_eq!(card["accent_color"], 0x123abc);
    let children = card["components"].as_array().unwrap();
    let kinds: Vec<_> = children
        .iter()
        .map(|c| c["type"].as_u64().unwrap())
        .collect();
    assert_eq!(kinds, [10, 14, 10, 14, 1, 1]);
    assert!(children[0]["content"]
        .as_str()
        .unwrap()
        .contains("Whiskers"));
    let overview = children[2]["content"].as_str().unwrap();
    assert!(overview.contains("wk help") && overview.contains("ww help"));
    let menu = &children[4]["components"][0];
    assert_eq!(menu["type"], 3);
    let labels: Vec<_> = menu["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        [
            "Overview",
            "Voice & Playback",
            "Characters & Voices",
            "Personal Settings",
            "Server Configuration"
        ]
    );
    let buttons = &children[5]["components"];
    assert_eq!(buttons[0]["style"], 5);
    assert_eq!(buttons[0]["url"], REPO_URL);
    assert_eq!(buttons[1]["label"], "Close");

    // Serenity drops unknown top-level components, but must still decode the message.
    let mut wire = serde_json::to_value(serenity::Message::default()).unwrap();
    wire["flags"] = data["flags"].clone();
    wire["components"] = data["components"].clone();
    let mut user = serenity::User::default();
    user.id = UserId::new(42);
    let interaction = json!({
        "type": 3, "id": "11", "application_id": "12", "channel_id": "13",
        "user": user, "message": wire, "token": "", "version": 1,
        "locale": "en-US", "entitlements": [], "attachment_size_limit": 10485760,
        "data": {"custom_id": menu["custom_id"], "component_type": 3, "values": ["server"]}
    });
    let serenity::Interaction::Component(click) = serde_json::from_value(interaction).unwrap()
    else {
        panic!("Expected a component interaction");
    };
    assert!(
        matches!(action(&click.data.custom_id, &click.data.kind, click.user.id), Some(Action::Show(p)) if p.key == "server")
    );
}
