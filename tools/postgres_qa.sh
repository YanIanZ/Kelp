#!/bin/bash
# Disposable PostgreSQL cluster, no TCP listener or inherited connection settings.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
tmp=$(mktemp -d /tmp/kelp-pg.XXXXXX)
tmp=$(cd "$tmp" && pwd -P)
unset PGSERVICE PGSERVICEFILE PGHOSTADDR PGOPTIONS PGPASSWORD PGDATABASE PGUSER
export PGHOST="$tmp" PGPORT=5432 PGCONNECT_TIMEOUT=3
cleanup() {
    if [[ -e "$tmp/db/postmaster.pid" ]]; then
        pg_ctl -D "$tmp/db" -m fast -w stop || return
    fi
    rm -rf "$tmp"
}
trap cleanup EXIT
initdb -D "$tmp/db" -A trust --no-locale -E UTF8 > /dev/null
pg_ctl -D "$tmp/db" -l "$tmp/log" -o "-k $tmp -c listen_addresses='' -c unix_socket_permissions=0700" -w start
createdb fresh
psql -Xq -v ON_ERROR_STOP=1 -d fresh -f migrations/001_fresh.sql
psql -Xq -v ON_ERROR_STOP=1 -d fresh <<'SQL'
SET search_path = kelp, pg_catalog;
-- Inert test records, no login allowed.
INSERT INTO account(username,password_phc) VALUES ('testone','$argon2id$disabled'),('testtwo','$argon2id$disabled');
INSERT INTO world(name,snapshot) VALUES ('QA',decode('0102','hex'));
INSERT INTO player(id,world_name,balance) VALUES (1,'QA',100),(2,'QA',0);
INSERT INTO inventory VALUES (1,1,3);
SQL
transfer() {
    psql -XAtq -v ON_ERROR_STOP=1 -d fresh -c "SELECT kelp.move_funds('00000000-0000-0000-0000-00000000000$1',1,2,$2)"
}
transfer 1 40 > "$tmp/a" &
pid=$!
transfer 1 40 > "$tmp/b"
wait "$pid"
[[ $(sort "$tmp/a" "$tmp/b" | tr -d '\n') == ft ]]
if transfer 1 39 2>"$tmp/error"; then exit 1; fi
grep -q 'conflicting retry' "$tmp/error"
if transfer 2 61 2>"$tmp/error"; then exit 1; fi
grep -q 'insufficient balance' "$tmp/error"
pg_dump -Fc --no-owner -d fresh -f "$tmp/backup"
createdb restored
pg_restore -1 --exit-on-error --no-owner -d restored "$tmp/backup"
for db in fresh restored; do
    result=$(psql -XAtq -v ON_ERROR_STOP=1 -d "$db" <<'SQL'
SET search_path=kelp,pg_catalog;
SELECT string_agg(balance::text,',' ORDER BY id), (SELECT count(*) FROM transfer),
       (SELECT quantity FROM inventory), (SELECT encode(snapshot,'hex') FROM world),
       (SELECT count(*) FROM account), (SELECT version FROM migration) FROM player;
SQL
)
    [[ $result == '60,40|1|3|0102|2|1' ]]
done
echo "Fresh migration, concurrent retry, conflict, rollback and restore passed"
