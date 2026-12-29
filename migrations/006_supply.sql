BEGIN;
SET LOCAL lock_timeout = '3s';
ALTER TABLE kelp.player ADD COLUMN supply_history bytea NOT NULL DEFAULT decode(repeat('00',24),'hex')
    CHECK (octet_length(supply_history)=24);
INSERT INTO kelp.migration(version) VALUES (6);
COMMIT;
