mod cards;
// `poise::command` emits an unreachable-code lint inside `_parse_prefix` for `#[rest]` args.
#[allow(unreachable_code)]
pub mod commands;
pub mod events;
pub mod voice;

use std::sync::Arc;
use crate::state::AppState;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Context<'a> = poise::Context<'a, Arc<AppState>, Error>;
