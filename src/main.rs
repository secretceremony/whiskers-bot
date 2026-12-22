mod config;
mod discord;
mod state;
mod text;
mod tts;
mod updates;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use poise::serenity_prelude::{self as serenity, GatewayIntents};
use songbird::SerenityInit;
use tokio::sync::RwLock;
use tracing_subscriber::EnvFilter;

use crate::config::{load_toml, BotEnvConfig, CharactersConfig, PronunciationConfig};
use crate::discord::commands::all_commands;
use crate::discord::events::handle_event;
use crate::state::AppState;
use crate::tts::fakeyou::FakeYouProvider;
use crate::tts::fish::FishAudioProvider;
use crate::tts::TtsRouter;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("sp_tts_bot=info,warn")),
        )
        .init();

    let env = match BotEnvConfig::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::error!("{err}");
            std::process::exit(1);
        }
    };

    let characters_path = PathBuf::from("characters.toml");
    let pronunciation_path = PathBuf::from("pronunciation.toml");
    let state_path = PathBuf::from("state.json");

    let characters: CharactersConfig =
        load_toml(&characters_path).expect("failed to load characters.toml");
    let pronunciation: PronunciationConfig =
        load_toml(&pronunciation_path).expect("failed to load pronunciation.toml");
    let persisted = AppState::load_persisted(&state_path);

    let fakeyou = FakeYouProvider::new(env.fakeyou_api_token.clone());
    if let (Some(user), Some(pass)) = (&env.fakeyou_username, &env.fakeyou_password) {
        match fakeyou.login(user, pass).await {
            Ok(()) => tracing::info!("Authenticated with FakeYou account"),
            Err(err) => tracing::warn!("FakeYou login failed (continuing anonymously): {err}"),
        }
    }

    let initial_voices = match fakeyou.fetch_voice_list().await {
        Ok(list) => {
            tracing::info!("Cached {} FakeYou voices in memory", list.len());
            list
        }
        Err(err) => {
            tracing::warn!("Could not prefetch FakeYou voice catalog: {err}");
            Vec::new()
        }
    };

    let fish = env.fish_api_key.clone().map(FishAudioProvider::new);
    if fish.is_some() {
        tracing::info!("Fish Audio fallback enabled (model: s2.1-pro-free)");
    }

    let tts_router = Arc::new(TtsRouter::new(
        fakeyou,
        fish,
        env.fish_default_reference_id.clone(),
    ));

    let app_state = Arc::new(AppState {
        env: env.clone(),
        characters_path,
        pronunciation_path,
        state_path,
        characters: RwLock::new(characters),
        pronunciation: RwLock::new(pronunciation),
        persisted: RwLock::new(persisted),
        voice_catalog: RwLock::new(initial_voices),
        search_sessions: RwLock::new(HashMap::new()),
        announced_guilds_this_run: RwLock::new(HashSet::new()),
        last_speaker_by_guild: RwLock::new(HashMap::new()),
        user_last_tts: RwLock::new(HashMap::new()),
        tts: tts_router,
    });

    let state_for_setup = Arc::clone(&app_state);
    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: all_commands(),
            prefix_options: poise::PrefixFrameworkOptions {
                stripped_dynamic_prefix: Some(|_ctx, msg, state| {
                    Box::pin(async move {
                        let custom = state.get_guild_prefix(msg.guild_id.map(|g| g.get())).await;
                        Ok(crate::state::strip_command_prefix(
                            custom.as_deref(),
                            &msg.content,
                        ))
                    })
                }),
                case_insensitive_commands: true,
                mention_as_prefix: true,
                ignore_bots: true,
                ..Default::default()
            },
            event_handler: |ctx, event, framework, data| {
                Box::pin(handle_event(ctx, event, framework, data))
            },
            ..Default::default()
        })
        .setup(move |ctx, ready, framework| {
            Box::pin(async move {
                tracing::info!("Logged in as {}", ready.user.name);
                poise::builtins::register_globally(ctx, &framework.options().commands).await?;
                Ok(state_for_setup)
            })
        })
        .build();

    let intents = GatewayIntents::non_privileged()
        | GatewayIntents::GUILD_VOICE_STATES
        | GatewayIntents::MESSAGE_CONTENT;

    let mut client = serenity::ClientBuilder::new(&env.discord_token, intents)
        .framework(framework)
        .register_songbird()
        .await
        .expect("Error creating Discord client");

    if let Err(err) = client.start().await {
        tracing::error!("Discord client error: {err}");
    }
}
