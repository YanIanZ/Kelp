-- Non-transferable QA allowance. Never credit an existing player on login.
BEGIN;
SET LOCAL lock_timeout = '3s';
ALTER TABLE kelp.player ADD COLUMN store_credits integer NOT NULL DEFAULT 100
    CHECK (store_credits BETWEEN 0 AND 100);
INSERT INTO kelp.migration(version) VALUES (4);
COMMIT;
