#!/usr/bin/env bash
set -euo pipefail

# Auto-pull & rebuild Whiskers Bot from origin/main when new commits arrive.
# Usage: sudo bash deploy/auto-update.sh [/path/to/repo]

APP_DIR="/opt/whiskers"
APP_USER="whiskers"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="${1:-${WHISKERS_REPO_DIR:-$(cd "${SCRIPT_DIR}/.." && pwd)}}"
BRANCH="${WHISKERS_BRANCH:-main}"

if [[ ! -d "${REPO_DIR}/.git" ]]; then
  echo "Skipping auto-update: ${REPO_DIR} is not a git clone."
  exit 0
fi

# Allow root (systemd) to operate on a repo owned by another user (e.g. ubuntu).
git config --global --get-all safe.directory 2>/dev/null | grep -Fxq "${REPO_DIR}" \
  || git config --global --add safe.directory "${REPO_DIR}"

git -C "${REPO_DIR}" fetch origin "${BRANCH}" --quiet

LOCAL_SHA="$(git -C "${REPO_DIR}" rev-parse HEAD)"
REMOTE_SHA="$(git -C "${REPO_DIR}" rev-parse "origin/${BRANCH}")"

if [[ "${LOCAL_SHA}" == "${REMOTE_SHA}" ]]; then
  exit 0
fi

echo "==> Update detected (${LOCAL_SHA:0:7} -> ${REMOTE_SHA:0:7}) on branch ${BRANCH}"
CHANGED_FILES="$(git -C "${REPO_DIR}" diff --name-only "${LOCAL_SHA}" "${REMOTE_SHA}")"

git -C "${REPO_DIR}" pull --ff-only --autostash origin "${BRANCH}"

NEEDS_REBUILD=false
if echo "${CHANGED_FILES}" | grep -qE '^(src/|Cargo\.toml$|Cargo\.lock$|build\.rs$)'; then
  NEEDS_REBUILD=true
fi
if [[ ! -x "${APP_DIR}/sp-tts-bot" ]]; then
  NEEDS_REBUILD=true
fi

if [[ "${NEEDS_REBUILD}" == "true" ]]; then
  CARGO_BIN="$(command -v cargo || true)"
  if [[ -z "${CARGO_BIN}" ]]; then
    for candidate in /root/.cargo/bin/cargo /home/*/.cargo/bin/cargo; do
      if [[ -x "${candidate}" ]]; then
        CARGO_BIN="${candidate}"
        CARGO_BIN_DIR="$(dirname "${candidate}")"
        export PATH="${CARGO_BIN_DIR}:${PATH}"
        export CARGO_HOME="${CARGO_BIN_DIR%/*}"
        export RUSTUP_HOME="$(dirname "${CARGO_HOME}")/.rustup"
        break
      fi
    done
  fi

  if [[ -z "${CARGO_BIN}" ]]; then
    echo "ERROR: cargo not found; cannot rebuild updated Rust sources." >&2
    exit 1
  fi

  echo "==> Rebuilding release binary..."
  (cd "${REPO_DIR}" && "${CARGO_BIN}" build --release)
  install -m 750 -o "${APP_USER}" -g "${APP_USER}" \
    "${REPO_DIR}/target/release/sp-tts-bot" "${APP_DIR}/sp-tts-bot.new"
  mv "${APP_DIR}/sp-tts-bot.new" "${APP_DIR}/sp-tts-bot"
fi

# Sync updated character & pronunciation configs (keeping .bak of previous runtime files).
for cfg in characters.toml pronunciation.toml; do
  if echo "${CHANGED_FILES}" | grep -Fxq "${cfg}" && [[ -f "${REPO_DIR}/${cfg}" ]]; then
    if [[ -f "${APP_DIR}/${cfg}" ]]; then
      cp -f "${APP_DIR}/${cfg}" "${APP_DIR}/${cfg}.bak"
    fi
    install -m 644 -o "${APP_USER}" -g "${APP_USER}" "${REPO_DIR}/${cfg}" "${APP_DIR}/${cfg}"
  fi
done

if echo "${CHANGED_FILES}" | grep -Fxq "deploy/whiskers.service"; then
  cp "${REPO_DIR}/deploy/whiskers.service" /etc/systemd/system/whiskers.service
  systemctl daemon-reload
fi

echo "==> Restarting whiskers service..."
systemctl restart whiskers
systemctl is-active --quiet whiskers
echo "==> Whiskers updated cleanly to ${REMOTE_SHA:0:7}."
