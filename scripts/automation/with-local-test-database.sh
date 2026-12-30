#!/usr/bin/env bash
#
# Runs one command with its own empty PostgreSQL server and removes the server afterwards.
#
#   scripts/automation/with-local-test-database.sh \
#     cargo test -p fdai-isolated-executor --lib -- --ignored
#
# The command gets the address in FDAI_VALIDATION_DATABASE_URL. Each run starts a new container on a
# free loopback port, so parallel runs and the databases of a running installation stay apart.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

if [ "$#" -eq 0 ]; then
  echo "usage: $0 <command> [argument...]" >&2
  exit 2
fi
if ! command -v docker >/dev/null 2>&1; then
  echo "with-local-test-database: docker is not installed." >&2
  exit 2
fi

# The same image as the PostgreSQL job in .github/workflows/ci.yml.
image="${FDAI_TEST_DATABASE_IMAGE:-pgvector/pgvector:pg16}"
container="$(docker run --detach --rm \
  --label fdai.purpose=local-test-database \
  --env POSTGRES_HOST_AUTH_METHOD=trust \
  --env POSTGRES_USER=fdai \
  --env POSTGRES_DB=fdai_validation \
  --publish 127.0.0.1::5432 \
  "$image" -c max_connections=300 -c fsync=off)"
trap 'docker stop --time 1 "$container" >/dev/null 2>&1 || true' EXIT

# The server restarts once while it sets itself up and listens on TCP only after that.
ready=0
for _ in $(seq 1 120); do
  if docker exec "$container" pg_isready -q -h 127.0.0.1 -U fdai -d fdai_validation; then
    ready=1
    break
  fi
  sleep 0.5
done
if [ "$ready" -ne 1 ]; then
  echo "with-local-test-database: PostgreSQL did not start within 60 seconds." >&2
  docker logs --tail 20 "$container" >&2 || true
  exit 1
fi

address="$(docker port "$container" 5432/tcp | head -n 1)"
export FDAI_VALIDATION_DATABASE_URL="postgresql://fdai@127.0.0.1:${address##*:}/fdai_validation?sslmode=disable"
"$@"
