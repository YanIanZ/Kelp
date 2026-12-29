#!/bin/bash
set -euo pipefail
# A private on-disk cluster is required to exercise WAL recovery.
# No external connection settings or production accounts are used.
umask 077
cd "$(dirname "$0")/.."
migration="$PWD/migrations/001_fresh.sql"
unset PGSERVICE PGSERVICEFILE PGHOSTADDR PGOPTIONS PGPASSWORD PGDATA PGPORT PGAPPNAME

dir=$(mktemp -d "${TMPDIR:-/tmp}/kelp-recovery.XXXXXX")
dir=$(cd "$dir" && pwd -P)
PGUSER=$(id -un)
export PGUSER PGHOST="$dir" PGDATABASE=postgres PGCONNECT_TIMEOUT=3
stop() {
    if [[ -f "$dir/db/postmaster.pid" ]]; then pg_ctl -D "$dir/db" -m fast -w stop || return; fi
    rm -rf "$dir"
}
trap stop EXIT
start() {
    pg_ctl -D "$dir/db" -l "$dir/db.log" -o "-k $dir -c listen_addresses='' -c unix_socket_permissions=0700 -c jit=off" -w start
}
initdb -D "$dir/db" -A trust --no-locale -E UTF8 >/dev/null
start
psql -Xq -v ON_ERROR_STOP=1 -f "$migration" -f migrations/002_growid.sql -f migrations/003_checkpoint.sql -f migrations/004_store.sql -f migrations/005_dialogs.sql -f migrations/006_supply.sql
psql -Xq -v ON_ERROR_STOP=1 <<'SQL'
INSERT INTO kelp.account(username,password_phc) SELECT 'qa'||i,'$argon2id$disabled' FROM generate_series(1,100) i;
INSERT INTO kelp.world(name,snapshot) VALUES ('REEF',decode('abcdef','hex'));
INSERT INTO kelp.player(id,world_name) SELECT id,'REEF' FROM kelp.account;
INSERT INTO kelp.inventory SELECT id,30001,1 FROM kelp.player;
SQL
cat > "$dir/work.sql" <<'SQL'
\set who random(1,100)
BEGIN;
UPDATE kelp.player SET x=x+1 WHERE id=:who;
UPDATE kelp.inventory SET quantity=quantity+1 WHERE owner_id=:who AND item_id=30001;
COMMIT;
SQL
cd "$dir"
pgbench -n -M prepared -c 4 -j 2 -t 500 -l -f work.sql postgres
awk '{print $3}' pgbench_log.* | sort -n | awk 'NR==1000 || NR==1900 || NR==1980 {print "rank=" NR, "latency_us=" $1} END {if(NR!=2000)exit 1}'
PGAPPNAME=kelp_uncommitted psql -Xq -v ON_ERROR_STOP=1 -c 'BEGIN; UPDATE kelp.inventory SET quantity=98765; SELECT pg_sleep(15); ROLLBACK' >/dev/null 2>&1 &
pending=$!
for _ in $(seq 1 25); do
    ready=$(psql -XAtq -c "SELECT count(*) FROM pg_stat_activity WHERE application_name='kelp_uncommitted' AND wait_event='PgSleep'")
    if [[ $ready == 1 ]]; then break; fi
    sleep .1
done
[[ $ready == 1 ]]
pg_ctl -D "$dir/db" -m immediate -w stop
if wait "$pending"; then exit 1; fi
start
value=$(psql -XAtq -v ON_ERROR_STOP=1 -c "SELECT count(*),sum(x),sum(quantity),bool_and(x+1=quantity),min(encode(snapshot,'hex')) FROM kelp.player p JOIN kelp.inventory i ON p.id=i.owner_id JOIN kelp.world w ON w.name=p.world_name")
[[ $value == '100|2000|2100|t|abcdef' ]]
echo "Crash recovery passed for all rows, rolled back interrupted writes"
