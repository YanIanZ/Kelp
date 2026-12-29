#!/bin/bash
# Disposable PostgreSQL cluster, no TCP listener or inherited connection settings.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
cargo build -j 2 --locked --features postgres --bin kelp-server --example postgres_qa
target=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
tmp=$(mktemp -d /tmp/kelp-pg.XXXXXX)
tmp=$(cd "$tmp" && pwd -P)
unset PGSERVICE PGSERVICEFILE PGHOSTADDR PGOPTIONS PGPASSWORD PGDATABASE PGUSER
export PGUSER="$(id -un)" PGHOST="$tmp" PGPORT=5432 PGCONNECT_TIMEOUT=3
cleanup() {
    if [[ -e "$tmp/db/postmaster.pid" ]]; then
        pg_ctl -D "$tmp/db" -m fast -w stop || return
    fi
    rm -rf "$tmp"
}
trap cleanup EXIT
initdb -D "$tmp/db" -A trust --no-locale -E UTF8 > /dev/null
pg_ctl -D "$tmp/db" -l "$tmp/log" -o "-k $tmp -c listen_addresses='' -c unix_socket_permissions=0700" -w start
createdb kelp_qa
psql -Xq -v ON_ERROR_STOP=1 -d kelp_qa -f migrations/001_fresh.sql -f migrations/002_growid.sql -f migrations/003_checkpoint.sql -f migrations/004_store.sql -f migrations/005_dialogs.sql -f migrations/006_supply.sql
KELP_PG_SOCKET="$tmp" python3 -B tools/listener_qa.py
[[ $(psql -XAtq -v ON_ERROR_STOP=1 -d kelp_qa -c "SELECT count(*) FROM kelp.player JOIN kelp.account USING (id)") == 2 ]]
if [[ ${KELP_QA_STORAGE:-} == toolkit ]]; then
    [[ $(psql -XAtq -v ON_ERROR_STOP=1 -d kelp_qa -c "SELECT count(*) FILTER (WHERE namespace='journal'), count(*) FILTER (WHERE namespace='economy' AND k='state') FROM comfort_kv") == '0|1' ]]
    [[ $(psql -XAtq -v ON_ERROR_STOP=1 -d kelp_qa -c "SELECT count(*) FROM kelp.inventory") == 0 ]]
    # Several players with rights, chat and market, on a database of their own.
    dropdb kelp_qa
    createdb kelp_qa
    psql -Xq -v ON_ERROR_STOP=1 -d kelp_qa -f migrations/001_fresh.sql -f migrations/002_growid.sql -f migrations/003_checkpoint.sql -f migrations/004_store.sql -f migrations/005_dialogs.sql -f migrations/006_supply.sql
    KELP_PG_SOCKET="$tmp" python3 -B tools/world_qa.py
else
    [[ $(psql -XAtq -v ON_ERROR_STOP=1 -d kelp_qa -c "SELECT string_agg(item_id::text, ',' ORDER BY item_id) FROM kelp.inventory WHERE quantity=1") == '18,32' ]]
    [[ $(psql -XAtq -v ON_ERROR_STOP=1 -d kelp_qa -c "SELECT p.store_credits,i.quantity FROM kelp.player p JOIN kelp.inventory i ON i.owner_id=p.id WHERE i.item_id=10") == '85|5' ]]
fi
createdb fresh
psql -Xq -v ON_ERROR_STOP=1 -d fresh -f migrations/001_fresh.sql -f migrations/002_growid.sql -f migrations/003_checkpoint.sql -f migrations/004_store.sql -f migrations/005_dialogs.sql -f migrations/006_supply.sql
psql -Xq -v ON_ERROR_STOP=1 -d fresh <<'SQL'
SET search_path = kelp, pg_catalog;
-- Inert test records, no login allowed.
INSERT INTO account(username,password_phc) VALUES ('testone','$argon2id$disabled'),('testtwo','$argon2id$disabled');
INSERT INTO world(name,snapshot) VALUES ('QA',decode('0102','hex'));
INSERT INTO player(id,world_name) VALUES (1,'QA'),(2,'QA');
INSERT INTO checkpoint VALUES (1,'QA',12,24);
INSERT INTO inventory VALUES (1,1,3);
SQL
"$target/debug/examples/postgres_qa" fresh
pg_dump -Fc --no-owner -d fresh -f "$tmp/backup"
createdb restored
pg_restore -1 --exit-on-error --no-owner -d restored "$tmp/backup"
"$target/debug/examples/postgres_qa" restored
for db in fresh restored; do
    result=$(psql -XAtq -v ON_ERROR_STOP=1 -d "$db" <<'SQL'
SET search_path=kelp,pg_catalog;
SELECT count(*),
       (SELECT quantity FROM inventory), (SELECT encode(snapshot,'hex') FROM world),
       (SELECT count(*) FROM account), (SELECT max(version) FROM migration), (SELECT world || '-' || tile_x || '-' || floor_y FROM checkpoint WHERE player_id=1) FROM player;
SQL
)
    [[ $result == '2|3|0102|2|6|QA-12-24' ]]
done
echo "Fresh migration, concurrent retry, conflict, rollback and restore passed"
