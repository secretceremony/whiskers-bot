# Whiskers (`sp-tts-bot`)

Lightweight personal Discord AI-character Text-to-Speech (TTS) bot written in **Rust** (`serenity` + `poise` + `songbird` with DAVE voice encryption), featuring live streaming TTS, **South Park**, **Gravity Falls**, and **JoJo** character voices, and flexible **English + Indonesian** pronunciation.

## Features
- **Low-latency streaming TTS:** Streams **Fish Audio (`s2.1-pro-free`)** WAV/PCM chunks directly into Discord voice channels (`latency=balanced`, `chunk_length=120`) with automatic **FakeYou** fallback.
- **Pre-loaded character voices (21+ in `characters.toml`):**
  - *South Park:* Eric Cartman, Eric Cartman (Angry), Kyle Broflovski, Stan Marsh, Kenny McCormick, Butters Stotch, Chef, Craig Tucker, Tweek Tweak, Clyde Donovan, Tolkien Black
  - *Gravity Falls:* Fiddleford McGucket, Stanley Pines, Stanford Pines, Bill Cipher
  - *JoJo's Bizarre Adventure:* Jotaro Kujo, DIO, Joseph Joestar, Giorno Giovanna, Josuke Higashikata, Yoshikage Kira
- **Per-user character & nickname:** Each user picks their own character (`/character`) and spoken TTS nickname (`/setnickname`), announced only when the speaker changes (`"<nick> says, ..."`).
- **Trigger channel & auto-join/leave:** `/setchannel [#channel]` reads messages aloud automatically (start with `//` to chat silently). Automatically joins occupied voice channels (`/autojoin` to toggle) and leaves when everyone exits.
- **English + Indonesian normalization:** Expands Indonesian chat slang (`yg`, `bgt`, `nggak`, `gw`, `lu`, etc.) and respells Indonesian words phonetically for English-only voice models while keeping English words untouched (`/pronounce`, `/dict`).
- **24/7 Cloud Ready:** Includes `systemd`, Ubuntu setup, trusted-friend SSH access scripts, and `Dockerfile`.

## Commands
| Command | Description |
| :--- | :--- |
| `/join` / `/leave` | Join or leave your current voice channel |
| `/autojoin <true\|false>` | Toggle auto-joining when someone is in a voice channel |
| `/setchannel [#channel]` / `/clearchannel` | Bind or unbind the auto-TTS text channel (`//` prefix ignores messages) |
| `/setnickname [name]` | Set or reset your spoken TTS nickname |
| `/character <name>` | Pick your personal character voice (with autocomplete) |
| `/characters` | List all available characters in `characters.toml` |
| `/searchvoice <query>` | Search Fish Audio (live) and FakeYou (cached) voice catalogs |
| `/addcharacter <key> <name> <token>` | Save a new voice to `characters.toml` without restarting |
| `/say <text> [character]` | Speak once via slash command |
| `/pronounce <auto\|indo\|raw>` | Choose your pronunciation mode |
| `/dict <word> <phonetic>` | Teach a custom word-to-phonetic override |
| `/skip` / `/stop` | Skip current audio or clear the queue |

## Prerequisites
- **Rust** (`1.83+` via [rustup](https://rustup.rs))
- **libopus** (`brew install opus` on macOS, or `sudo apt install pkg-config libopus-dev` on Ubuntu/Debian)

## Local Setup
1. Create a bot in the [Discord Developer Portal](https://discord.com/developers/applications) and enable **Message Content Intent** under *Bot -> Privileged Gateway Intents*.
2. Invite the bot with `bot` + `applications.commands` scopes and permissions: `View Channels`, `Send Messages`, `Connect`, `Speak`.
3. Copy `.env.example` to `.env` and fill in your credentials:
   ```bash
   cp .env.example .env
   ```
   - `DISCORD_TOKEN` *(required)*
   - `FISH_API_KEY` *(optional, free tier `s2.1-pro-free` at [fish.audio](https://fish.audio))*
   - `FAKEYOU_USERNAME` / `FAKEYOU_PASSWORD` / `FAKEYOU_API_TOKEN` *(optional)*
4. Run tests and start the bot:
   ```bash
   cargo test
   cargo run --release
   ```

## 24/7 Deployment (Oracle Cloud / Ubuntu VPS)
See [deploy/ORACLE_CLOUD_GUIDE.md](deploy/ORACLE_CLOUD_GUIDE.md) for full instructions on running Whiskers 24/7 with `systemd` (`deploy/setup-ubuntu.sh`, `deploy/whiskers.service`) and granting trusted friends restart/config access (`deploy/add-friend-access.sh`).

## Project Structure
```text
├── characters.toml        # Character registry (South Park, Gravity Falls, JoJo, custom)
├── pronunciation.toml     # Indo slang map, English keep-list, phonetic overrides
├── deploy/                # Ubuntu setup, systemd unit, friend SSH access script, Oracle guide
├── Dockerfile             # Multi-stage Linux Docker build
└── src/
    ├── main.rs            # Startup, voice catalog cache, Poise + Songbird setup
    ├── config.rs          # Environment & TOML config loaders
    ├── state.rs           # Shared persisted state (channels, nicknames, cooldowns)
    ├── discord/           # Slash commands, event hooks, Songbird voice queue
    ├── tts/               # Fish Audio streaming & FakeYou TTS providers
    └── text/              # Discord cleanup & English/Indonesian phonetic normalizer
```
