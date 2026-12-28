-- Empty Kelp database only. Apply with psql -X -v ON_ERROR_STOP=1.
BEGIN;
SET LOCAL lock_timeout = '3s';
CREATE SCHEMA kelp;
REVOKE ALL ON SCHEMA kelp FROM PUBLIC;
SET LOCAL search_path = kelp, pg_catalog;
CREATE TABLE migration(version integer PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE account (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    username text COLLATE "C" NOT NULL UNIQUE CHECK (username ~ '^[a-z0-9]{3,20}$'),
    password_phc text NOT NULL CHECK (password_phc LIKE '$argon2id$%' AND octet_length(password_phc) <= 512)
);
CREATE TABLE world (
    name text COLLATE "C" PRIMARY KEY CHECK (name ~ '^[A-Z0-9]{1,24}$'),
    revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0),
    snapshot bytea NOT NULL CHECK (octet_length(snapshot) BETWEEN 1 AND 8388608)
);
CREATE TABLE player (
    id bigint PRIMARY KEY REFERENCES account,
    world_name text REFERENCES world,
    x integer NOT NULL DEFAULT 0 CHECK (x >= 0),
    y integer NOT NULL DEFAULT 0 CHECK (y >= 0),
    balance bigint NOT NULL DEFAULT 0 CHECK (balance >= 0)
);
CREATE TABLE inventory (
    owner_id bigint REFERENCES player,
    item_id integer CHECK (item_id BETWEEN 1 AND 65535),
    quantity integer NOT NULL CHECK (quantity BETWEEN 1 AND 1000000),
    PRIMARY KEY (owner_id, item_id)
);
CREATE TABLE transfer (
    request_id uuid PRIMARY KEY,
    sender bigint NOT NULL REFERENCES player,
    recipient bigint NOT NULL REFERENCES player,
    amount bigint NOT NULL CHECK (amount > 0),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    CHECK (sender <> recipient)
);
-- Trusted server verifies actor ownership before invoking. Never grant to clients.
CREATE FUNCTION move_funds(k uuid, src bigint, dst bigint, qty bigint)
RETURNS boolean LANGUAGE plpgsql SET search_path = pg_catalog, kelp AS $$
BEGIN
    PERFORM id FROM player WHERE id IN (src, dst) ORDER BY id FOR UPDATE;
    INSERT INTO transfer(request_id,sender,recipient,amount) VALUES(k,src,dst,qty)
        ON CONFLICT (request_id) DO NOTHING;
    IF NOT FOUND THEN
        IF NOT EXISTS (SELECT FROM transfer WHERE request_id=k AND sender=src
                       AND recipient=dst AND amount=qty) THEN
            RAISE EXCEPTION 'conflicting retry';
        END IF;
        RETURN false;
    END IF;
    UPDATE player SET balance=balance-qty WHERE id=src AND balance>=qty;
    IF NOT FOUND THEN RAISE EXCEPTION 'insufficient balance'; END IF;
    UPDATE player SET balance=balance+qty WHERE id=dst;
    RETURN true;
END $$;
REVOKE ALL ON FUNCTION move_funds(uuid,bigint,bigint,bigint) FROM PUBLIC;
INSERT INTO migration(version) VALUES (1);
COMMIT;
