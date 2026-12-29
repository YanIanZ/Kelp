// Scriptable loopback client. Reads one hexadecimal packet per line from stdin and
// sends it, and writes every received packet as one such line to stdout. All
// knowledge about the protocol is in the script that drives it.
#include <enet/enet.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "pipe client failed at line %d\n", __LINE__); exit(1); } } while (0)

static int digit(int c) {
    return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}

int main(int argc, char **argv) {
    // PORT [SECONDS [ADDRESS]]. Another address than this machine is for tests in
    // networks of their own.
    CHECK(argc >= 2 && argc <= 4);
    char *end;
    // Ends by itself, after two minutes unless told otherwise.
    long life = argc >= 3 ? strtol(argv[2], &end, 10) : 120;
    CHECK(life > 0 && life <= 7 * 86400 && (argc == 2 || !*end));
    alarm((unsigned)life);
    long port = strtol(argv[1], &end, 10);
    CHECK(!*end && port > 0 && port <= 65535);
    CHECK(enet_initialize() == 0);
    ENetAddress local = {0};
    CHECK(enet_address_set_host(&local, argc == 4 ? "0.0.0.0" : "127.0.0.1") == 0);
    ENetHost *host = enet_host_create(&local, 1, 1, 0, 0);
    CHECK(host);
    host->usingNewPacket = 1;
    host->checksum = enet_crc32;
    CHECK(enet_host_compress_with_range_coder(host) == 0);
    ENetAddress remote = local;
    CHECK(argc != 4 || enet_address_set_host(&remote, argv[3]) == 0);
    remote.port = (enet_uint16)port;
    ENetPeer *peer = enet_host_connect(host, &remote, 1, 0);
    CHECK(peer);
    static char line[8192];
    size_t used = 0;
    for (;;) {
        ENetEvent e;
        int rc = enet_host_service(host, &e, 5);
        CHECK(rc >= 0);
        if (rc && e.type == ENET_EVENT_TYPE_DISCONNECT) {
            puts("closed");
            return 0;
        }
        if (rc && e.type == ENET_EVENT_TYPE_RECEIVE) {
            for (size_t i = 0; i < e.packet->dataLength; ++i) printf("%02x", e.packet->data[i]);
            putchar('\n');
            fflush(stdout);
            enet_packet_destroy(e.packet);
        }
        struct pollfd in = {.fd = 0, .events = POLLIN};
        if (poll(&in, 1, 0) != 1) continue;
        ssize_t n = read(0, line + used, sizeof line - used);
        if (n <= 0) {
            enet_peer_disconnect(peer, 0);
            enet_host_service(host, &e, 100);
            return 0;
        }
        used += (size_t)n;
        char *stop;
        while ((stop = memchr(line, '\n', used))) {
            size_t length = (size_t)(stop - line);
            CHECK(length && length % 2 == 0);
            ENetPacket *p = enet_packet_create(NULL, length / 2, ENET_PACKET_FLAG_RELIABLE);
            CHECK(p);
            for (size_t i = 0; i < length / 2; ++i) {
                int hi = digit(line[2 * i]), lo = digit(line[2 * i + 1]);
                CHECK(hi >= 0 && lo >= 0);
                p->data[i] = (enet_uint8)(hi << 4 | lo);
            }
            CHECK(enet_peer_send(peer, 0, p) == 0);
            used -= length + 1;
            memmove(line, stop + 1, used);
        }
        CHECK(used < sizeof line);
    }
}
