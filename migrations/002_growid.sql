-- Preserve registered spelling. Existing Kelp accounts retain their stored names.
BEGIN;
SET LOCAL lock_timeout = '3s';
ALTER TABLE kelp.account ADD COLUMN display_name text COLLATE "C"
    CHECK (display_name ~ '^[A-Za-z0-9]{3,20}$' AND lower(display_name) = username);
INSERT INTO kelp.migration(version) VALUES (2);
COMMIT;
