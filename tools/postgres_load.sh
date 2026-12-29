#!/bin/bash
# Storage load measurement on a disposable PostgreSQL cluster without a TCP listener.
# Arguments: wal_sync_method values to compare, one cluster each. On macOS only
# fsync_writethrough reaches the disk itself, as Kelp's own log does.
# KELP_LOAD_TEST selects the measurement, for example storage_mixed.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
if [[ $# == 0 ]]; then
    case $(uname) in Darwin) set -- fsync_writethrough ;; *) set -- fdatasync ;; esac
fi
cargo test -j 6 --release --locked --features postgres --lib --no-run
unset PGSERVICE PGSERVICEFILE PGHOSTADDR PGOPTIONS PGPASSWORD PGDATABASE PGUSER
tmp=$(mktemp -d /tmp/kelp-pgload.XXXXXX)
tmp=$(cd "$tmp" && pwd -P)
PGUSER=$(id -un)
export PGUSER PGHOST="$tmp" PGPORT=5432 PGCONNECT_TIMEOUT=3
cleanup() {
    if [[ -e "$tmp/db/postmaster.pid" ]]; then
        pg_ctl -D "$tmp/db" -m fast -w stop > /dev/null || return
    fi
    rm -rf "$tmp"
}
trap cleanup EXIT
for method in "$@"; do
    initdb -D "$tmp/db" -A trust --no-locale -E UTF8 > /dev/null
    pg_ctl -D "$tmp/db" -l "$tmp/log" -o "-k $tmp -c listen_addresses='' -c unix_socket_permissions=0700 -c wal_sync_method=$method" -w start > /dev/null
    for run in 0 1 2 3 4 5 6; do createdb "load_$run"; done
    echo "== PostgreSQL, $(psql -XAtq -d load_0 -c 'SHOW server_version'), wal_sync_method=$(psql -XAtq -d load_0 -c 'SHOW wal_sync_method')"
    KELP_LOAD_PG="$tmp" cargo test -q --release --locked --features postgres --lib "${KELP_LOAD_TEST:-storage_load}" -- --ignored --nocapture
    pg_ctl -D "$tmp/db" -m fast -w stop > /dev/null
    rm -rf "$tmp/db"
done
