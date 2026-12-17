# Whiskers (`sp-tts-bot`)

Lightweight personal Discord AI-character Text-to-Speech (TTS) bot written in **Rust** (`serenity` + `poise` + `songbird` with DAVE voice encryption), featuring live streaming TTS, **South Park**, **Gravity Falls**, and **JoJo** character voices, and flexible **English + Indonesian** pronunciation.

## Features
- **Low-latency streaming TTS:** Streams **Fish Audio (`s2.1-pro-free`)** WAV/PCM chunks directly into Discord voice channels (`latency=balanced`, `chunk_length=120`) with automatic **FakeYou** fallback.
- **Pre-loaded character voices (67 in `characters.toml` across 7 fandoms):**
  - *South Park:* Cartman, Kyle, Stan, Kenny, Butters, Chef, Craig, Tweek, Clyde, Tolkien, Randy, Mr. Garrison, Wendy, Jimmy, Timmy, Ike, Pip
  - *Gravity Falls:* Dipper, Mabel, Stanley, Stanford, Soos, Fiddleford McGucket, Bill Cipher
  - *JoJo's Bizarre Adventure:* Jotaro, DIO, Joseph, Kakyoin, Polnareff, Josuke, Kira, Giorno, Bruno, Jolyne
  - *Project SEKAI:* Mafuyu, Minori, Kanade, Ena, Mizuki, Hatsune Miku, Ichika, Kohane, Tsukasa, Emu, Rui
  - *Devil May Cry:* Vergil, Dante, Nero, V, Lady, Trish
  - *Danganronpa:* Toko Fukawa, Monokuma, Junko, Makoto, Kyoko, Byakuya, Hajime, Chiaki, Nagito, Kokichi
  - *Chiikawa:* Chiikawa, Hachiware, Usagi, Momonga, Kurimanju
- **Slash & prefix commands:** Supports both `/slash` commands and `wk` / `ww` text prefixes (customizable per server via `/setprefix`, e.g. `wk help`, `ww say halo`).
- **Per-user character & nickname:** Each user picks their own character (`/character`, `/randomchar`) and spoken TTS nickname (`/setnickname`), announced only when the speaker changes (`"<nick> says, ..."`).
- **Trigger channel & auto-join/leave:** `/setchannel [#channel]` reads messages aloud automatically (start with `//` to chat silently). Automatically joins occupied voice channels (`/autojoin` to toggle) and leaves when everyone exits.
- **English + Indonesian normalization:** Expands Indonesian chat slang (`yg`, `bgt`, `nggak`, `gw`, `lu`, `gacor`, `mabar`, etc.) and respells Indonesian words phonetically for English-only voice models while keeping English words untouched (`/pronounce`, `/dict`).
- **24/7 Cloud Ready:** Includes `systemd`, Ubuntu setup, trusted-friend SSH access scripts, and `Dockerfile`.

## Commands
| Command | Description |
| :--- | :--- |
| `/help` (`guide`) | Whiskers cat-girl quick guide, tips, and repo link |
| `/myinfo` (`whoami`) | Show your current character, nickname, mode, and server settings |
| `/setprefix <prefix>` | Set or reset the server text prefix (default: `wk` / `ww`) |
| `/join` / `/leave` | Join or leave your current voice channel |
| `/autojoin <true\|false>` | Toggle auto-joining when someone is in a voice channel |
| `/setchannel [#channel]` / `/clearchannel` | Bind or unbind the auto-TTS text channel (`//` prefix ignores messages) |
| `/setnickname [name]` (`nick`) | Set or reset your spoken TTS nickname |
| `/character <name>` (`char`) | Pick your personal character voice (search by name or fandom) |
| `/characters [fandom]` (`chars`) | List available characters grouped by fandom |
| `/randomchar` (`random`) | Pick a random character voice |
| `/preset [key]` (`meme`) | Play an iconic catchphrase clip in VC |
| `/searchvoice <query>` | Search Fish Audio (live) and FakeYou (cached) voice catalogs |
| `/addcharacter <key> <name> <token>` | Save a new voice to `characters.toml` without restarting |
| `/say <text>` / `/sayas <char> <text>` | Speak once via command |
| `/pronounce <auto\|indo\|raw>` | Choose your pronunciation mode |
| `/dict <word> <phonetic>` | Teach a custom word-to-phonetic override |
| `/skip` / `/stop` | Skip current audio or clear the queue |

## Interactive help

Open `/help`, `wk help`, `ww help` or the `guide` prefix alias. A custom server prefix replaces `wk` and `ww` as usual. Choose a category to update the message in place. Only the requester can change pages or close the menu; others receive a private hint. Help menus stay active until closed or until their message is deleted. The GitHub link is public.

Optional `.env` settings (restart after changes):

- `HELP_ACCENT_COLOR=E77DA7` — six hex digits, optionally prefixed with `#` inside quotes. Invalid colors use the default pink.
- `HELP_BANNER_URL` — a public HTTPS image URL without credentials. Omit it for no banner. Whiskers does not check that Discord can fetch the image.

**Compatibility:** `src/discord/cards/` uses Serenity's HTTP client for the Components V2 payload because Poise 0.6's reply builder accepts only action rows. The minimum Serenity patch is now 0.12.5: it skips unsupported top-level containers when decoding messages instead of losing the interaction. Routing uses the returned custom ID, not the decoded layout. Poise 0.6.2 already requires that patch. `cargo tree -i serenity` showed a single 0.12.5 shared with Songbird 0.6.1; `cargo tree -i davey` showed 0.1.5 through Songbird. No new crates or framework changes.

If Discord rejects the initial payload as invalid or empty (HTTP 400, code 50035 or 50006), Whiskers sends the original text guide instead. It does not retry an ambiguous delivery or attempt to convert an existing V2 message back to text.

**Before merging to main**, test in Discord with two accounts:

1. Open separate slash and prefix menus. Check the five categories, selected page, GitHub link, accent, and layout both with and without a banner.
2. From the second account, try the dropdown and Close. Confirm the private hint and no change to the original message. Close each menu as its requester.
3. Check `guide` and a custom prefix on a test server. Verify help stays silent in the trigger channel and a normal TTS line still plays in voice.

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
