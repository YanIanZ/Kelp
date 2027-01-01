// Two independent clients exchange only server-issued identities over ENet.
struct Observation {
    unsigned local, other;
    int moved;
    float x, y;
};

static void observe_frame(struct Observation *o, ENetPeer *peer, const unsigned char *bytes,
                          size_t size, int entrant) {
    CHECK(size >= 60 && bytes[0] == 4);
    if (bytes[4] == 0) {
        uint32_t id;
        CHECK(size == 61);
        memcpy(&id, bytes + 8, sizeof id);
        /* Only others hear of a movement, with the state its client sent. */
        CHECK(!entrant && o->other && id == o->other);
        CHECK(!memcmp(bytes + 28, &o->x, sizeof o->x) && bytes[16] == 0x20);
        o->moved = 1;
        return;
    }
    CHECK(bytes[4] == 1 && size > 76 && size < 512);
    char payload[512];
    memcpy(payload, bytes, size);
    payload[size] = 0;
    const char *fields = payload + 80; // OnSpawn variant second string
    if (!memcmp(bytes + 67, "OnSpawn", 7)) {
        const char *net = strstr(fields, "netID|");
        const char *pos = strstr(fields, "posXY|");
        unsigned id = 0;
        CHECK(net && pos && sscanf(net, "netID|%u", &id) == 1 && id);
        if (!o->local) {
            CHECK(strstr(fields, "type|local"));
            CHECK(sscanf(pos, "posXY|%f|%f", &o->x, &o->y) == 2);
            o->local = id;
            puts("local");
            fflush(stdout);
            return;
        }
        CHECK(!o->other && id != o->local && !strstr(fields, "type|local"));
        o->other = id;
        float rx, ry;
        CHECK(sscanf(pos, "posXY|%f|%f", &rx, &ry) == 2);
        CHECK(rx != o->x || ry != o->y);
        if (!entrant) { o->x = rx; o->y = ry; }
        o->x += 8.0f;
        if (entrant) {
            unsigned char movement[61] = {4};
            memset(movement + 8, 0x55, 4);
            memcpy(movement + 28, &o->x, 4);
            memcpy(movement + 32, &o->y, 4);
            movement[16] = 0x20;
            send_frame(peer, movement, sizeof movement);
            enet_peer_disconnect_later(peer, 0);
            o->moved = 2;
        }
        return;
    }
    CHECK(!entrant && o->moved && !memcmp(bytes + 67, "OnRemove", 8));
    unsigned id = 0;
    CHECK(size > 81 && sscanf(payload + 81, "netID|%u", &id) == 1 && id == o->other);
    enet_peer_disconnect(peer, 0);
}
