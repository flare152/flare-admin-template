#!/usr/bin/env bash
# A fresh local RustFS container and versioned bucket for the storage contract.
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
container_tool=${CONTAINER_TOOL:-docker}
image='docker.io/rustfs/rustfs@sha256:b7014e0ce2bc703c1316b3ef760e29dfae61fe4a50d1a66fa89638e0f8ea211f'
container_name="flare-admin-rustfs-$(openssl rand -hex 8)"
access_key=$(openssl rand -hex 10)
secret_key=$(openssl rand -hex 24)

"$container_tool" run --rm --detach --name "$container_name" \
    --publish '127.0.0.1::9000' --volume /data \
    --env "RUSTFS_ACCESS_KEY=$access_key" --env "RUSTFS_SECRET_KEY=$secret_key" \
    --env RUSTFS_CONSOLE_ENABLE=false --env RUSTFS_HEALTH_ENDPOINT_ENABLE=true \
    "$image" >/dev/null
postgres_dir=
cleanup() {
    if [[ -n "$postgres_dir" ]]; then
        "$pg_bin/pg_ctl" -D "$postgres_dir/data" -m immediate stop >/dev/null 2>&1 || true
        rm -rf -- "$postgres_dir"
    fi
    "$container_tool" stop "$container_name" >/dev/null 2>&1 || true
}
trap cleanup EXIT

address=$("$container_tool" port "$container_name" 9000/tcp)
endpoint="http://$address"
for attempt in {1..30}; do
    if curl --max-time 2 --fail --silent "$endpoint/health/ready" >/dev/null; then
        break
    fi
    if [[ "$attempt" == 30 ]]; then
        echo "RustFS did not become ready" >&2
        exit 1
    fi
    sleep 1
done

export FLARE_TEST_RUSTFS_ENDPOINT="$endpoint"
export FLARE_TEST_RUSTFS_BUCKET=flare-admin-storage-test
export FLARE_TEST_RUSTFS_ACCESS_KEY="$access_key"
export FLARE_TEST_RUSTFS_SECRET_KEY="$secret_key"
FLARE_TEST_RUSTFS_CREATE_BUCKET=1 cargo test --locked -p flare-admin-storage-s3 --test rustfs -- --ignored

pg_bin=${PG_BIN:-}
if [[ -z "$pg_bin" ]]; then
    if [[ -x /opt/homebrew/opt/postgresql@18/bin/initdb ]]; then
        pg_bin=/opt/homebrew/opt/postgresql@18/bin
    else
        pg_bin=$(dirname -- "$(command -v initdb)")
    fi
fi
postgres_dir=$(mktemp -d "${TMPDIR:-/tmp}/flare-admin-files-pg.XXXXXX")
export LC_ALL=C
"$pg_bin/initdb" -D "$postgres_dir/data" -U postgres -A trust -E UTF8 --no-sync >/dev/null
"$pg_bin/pg_ctl" -D "$postgres_dir/data" -l "$postgres_dir/postgres.log" \
    -o "-c listen_addresses= -c unix_socket_directories='$postgres_dir' -c fsync=off" -w start >/dev/null
FLARE_TEST_FILES_PG_SOCKET="$postgres_dir" \
    cargo test --locked -p flare-admin --features files-s3 --test files_s3_pg -- --ignored
