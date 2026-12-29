-- One explicit return point per Kelp player. World contents remain ephemeral.
BEGIN;
SET LOCAL lock_timeout = '3s';
CREATE TABLE kelp.checkpoint (
    player_id bigint PRIMARY KEY REFERENCES kelp.player(id) ON DELETE CASCADE,
    world text COLLATE "C" NOT NULL CHECK (world ~ '^[A-Z0-9]{1,24}$'),
    tile_x integer NOT NULL CHECK (tile_x BETWEEN 0 AND 65535),
    floor_y integer NOT NULL CHECK (floor_y BETWEEN 2 AND 65535)
);
INSERT INTO kelp.migration(version) VALUES (3);
COMMIT;
