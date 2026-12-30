#!/usr/bin/env bash
# Runs as root inside a CI VM. TOKEN, REPO, RUNNER_NAME, and RUNNER_LABEL arrive as
# environment variables from Azure Run Command.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

for _ in $(seq 1 120); do
  [[ -e /var/lib/fdai-ci-bootstrap-ready ]] && break
  sleep 10
done
[[ -e /var/lib/fdai-ci-bootstrap-ready ]] || { echo "bootstrap did not finish" >&2; exit 1; }

cd /opt/actions-runner
if [[ -f .runner ]]; then
  echo "this VM already holds a runner registration" >&2
  exit 1
fi

# Every runner needs the same work folder: the shared compile cache keys on source paths, and /mnt is
# the fast local disk.
# config.sh reads ACTIONS_RUNNER_INPUT_* so the token stays out of the process list.
ACTIONS_RUNNER_INPUT_TOKEN="$TOKEN" sudo --preserve-env=ACTIONS_RUNNER_INPUT_TOKEN -u fdairunner \
  ./config.sh --unattended --url "https://github.com/${REPO}" --name "$RUNNER_NAME" --labels "$RUNNER_LABEL" \
  --work /mnt/fdai-ci/work
./svc.sh install fdairunner

unit="$(cat .service)"
install -d "/etc/systemd/system/${unit}.d"
cat >"/etc/systemd/system/${unit}.d/10-fdai-storage.conf" <<'CONF'
[Unit]
After=docker.service mnt.mount network-online.target
Requires=docker.service
RequiresMountsFor=/mnt
StartLimitIntervalSec=0

[Service]
ExecStartPre=+/usr/local/sbin/fdai-ci-storage
Environment=RUNNER_TOOL_CACHE=/mnt/fdai-ci/toolcache
Environment=TRIVY_CACHE_DIR=/mnt/fdai-ci/cache/trivy
Environment=XDG_CACHE_HOME=/mnt/fdai-ci/cache/xdg
Environment=BUILDX_CONFIG=/mnt/fdai-ci/cache/buildx
Restart=always
RestartSec=10
CONF
systemctl daemon-reload
systemctl enable "$unit"
systemctl restart "$unit"
sleep 5
systemctl is-active "$unit"
