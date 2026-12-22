#!/usr/bin/env bash
set -euo pipefail

# Setup script for Ubuntu (22.04 / 24.04) on Oracle Cloud Always Free (AMD Micro or ARM A1).
# Run as a sudo-capable user (e.g. `ubuntu`):
#   sudo bash deploy/setup-ubuntu.sh

APP_DIR="/opt/whiskers"
APP_USER="whiskers"

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Please run with sudo: sudo bash $0"
  exit 1
fi

echo "==> Installing system dependencies (libopus, pkg-config, build tools)..."
apt-get update -y
apt-get install -y --no-install-recommends \
  ca-certificates curl git pkg-config build-essential libopus-dev

# Add a 2G swapfile if total RAM is under 2 GB (prevents OOM on 1 GB AMD Micro VMs if compiling locally).
MEM_KB=$(awk '/MemTotal/ {print $2}' /proc/meminfo)
if [[ "${MEM_KB}" -lt 2000000 ]] && [[ ! -f /swapfile ]]; then
  echo "==> Low RAM detected (<2 GB); creating 2G /swapfile..."
  fallocate -l 2G /swapfile
  chmod 600 /swapfile
  mkswap /swapfile
  swapon /swapfile
  echo '/swapfile none swap sw 0 0' >> /etc/fstab
fi

if ! id -u "${APP_USER}" >/dev/null 2>&1; then
  echo "==> Creating service user '${APP_USER}'..."
  useradd --system --create-home --home-dir "${APP_DIR}" --shell /usr/sbin/nologin "${APP_USER}"
fi

mkdir -p "${APP_DIR}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

# Copy runtime config files if present in the repo directory.
for f in characters.toml pronunciation.toml .env; do
  if [[ -f "${REPO_DIR}/${f}" ]]; then
    cp -n "${REPO_DIR}/${f}" "${APP_DIR}/${f}" || true
  fi
done

# If a compiled Linux binary wasn't provided yet, install Rust and build it.
if [[ -x "${REPO_DIR}/sp-tts-bot" ]]; then
  install -m 750 "${REPO_DIR}/sp-tts-bot" "${APP_DIR}/sp-tts-bot.new"
  mv "${APP_DIR}/sp-tts-bot.new" "${APP_DIR}/sp-tts-bot"
elif [[ -x "${REPO_DIR}/target/release/sp-tts-bot" ]]; then
  install -m 750 "${REPO_DIR}/target/release/sp-tts-bot" "${APP_DIR}/sp-tts-bot.new"
  mv "${APP_DIR}/sp-tts-bot.new" "${APP_DIR}/sp-tts-bot"
else
  echo "==> No prebuilt Linux binary found; installing Rust & compiling release binary..."
  if ! command -v cargo >/dev/null 2>&1; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  fi
  # shellcheck disable=SC1091
  source "${HOME}/.cargo/env"
  (cd "${REPO_DIR}" && cargo build --release)
  install -m 750 "${REPO_DIR}/target/release/sp-tts-bot" "${APP_DIR}/sp-tts-bot.new"
  mv "${APP_DIR}/sp-tts-bot.new" "${APP_DIR}/sp-tts-bot"
fi

chmod 750 "${APP_DIR}/sp-tts-bot"
chown -R "${APP_USER}:${APP_USER}" "${APP_DIR}"
if [[ -f "${APP_DIR}/.env" ]]; then
  chmod 600 "${APP_DIR}/.env"
fi

echo "==> Installing systemd service & auto-update timer..."
chmod +x "${SCRIPT_DIR}/auto-update.sh"
cp "${SCRIPT_DIR}/whiskers.service" /etc/systemd/system/whiskers.service
sed "s|__REPO_DIR__|${REPO_DIR}|g" "${SCRIPT_DIR}/whiskers-update.service" > /etc/systemd/system/whiskers-update.service
cp "${SCRIPT_DIR}/whiskers-update.timer" /etc/systemd/system/whiskers-update.timer
systemctl daemon-reload
systemctl enable whiskers
systemctl enable --now whiskers-update.timer

if [[ -f "${APP_DIR}/.env" ]]; then
  systemctl restart whiskers
  echo "==> Whiskers is running! Check logs with: sudo journalctl -u whiskers -f"
else
  echo "==> Next: copy your .env to ${APP_DIR}/.env, then run: sudo systemctl start whiskers"
fi
