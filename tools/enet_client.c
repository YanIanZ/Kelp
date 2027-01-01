// Independent loopback client for the trusted ENet fork. Ticket arrives on stdin.
#include <enet/enet.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "client check failed at line %d\n", __LINE__); exit(1); } } while (0)

static int contains_text(const unsigned char *data, size_t len, const char *text) {
    size_t n = strlen(text);
    for (size_t i = 0; i + n <= len; ++i)
        if (!memcmp(data + i, text, n)) return 1;
    return 0;
}

static void send_frame(ENetPeer *peer, const unsigned char *bytes, size_t n) {
    ENetPacket *p = enet_packet_create(bytes, n, ENET_PACKET_FLAG_RELIABLE);
    CHECK(p && enet_peer_send(peer, 0, p) == 0);
}

#include "observe.h"

// Drop one datagram after a remote spawn, before ENet can acknowledge it.
static int dropped_after_spawn;
static int ENET_CALLBACK drop_next(ENetHost *host, ENetEvent *event) {
    (void)event;
    host->intercept = NULL;
    dropped_after_spawn = 1;
    return 1;
}

int main(int argc, char **argv) {
    alarm(5);
    const int deny = argc == 3 && strcmp(argv[2], "deny") == 0;
    const int logout = argc == 3 && !strcmp(argv[2], "logout");
    const int sustained = argc == 3 && !strcmp(argv[2], "sustained");
    const int paired = sustained || (argc == 3 && !strcmp(argv[2], "paired"));
    unsigned replies = 0;
    // A load run holds its session longer than a unit test does.
    unsigned most = 30;
    if (sustained) {
        const char *wanted = getenv("KELP_QA_REPLIES");
        if (wanted && atoi(wanted) > 0) most = (unsigned)atoi(wanted);
        alarm(5 + most / 5);
    }
    const int entrant = argc == 3 && !strcmp(argv[2], "entrant");
    const int observing = entrant || (argc == 3 && !strcmp(argv[2], "observer"));
    const int loss = observing && !entrant && getenv("ENET_QA_DROP_AFTER_SPAWN");
    struct Observation observation = {0};
    const int world = observing || (argc == 3 && strcmp(argv[2], "world") == 0);
    const int catalog = world || (argc == 3 && strcmp(argv[2], "catalog") == 0);
    const int native_logon = catalog || (argc == 3 && strcmp(argv[2], "logon") == 0);
    if (catalog) alarm(20);
    CHECK(argc == 2 || deny || paired || logout || native_logon);
    char *end;
    long port = strtol(argv[1], &end, 10);
    CHECK(!*end && port > 0 && port <= 65535);

    unsigned char prefix[] = "\002\0\0\0protocol|228\nltoken|";
    const char *protocol = getenv("KELP_QA_PROTOCOL");
    if (protocol && strcmp(protocol, "228")) {
        CHECK(strcmp(protocol, "230") == 0);
        memcpy(prefix + 13, "230", 3);
    }
    unsigned char login[sizeof prefix + 128] = {0};
    size_t off = sizeof prefix - 1;
    memcpy(login, prefix, off);
    size_t n;
    if (paired) {
        int length = getchar();
        CHECK(length > 0 && length <= 128);
        n = (size_t)length;
        CHECK(fread(login + off, 1, n, stdin) == n);
    } else {
        n = fread(login + off, 1, 129, stdin);
        CHECK(feof(stdin) && !ferror(stdin) && n && n <= 128);
    }
    for (size_t i = off; i < off + n; ++i)
        CHECK(login[i] >= 33 && login[i] <= 126);

    CHECK(enet_initialize() == 0);
    ENetAddress local = {0};
    CHECK(enet_address_set_host(&local, "127.0.0.1") == 0);
    ENetHost *host = enet_host_create(&local, 1, 1, 0, 0);
    CHECK(host);
    host->usingNewPacket = 1;
    host->checksum = enet_crc32;
    CHECK(enet_host_compress_with_range_coder(host) == 0);
    ENetAddress remote = local;
    remote.port = (enet_uint16)port;
    ENetPeer *peer = enet_host_connect(host, &remote, 1, 0);
    CHECK(peer);

    int redirect = native_logon && getenv("KELP_QA_HANDOFF") && !strcmp(getenv("KELP_QA_HANDOFF"), "1");
    unsigned char buy[96] = {2};
    static const unsigned char save[] = "\002\0\0\0action|input\n|text|/checkpoint";
    char verified[21] = {0};
    enum { CATEGORIES, BUSY, INVALID_NAME, REDIRECT, CONNECTING, HELLO, SPAWN, MOVED, MENU, CATALOG, WORLD_MENU, IDENTITY, MENU_IDENTITY, MAP, INVENTORY, AVATAR, NATIVE_MOVEMENT, INSPECT, TILE, BAG, WALLET, SHOP, HISTORY_PANEL, GRANT, DEBIT, RECEIPT, REPLAY, EDITOR, PREVIEW, SAVED, PANEL, CHECKPOINT, RESPAWN, CLOSING } step = CONNECTING;
    unsigned char move[61] = {4};
    move[8] = 0x78; move[9] = 0x56; move[10] = 0x34; move[11] = 0x12;
    // Little-endian IEEE 754 pixel coordinates (144, 160).
    move[30] = 0x10; move[31] = 0x43; move[34] = 0x20; move[35] = 0x43;
    unsigned char owner[4] = {0};
    uint32_t world_height = 0, spawn_x = 0, spawn_y = 0;
    int tab = 0;
    int returned = 0, filtered = 0, welcomed = 0, looks = 0, touched = 0;
    const int create_world = world && !observing && getenv("KELP_QA_CREATE_WORLD");
    int persisted = create_world && getenv("KELP_QA_RESTORE");
    for (;;) {
        ENetEvent e;
        int rc = enet_host_service(host, &e, 10);
        CHECK(rc >= 0);
        if (!rc) continue;
        CHECK(e.peer == peer);
        if (e.type == ENET_EVENT_TYPE_CONNECT) {
            CHECK(step == CONNECTING);
            step = HELLO;
            continue;
        }
        if (e.type == ENET_EVENT_TYPE_DISCONNECT) {
            CHECK(!loss || dropped_after_spawn);
            CHECK(observing ? observation.moved == 2 : (deny ? step == SPAWN : step == CLOSING));
            break;
        }
        CHECK(e.type == ENET_EVENT_TYPE_RECEIVE && e.channelID == 0);
        const unsigned char *b = e.packet->data;
        size_t len = e.packet->dataLength;
        const int look = world && len >= 61 && b[0] == 4 &&
            (b[4] == 20 || (len > 80 && !memcmp(b + 67, "OnSetClothing", 13)));
        /* What stock clients need, and this one has no use for. */
        const int menu = step == IDENTITY || step == MENU_IDENTITY || step == MENU || step == WORLD_MENU;
        const int variant = len > 80 && b[0] == 4 && b[4] == 1;
        if ((variant && (!memcmp(b + 67, "OnSetFeatureEnableFlags", 23) || !memcmp(b + 67, "OnFlagMay2019", 13) ||
                         !memcmp(b + 67, "OnCountryState", 14) || !memcmp(b + 67, "OnSetRoleSkinsAndIcons", 22) ||
                         !memcmp(b + 67, "SetHasAccountSecured", 20) || !memcmp(b + 67, "OnSetPearl", 10) ||
                         !memcmp(b + 67, "OnSetVouchers", 13) || !memcmp(b + 67, "OnSendSeedDiaryData", 19) || (menu && !memcmp(b + 67, "OnSetBux", 8)))) ||
            (menu && len > 60 && b[0] == 4 && b[4] == 9)) {
        } else if (world && variant && ((!memcmp(b + 67, "OnConsoleMessage", 16) &&
                       (contains_text(b, len, "World `w") || contains_text(b, len, "First Furrow:"))) ||
                   (!memcmp(b + 67, "OnTextOverlay", 13) && contains_text(b, len, "First Furrow:")) ||
                   (!memcmp(b + 67, "OnPlayPositioned", 16) && contains_text(b, len, "audio/door_")) ||
                   contains_text(b, len, "`5others here>``"))) {
            /* The greeting may come at any step. Older servers have none. */
            if (contains_text(b, len, "World `w"))
                CHECK(contains_text(b, len, entrant ? "`w1`` other people here, `w2`` online" : "`w0`` other people here") ||
                      contains_text(b, len, entrant ? "`w1`` other person is here, `w2`` online" : "Nobody else is here"));
        } else if (variant && contains_text(b, len, "Where would you like to go?")) {
        } else if (look) {
            uint32_t id;
            memcpy(&id, b + 8, 4);
            CHECK(id && id != UINT32_MAX && (step == NATIVE_MOVEMENT || step == AVATAR || step == CLOSING));
            if (b[4] == 20) CHECK(len == 61 && b[6] == 128 && b[7] == 128);
            ++looks;
        } else if (step == BAG && !getenv("KELP_QA_RESTORE") && len >= 60 && b[0] == 4 && b[4] == 14) {
            /* The dug block lies on the ground. Older servers put it into the bag. */
            int32_t what;
            memcpy(&what, b + 8, 4);
            if (what == -1) {
                CHECK(!touched && b[24] == 2);
                unsigned char touch[61] = {4,0,0,0,11};
                touch[24] = 1;
                send_frame(peer, touch, sizeof touch);
                touched = 1;
            } else {
                CHECK(touched && what > 0 && b[24] == 1);
            }
        } else if (step == BAG && !getenv("KELP_QA_RESTORE") && len >= 79 && b[4] == 9 && b[75] != 2) {
            /* The bag before the block was picked up. */
        } else if (touched && contains_text(b, len, "Collected 1 Dirt.")) {
        } else if (step != CHECKPOINT && step != INSPECT && step != SAVED && step != NATIVE_MOVEMENT && len >= 83 && !memcmp(b+67, "OnConsoleMessage", 16)) {
            CHECK(!welcomed && contains_text(b, len, "Use the EXIT door"));
            welcomed = 1;
        } else if (step == TILE && len == 60 && b[0] == 4 && b[4] == 3) {
            /* Clients animate this one. The state of the tile follows. Older servers send only that. */
            CHECK(b[24] == (getenv("KELP_QA_RESTORE") ? 2 : 18) && b[48] == spawn_x/32+2);
        } else if (step == HELLO) {
            CHECK((len == 4 || len == 5) && !memcmp(b, "\001\0\0\0", len));
            send_frame(peer, login, off + n + 1);
            memset(login, 0, sizeof login);
            step = redirect ? IDENTITY : SPAWN;
        } else if (step == REDIRECT) {
            // Port, two unused numbers, then the address with a token of 32 digits.
            static const char prefix_text[] = "127.0.0.1|0|H1.";
            const size_t text = 105, digits = 32, size = sizeof prefix_text - 1 + digits;
            CHECK(len == text + size + 12 + strlen(verified));
            CHECK(b[0] == 4 && b[4] == 1 && b[60] == 7);
            CHECK(!memcmp(b + 67, "OnSendToServer", 14));
            uint32_t to;
            CHECK(b[81] == 1 && b[82] == 9);
            memcpy(&to, b + 83, 4);
            CHECK(to == port);
            CHECK(!memcmp(b+87, "\002\011\0\0\0\0\003\011\0\0\0\0", 12));
            CHECK(b[99] == 4 && b[100] == 2 && b[101] == size && !memcmp(b+102, "\0\0\0", 3));
            CHECK(!memcmp(b + text, prefix_text, sizeof prefix_text - 1));
            const unsigned char *token = b + text + sizeof prefix_text - 1;
            for (size_t j = 0; j < digits; ++j)
                CHECK((token[j] >= '0' && token[j] <= '9') || (token[j] >= 'a' && token[j] <= 'f'));
            CHECK(!memcmp(b + text + size, "\005\011\001\0\0\0\006\002", 8));
            CHECK(b[text+size+8] == strlen(verified) && !memcmp(b+text+size+9, "\0\0\0", 3));
            CHECK(!memcmp(b+text+size+12, verified, strlen(verified)));
            memcpy(login, prefix, 17);
            off = 17;
            int written = snprintf((char *)login+off, sizeof login-off, "UUIDToken|H1.%.32s", (const char *)token);
            CHECK(written > 0 && (size_t)written < sizeof login-off);
            n = (size_t)written;
            enet_peer_disconnect_now(peer, 0);
            peer = enet_host_connect(host, &remote, 1, 0);
            CHECK(peer);
            redirect = 0;
            step = CONNECTING;
        } else if (step == CATEGORIES) {
            /* Older servers call them otherwise. */
            CHECK(contains_text(b, len, "add_button|Top Worlds|w2_|") || contains_text(b, len, "add_button|Popular Now|w2_|"));
            CHECK(contains_text(b, len, "add_button|Your Worlds|w3_|") || contains_text(b, len, "add_button|My Worlds|w3_|"));
            static const unsigned char popular[] = "\002\0\0\0action|world_button\nbuttonClicked|w2_";
            send_frame(peer, popular, sizeof popular);
            step = BUSY;
        } else if (step == BUSY) {
            CHECK(contains_text(b, len, "OnRequestWorldSelectMenu"));
            CHECK(contains_text(b, len, "add_filter|"));
            static const unsigned char invalid[] = "\002\0\0\0action|join_request\nname|BAD_NAME!";
            send_frame(peer, invalid, sizeof invalid);
            step = INVALID_NAME;
        } else if (step == INVALID_NAME) {
            CHECK(contains_text(b, len, "OnFailedToEnterWorld"));
            static const unsigned char home[] = "\002\0\0\0action|world_button\nbuttonClicked|w1_";
            send_frame(peer, home, sizeof home);
            step = WORLD_MENU;
        } else if (step == MENU || step == WORLD_MENU) {
            static const char callback[] = "OnRequestWorldSelectMenu";
            CHECK(len >= 67 + sizeof callback - 1 && b[0] == 4 && b[4] == 1);
            CHECK(!memcmp(b + 67, callback, sizeof callback - 1));
            CHECK(contains_text(b, len, "add_filter|"));
            if (step == WORLD_MENU && !observing && !filtered) {
                static const unsigned char filter[] = "\002\0\0\0action|world_button\nbuttonClicked|_catselect_";
                send_frame(peer, filter, sizeof filter);
                filtered = 1;
                step = CATEGORIES;
            } else if (step == WORLD_MENU) {
                static const unsigned char join[] = "\002\0\0\0action|join_request\nname|KELP";
                static const unsigned char start[] = "\002\0\0\0action|join_request\nname|START";
                static const unsigned char reef[] = "\002\0\0\0action|join_request\nname|REEF";
                static const unsigned char create[] = "\002\0\0\0action|join_request\nname|Qa42";
                if (returned) {
                    if (create_world) {
                        CHECK(contains_text(b, len, "add_heading|My Worlds:"));
                        CHECK(contains_text(b, len, "add_floater|QA42|0|0.45|1185555199"));
                    }
                    send_frame(peer, reef, sizeof reef);
                }
                else if (create_world) send_frame(peer, create, sizeof create);
                else if (entrant) send_frame(peer, start, sizeof start);
                else send_frame(peer, join, sizeof join);
                step = INVENTORY;
            } else if (catalog) {
                static const unsigned char refresh[] = "\002\0\0\0action|refresh_item_data";
                send_frame(peer, refresh, sizeof refresh);
                step = CATALOG;
            } else {
                enet_peer_disconnect(peer, 0);
                step = CLOSING;
            }
        } else if (step == CATALOG) {
            const char *path = getenv("KELP_QA_ITEMS");
            CHECK(path && len > 60 && b[0] == 4 && b[4] == 16 && b[16] == 8);
            uint32_t size = (uint32_t)b[56] | (uint32_t)b[57] << 8 |
                            (uint32_t)b[58] << 16 | (uint32_t)b[59] << 24;
            CHECK(size == len - 60);
            FILE *expected = fopen(path, "rb");
            CHECK(expected);
            unsigned char chunk[4096];
            for (size_t offset = 60; offset < len;) {
                size_t count = len - offset < sizeof chunk ? len - offset : sizeof chunk;
                CHECK(fread(chunk, 1, count, expected) == count);
                CHECK(!memcmp(chunk, b + offset, count));
                offset += count;
            }
            CHECK(fgetc(expected) == EOF && !ferror(expected));
            CHECK(fclose(expected) == 0);
            if (world) {
                static const unsigned char enter[] = "\002\0\0\0action|enter_game";
                // Some clients say nothing more after the item file. The menu still has to come.
                if (!getenv("KELP_QA_SILENT")) send_frame(peer, enter, sizeof enter);
                step = WORLD_MENU;
            } else {
                enet_peer_disconnect(peer, 0);
                step = CLOSING;
            }
        } else if (step == MAP) {
            welcomed = looks = 0;
            CHECK(len > 79 && b[0] == 4 && b[4] == 4 && b[16] == 8 && b[60] == 21);
            CHECK(!memcmp(b + 68, returned ? "REEF" : (create_world ? "QA42" : "KELP"), 4));
            world_height = (uint32_t)b[76] | (uint32_t)b[77] << 8 |
                           (uint32_t)b[78] << 16 | (uint32_t)b[79] << 24;
            CHECK(world_height >= 4 && world_height < 10000);
            uint32_t width;
            memcpy(&width, b+72, 4);
            CHECK(width >= 16 && width <= 65536 && world_height <= 65536/width);
            CHECK(len == 89 + 8 * width * world_height + 8 + 32);
            unsigned soil = 0, stone = 0, lava = 0;
            uint32_t top = world_height, door_row = 0;
            uint16_t dug = 0xffff;
            for (uint32_t i=0; i<width*world_height; ++i) {
                const unsigned char *cell = b+89+8*i+(door_row ? 8 : 0);
                if (cell[0] == 6) {
                    CHECK(!door_row && i % width == width/2 && i/width > 0);
                    CHECK(!memcmp(cell+4, "\0\0\1\0\1\4\0EXIT\0", 12));
                    door_row = i / width;
                    continue;
                }
                CHECK(cell[6] == 0);
                if (i / width >= world_height-2) CHECK(cell[0] == 8);
                if (cell[0] == 2) ++soil;
                if (cell[0] == 10) ++stone;
                if (cell[0] == 4) ++lava;
                if (i % width == width/2+2 && i/width == top) dug = cell[0];
                if (i % width == width/2 && cell[0] && top == world_height) { CHECK(cell[0] == 8); top = i/width; }
            }
            CHECK(door_row + 1 == top && soil && stone && lava && top >= 2 && top < world_height-2);
            /* The block dug before the restart must still be missing. */
            if (persisted) CHECK(dug == 0);
            spawn_x = (width/2)*32;
            spawn_y = top*32-30;
            step = AVATAR;
        } else if (step == INVENTORY) {
            CHECK(len >= 78 && b[0] == 4 && b[4] == 9 && b[60] == 1);
            uint32_t capacity;
            memcpy(&capacity, b+61, 4);
            CHECK(capacity >= 2 && capacity <= 512 && len == 70+4*capacity);
            CHECK(!memcmp(b+67, "\022\0\1\0\040\0\1\0", 8));
            int carried = create_world && (returned || getenv("KELP_QA_RESTORE"));
            if (carried) CHECK(len >= 83 && !memcmp(b+75, "\2\0\1\0\12\0\5\0", 8));
            for (size_t i = carried ? 83 : 75; i < len; ++i) CHECK(b[i] == 0);
            step = MAP;
        } else if (step == AVATAR && observing) {
            unsigned previous = observation.other;
            observe_frame(&observation, peer, b, len, entrant);
            if (loss && !previous && observation.other) host->intercept = drop_next;
            if (observation.moved && peer->state == ENET_PEER_STATE_DISCONNECTING)
                observation.moved = 2;
        } else if (step == AVATAR) {
            CHECK(len > 74 && b[0] == 4 && b[4] == 1 && !memcmp(b + 67, "OnSpawn", 7));
            if (returned) {
                enet_peer_disconnect(peer, 0);
                step = CLOSING;
            } else {
                if (create_world && getenv("KELP_QA_RESTORE")) spawn_x += 32;
                char expected[64];
                snprintf(expected, sizeof expected, "posXY|%u|%u\n", spawn_x, spawn_y);
                CHECK(contains_text(b, len, expected));
                /* A persisted world has a hole where the longer step would end. */
                float x = spawn_x + (create_world && !persisted ? 24.f : 8.f), y = spawn_y;
                memcpy(move + 28, &x, sizeof x);
                memcpy(move + 32, &y, sizeof y);
                const char *net = strstr((const char *)b + 80, "netID|");
                unsigned id = 0;
                CHECK(net && sscanf(net, "netID|%u", &id) == 1 && id);
                memcpy(move + 8, &id, 4);
                step = NATIVE_MOVEMENT;
            }
        } else if (step == NATIVE_MOVEMENT) {
            /* Skin and abilities, then the greeting. Movement has no echo. */
            CHECK(looks == 2 && contains_text(b, len, "Use the EXIT door"));
            send_frame(peer, move, sizeof move);
            if (create_world) {
                unsigned char inspect[61] = {4,0,0,0,3};
                inspect[24] = 32;
                inspect[48] = spawn_x/32+2;
                inspect[52] = (spawn_y+30)/32;
                send_frame(peer, inspect, sizeof inspect);
                step = INSPECT;
            } else {
                static const unsigned char res[] = "\002\0\0\0action|respawn";
                send_frame(peer, res, sizeof res);
                step = RESPAWN;
            }
        } else if (step == INSPECT) {
            CHECK(contains_text(b,len,"Dirt (") && contains_text(b,len,"OnDialogRequest"));
            if (getenv("KELP_QA_RESTORE")) CHECK(contains_text(b,len,"set_bg_color|16,32,48,255|"));
            unsigned char edit[61] = {4,0,0,0,3};
            int restore = getenv("KELP_QA_RESTORE") != NULL;
            edit[24] = restore ? 2 : 18;
            edit[48] = spawn_x/32+2;
            edit[52] = (spawn_y+30)/32-restore;
            usleep(350000);
            send_frame(peer,edit,sizeof edit);
            step = TILE;
        } else if (step == TILE) {
            CHECK(len == 117 && b[4] == 5 && b[48] == spawn_x/32+2);
            CHECK(b[60] == (getenv("KELP_QA_RESTORE") ? 2 : 0));
            step = BAG;
        } else if (step == BAG) {
            CHECK(len>=79 && b[4]==9);
            CHECK(!memcmp(b+75,getenv("KELP_QA_RESTORE") ? "\0\0\0\0" : "\2\0\1\0",4));
            static const unsigned char open[] = "\002\0\0\0action|store\nlocation|world";
            send_frame(peer,open,sizeof open);
            step = WALLET;
        } else if (step == WALLET || step == DEBIT) {
            CHECK(len >= 85 && !memcmp(b+67,"OnSetBux",8) && b[76]==10);
            int64_t amount;
            memcpy(&amount,b+77,8);
            CHECK(amount == (step==DEBIT || getenv("KELP_QA_RESTORE") ? 85 : 100));
            step = step==DEBIT ? RECEIPT : SHOP;
        } else if (step == SHOP) {
            CHECK(contains_text(b,len,"OnStoreRequest") && contains_text(b,len,"enable_tabs|1|"));
            if (!tab) {
                CHECK(contains_text(b,len,"|Home|") && contains_text(b,len,"|Today: "));
                CHECK(contains_text(b,len,"You get:") && contains_text(b,len,"|History|"));
                static const unsigned char packs[]="\002\0\0\0action|buy\nitem|itempack";
                static const unsigned char history[]="\002\0\0\0action|buy\nitem|token_menu";
                usleep(700000);
                if(getenv("KELP_QA_RESTORE")) send_frame(peer,history,sizeof history);
                else send_frame(peer,packs,sizeof packs);
                tab=1;
                step=WALLET;
            } else if (getenv("KELP_QA_RESTORE")) {
                CHECK(contains_text(b,len,"85 gems") && contains_text(b,len,"5 Rock - 15 gems"));
                static const unsigned char receipts[]="\002\0\0\0action|input\n|text|/receipts";
                send_frame(peer,receipts,sizeof receipts);
                step=HISTORY_PANEL;
            } else if (tab==1) {
                CHECK(contains_text(b,len,"kelp_cabin_") && !contains_text(b,len,"kelp_rock_"));
                static const unsigned char blocks[]="\002\0\0\0action|buy\nitem|locks";
                usleep(700000);
                send_frame(peer,blocks,sizeof blocks);
                tab=2;
                step=WALLET;
            } else {
                CHECK(contains_text(b,len,"kelp_stone_"));
                size_t k=0;
                while (k+26<len && memcmp(b+k,"kelp_rock_",10)) ++k;
                CHECK(k+26<len && b[k+26]=='|');
                snprintf((char*)buy+4,sizeof(buy)-4,"action|buy\nitem|%.26s",(const char*)b+k);
                send_frame(peer,buy,5+strlen((char*)buy+4));
                step = GRANT;
            }
        } else if (step == HISTORY_PANEL) {
            CHECK(contains_text(b,len,"OnDialogRequest") && contains_text(b,len,"5 Rock - 15 gems"));
            CHECK(contains_text(b,len,"set_bg_color|16,32,48,255|"));
            send_frame(peer,save,sizeof save);
            step=CHECKPOINT;
        } else if (step == GRANT) {
            CHECK(len>=83 && b[4]==9 && !memcmp(b+79,"\12\0\5\0",4));
            step=DEBIT;
        } else if (step == RECEIPT) {
            CHECK(contains_text(b,len,"OnStorePurchaseResult") && contains_text(b,len,"Received 5 Rock"));
            send_frame(peer,buy,5+strlen((char*)buy+4));
            step=REPLAY;
        } else if (step == REPLAY) {
            CHECK(contains_text(b,len,"OnStorePurchaseResult") && contains_text(b,len,"expired or invalid"));
            static const unsigned char studio[]="\002\0\0\0action|input\n|text|/dialogs";
            send_frame(peer,studio,sizeof studio);
            step=EDITOR;
        } else if (step == EDITOR || step == PREVIEW) {
            CHECK(contains_text(b,len,"OnDialogRequest"));
            if (step==EDITOR) CHECK(contains_text(b,len,"add_text_input|bg|"));
            else CHECK(contains_text(b,len,"Coral Bay") && contains_text(b,len,"set_border_color|0,255,204,255|"));
            size_t k=0;
            while (k+14<len && memcmp(b+k,"end_dialog|kd_",14)) ++k;
            size_t end=k+14;
            while (end<len && b[end]!='|') ++end;
            CHECK(end<len && end-k-11<64);
            unsigned char form[320]={2};
            int n=snprintf((char*)form+4,sizeof(form)-4,"action|dialog_return\ndialog_name|%.*s\nbuttonClicked|%s",
                (int)(end-k-11),(const char*)b+k+11,step==EDITOR ? "preview\ntitle|Coral Bay\nbody|Hello Kelp!\nbg|102030FF\nedge|00FFCCFF\ntextcolor|w\naccent|2" : "save");
            CHECK(n>0 && n<315);
            send_frame(peer,form,n+5);
            step=step==EDITOR ? PREVIEW : SAVED;
        } else if (step == SAVED) {
            CHECK(contains_text(b,len,"Style saved."));
            static const unsigned char panel[]="\002\0\0\0action|input\n|text|/panel";
            send_frame(peer,panel,sizeof panel);
            step=PANEL;
        } else if (step == PANEL) {
            CHECK(contains_text(b,len,"Coral Bay") && contains_text(b,len,"Hello Kelp!"));
            send_frame(peer,save,sizeof save);
            step = CHECKPOINT;
        } else if (step == CHECKPOINT) {
            CHECK(contains_text(b, len, "Checkpoint saved."));
            static const unsigned char respawn[] = "\002\0\0\0action|respawn";
            send_frame(peer, respawn, sizeof respawn);
            step = RESPAWN;
        } else if (step == RESPAWN) {
            CHECK(len == 85 && b[4] == 1 && !memcmp(b+67, "OnSetPos", 8));
            CHECK(!memcmp(b+8, move+8, 4) && b[75] == 1 && b[76] == 3);
            float x, y;
            memcpy(&x, b+77, 4);
            memcpy(&y, b+81, 4);
            CHECK(x == spawn_x + (create_world && !persisted ? 32 : 0) && y == spawn_y);
            if (getenv("KELP_QA_RESTORE")) {
                enet_peer_disconnect(peer, 0);
                step = CLOSING;
            } else {
            unsigned char door[61] = {4,0,0,0,7};
            uint32_t tx = spawn_x/32, ty = spawn_y/32;
            memcpy(door+48, &tx, 4);
            memcpy(door+52, &ty, 4);
            send_frame(peer, door, sizeof door);
            returned = 1;
            step = MENU_IDENTITY;
            }
        } else if (step == IDENTITY || step == MENU_IDENTITY) {
            static const char callback[] = "SetHasGrowID";
            size_t flag = 67 + sizeof callback - 1;
            size_t name = flag + 12;
            CHECK(len >= name + 3 + 6 && len <= name + 20 + 6);
            CHECK(b[0] == 4 && b[4] == 1 && b[60] == 4);
            CHECK(!memcmp(b + 67, callback, sizeof callback - 1));
            CHECK(!memcmp(b + flag, "\001\011\001\0\0\0\002\002", 8));
            CHECK(b[name-4] == len - name - 6 && !memcmp(b + name-3, "\0\0\0", 3));
            CHECK(!memcmp(b + len - 6, "\003\002\0\0\0\0", 6));
            const char *expected = getenv("KELP_QA_EXPECT_NAME");
            if (expected) {
                CHECK(strlen(expected) == len - name - 6);
                CHECK(!memcmp(b + name, expected, strlen(expected)));
            }
            if (redirect) {
                memcpy(verified, b+name, len-name-6);
                step = REDIRECT;
            } else {
                if (*verified) CHECK(strlen(verified) == len-name-6 && !memcmp(verified,b+name,strlen(verified)));
                step = step == IDENTITY ? MENU : WORLD_MENU;
            }
        } else if (native_logon) {
            static const char callback[] = "OnSuperMainStartAcceptLogonHrdxs47254722215a";
            CHECK(step == SPAWN && len >= 67 + sizeof callback - 1);
            CHECK(b[0] == 4 && b[4] == 1 && b[60] == 6);
            CHECK(!memcmp(b + 67, callback, sizeof callback - 1));
            const char *hash = getenv("KELP_QA_EXPECT_HASH");
            if (hash) {
                size_t pos = 67 + sizeof callback - 1;
                CHECK(len >= pos + 6);
                uint32_t checksum;
                memcpy(&checksum, b + pos + 2, 4);
                CHECK(checksum == strtoul(hash, NULL, 10));
                pos += 6;
                char path[64];
                snprintf(path, sizeof path, "cache/gtps-v26-%u/", checksum);
                const char *args[] = {getenv("KELP_QA_CDN_HOST"), path};
                for (size_t i = 0; i < 2; ++i) {
                    CHECK(args[i] && len >= pos + 6 + strlen(args[i]));
                    CHECK(b[pos] == i+2 && b[pos+1] == 2);
                    uint32_t size;
                    memcpy(&size, b+pos+2, 4);
                    CHECK(size == strlen(args[i]) && !memcmp(b+pos+6, args[i], size));
                    pos += 6 + size;
                }
            }
            step = IDENTITY;
        } else {
            CHECK(!deny && (step == SPAWN || step == MOVED));
            CHECK(len == 61 && !memcmp(b, move, 5) && b[60] == 0);
            CHECK(memcmp(b + 8, "\0\0\0\0", 4) && memcmp(b + 8, move + 8, 4));
            if (step == SPAWN) {
                CHECK(!memcmp(b + 28, "\0\0\0\103\0\0\040\103", 8));
                memcpy(owner, b + 8, 4);
                if (paired) {
                    CHECK(fwrite(owner, 1, sizeof owner, stdout) == sizeof owner);
                    CHECK(fflush(stdout) == 0 && getchar() == 1);
                }
                if (logout) {
                    puts("spawned");
                    fflush(stdout);
                    step = CLOSING; // Only the server may initiate this disconnect.
                } else {
                    send_frame(peer, move, sizeof move);
                    step = MOVED;
                }
            } else {
                CHECK(!memcmp(owner, b + 8, 4) && !memcmp(b + 28, move + 28, 8));
                if (sustained && ++replies < most) {
                    // Wait two ticks before alternating between 128 and 144 px.
                    usleep(100000);
                    move[30] ^= 0x10;
                    send_frame(peer, move, sizeof move);
                } else {
                    enet_peer_disconnect(peer, 0);
                    step = CLOSING;
                }
            }
        }
        enet_packet_destroy(e.packet);
    }
    enet_host_destroy(host);
    enet_deinitialize();
    return 0;
}
