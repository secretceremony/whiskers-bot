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

## Step 2 — Upload the Project & Run Setup (from your Mac)

Replace `<VM_IP>` and `<SSH_KEY>` with your Oracle VM public IP and private key path:

```bash
# 1. Copy the project (excluding macOS target/ artifacts) to the VM
rsync -avz --exclude target --exclude .git --exclude .cargo/config.toml \
  -e "ssh -i ~/Downloads/ssh-key.key" \
  /Users/mac/Documents/Projects/sp-tts-bot/ ubuntu@<VM_IP>:~/sp-tts-bot/

# 2. SSH in and run the one-step setup script
ssh -i ~/Downloads/ssh-key.key ubuntu@<VM_IP> "cd ~/sp-tts-bot && sudo bash deploy/setup-ubuntu.sh"
```

*(Tip: If you used the 1 GB AMD Micro VM and prefer not to compile on the VM, push this repo to a **private** GitHub repo—make sure `.env` stays ignored by `.gitignore`!—download the `sp-tts-bot-linux-x86_64` artifact from GitHub Actions, put it in `~/sp-tts-bot/sp-tts-bot`, and re-run `sudo bash deploy/setup-ubuntu.sh`.)*

---

## Step 3 — Verify & Manage
On the VM:
```bash
# Check status & live logs
sudo systemctl status whiskers
sudo journalctl -u whiskers -f

# Restart after editing /opt/whiskers/characters.toml or .env
sudo systemctl restart whiskers
```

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
