#!/usr/bin/env bash
set -euo pipefail

# Grant a trusted friend SSH access to manage /opt/whiskers (restart bot + edit TOML configs)
# without giving them full root sudo access.
# Usage:
#   sudo bash deploy/add-friend-access.sh <friend_username> "<ssh_public_key>"

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Please run with sudo: sudo bash $0 <username> \"<ssh-ed25519 ...>\""
  exit 1
fi

FRIEND_USER="${1:-}"
SSH_KEY="${2:-}"

if [[ -z "${FRIEND_USER}" || -z "${SSH_KEY}" ]]; then
  echo "Usage: sudo bash $0 <username> \"<ssh_public_key>\""
  exit 1
fi

if ! id -u "${FRIEND_USER}" >/dev/null 2>&1; then
  useradd -m -s /bin/bash -G whiskers "${FRIEND_USER}"
else
  usermod -aG whiskers "${FRIEND_USER}"
fi

HOME_DIR="$(eval echo "~${FRIEND_USER}")"
mkdir -p "${HOME_DIR}/.ssh"
chmod 700 "${HOME_DIR}/.ssh"
echo "${SSH_KEY}" >> "${HOME_DIR}/.ssh/authorized_keys"
sort -u -o "${HOME_DIR}/.ssh/authorized_keys" "${HOME_DIR}/.ssh/authorized_keys"
chmod 600 "${HOME_DIR}/.ssh/authorized_keys"
chown -R "${FRIEND_USER}:${FRIEND_USER}" "${HOME_DIR}/.ssh"

# Allow friend group to edit characters.toml & pronunciation.toml, but keep .env secret (600).
chmod 775 /opt/whiskers
chmod 664 /opt/whiskers/characters.toml /opt/whiskers/pronunciation.toml 2>/dev/null || true

# Allow passwordless restart/status/logs for whiskers.service only.
SUDOERS_FILE="/etc/sudoers.d/whiskers-ops"
cat > "${SUDOERS_FILE}" <<EOF
%whiskers ALL=(root) NOPASSWD: /bin/systemctl restart whiskers, /bin/systemctl start whiskers, /bin/systemctl stop whiskers, /bin/systemctl status whiskers, /usr/bin/systemctl restart whiskers, /usr/bin/systemctl start whiskers, /usr/bin/systemctl stop whiskers, /usr/bin/systemctl status whiskers, /bin/journalctl -u whiskers*, /usr/bin/journalctl -u whiskers*
EOF
chmod 440 "${SUDOERS_FILE}"

echo "Granted '${FRIEND_USER}' access to restart Whiskers and edit /opt/whiskers/*.toml."
