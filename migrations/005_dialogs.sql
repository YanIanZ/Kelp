BEGIN;
SET LOCAL lock_timeout = '3s';
ALTER TABLE kelp.player ADD COLUMN dialog_style text CHECK (octet_length(dialog_style) BETWEEN 1 AND 512);
INSERT INTO kelp.migration(version) VALUES (5);
COMMIT;
