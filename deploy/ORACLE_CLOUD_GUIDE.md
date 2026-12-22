# Oracle Cloud Always Free Setup Guide (Whiskers Bot)

Everything in `deploy/` is ready so your bot runs 24/7 on an Always Free Ubuntu VM and auto-restarts on reboots or crashes.

---

## Step 1 — Create Your Free Oracle Cloud VM
1. Sign up at [cloud.oracle.com](https://cloud.oracle.com) (requires real email + credit/debit card verification; **you will not be charged** as long as you stay on Always Free resources and don't upgrade to Pay-As-You-Go).
2. In the Oracle Cloud Console, go to **Compute -> Instances -> Create Instance**:
   * **Name:** `whiskers-bot`
   * **Image:** **Ubuntu 24.04 Minimal** (or Ubuntu 22.04)
   * **Shape:**
     * **Recommended (easy to get):** **AMD `VM.Standard.E2.1.Micro`** (Always Free, 1 GB RAM) — *tip: build the Linux binary via GitHub Actions or wait ~10–15 min with the automatic 2 GB swapfile.*
     * **If available in your region:** **Ampere ARM `VM.Standard.A1.Flex`** (1–2 OCPUs, 6–12 GB RAM, compiles super fast).
   * **Networking:** Leave default VCN/subnet with **Assign a public IPv4 address** checked. (No inbound firewall ports need to be opened—Discord Gateway & Voice UDP are outbound-only!)
   * **Add SSH keys:** Download/save the private key (e.g. `~/Downloads/ssh-key.key`) and run `chmod 600 ~/Downloads/ssh-key.key` on your Mac.
3. Click **Create** and copy the instance's **Public IP** once it says **Running**.

---

## Step 2 — Clone the Repo & Run Setup (from your VM)

SSH into your Oracle VM and clone the repository so auto-pull updates work automatically:

```bash
# On your local Mac: connect to your VM
ssh -i ~/Downloads/ssh-key.key ubuntu@<VM_IP>

# On the VM: clone the repo and run setup
git clone https://github.com/secretceremony/whiskers-bot.git ~/whiskers-bot
cd ~/whiskers-bot
sudo bash deploy/setup-ubuntu.sh
```

> **Note:** If you already uploaded the project earlier without `.git` (via `rsync --exclude .git`), clone `https://github.com/secretceremony/whiskers-bot.git` into `~/whiskers-bot`, copy your `.env` into `/opt/whiskers/.env`, and run `sudo bash ~/whiskers-bot/deploy/setup-ubuntu.sh`.

---

## Step 3 — Verify, Logs & Auto-Pull Updates
On the VM:
```bash
# Check bot status & live logs
sudo systemctl status whiskers
sudo journalctl -u whiskers -f

# Check auto-pull timer & updater logs (checks GitHub every 5 minutes)
sudo systemctl list-timers whiskers-update.timer
sudo journalctl -u whiskers-update -n 30 --no-pager

# Trigger an immediate pull & rebuild manually anytime
sudo systemctl start whiskers-update.service

# Restart manually after editing /opt/whiskers/characters.toml or .env
sudo systemctl restart whiskers
```

`deploy/setup-ubuntu.sh` installs `whiskers-update.timer` ([deploy/whiskers-update.timer](whiskers-update.timer)) which runs [deploy/auto-update.sh](auto-update.sh) every 5 minutes: when `origin/main` has new commits, it pulls, rebuilds `sp-tts-bot` if Rust files changed, syncs `characters.toml` / `pronunciation.toml` (saving `.bak` copies), and restarts `whiskers` without touching `/opt/whiskers/.env` or `state.json`.

---

## Step 4 — Give Trusted Friends Access (Optional)
Once Whiskers is running 24/7, **everyone in your Discord server can use it without extra accounts**.
If you also want a trusted friend to be able to SSH in, edit `characters.toml` / `pronunciation.toml`, and restart Whiskers (without seeing `.env` or getting full root):

```bash
sudo bash ~/sp-tts-bot/deploy/add-friend-access.sh alice "ssh-ed25519 AAAA... alice@laptop"
```
Then Alice can run:
```bash
ssh alice@<VM_IP>
nano /opt/whiskers/characters.toml
sudo systemctl restart whiskers
```
