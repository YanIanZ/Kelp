// Local-only transport owner. One request outstanding, no native pointers cross IPC.
#include <enet/enet.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <unistd.h>

enum { PEER_LIMIT = 64, PACKET_LIMIT = 8196, SEND_QUEUE_LIMIT = 64, RESPONSE_LIMIT = 8 * 1024 * 1024 + 60 };

static int limit_process(void) {
    const struct rlimit no_core = {0, 0};
    const struct rlimit files = {32, 32};
    return getuid() == 0 || geteuid() != getuid() || getegid() != getgid() ||
           setrlimit(RLIMIT_CORE, &no_core) || setrlimit(RLIMIT_NOFILE, &files);
}

static int send_queue_full(ENetPeer *peer) {
    return enet_list_size(&peer->sentReliableCommands) +
           enet_list_size(&peer->outgoingSendReliableCommands) +
           enet_list_size(&peer->outgoingCommands) >= SEND_QUEUE_LIMIT;
}

static int send_ordered_pair(ENetPeer *peer, const ENetPacket *bundle) {
    const unsigned char *b = bundle->data;
    size_t size = bundle->dataLength;
    if (size < 8 ||
        b[0] != 'K' || b[1] != 'L' || b[2] != 'P' || b[3] != '2') return -1;
    uint32_t map_size = (uint32_t)b[4] | (uint32_t)b[5] << 8 |
                        (uint32_t)b[6] << 16 | (uint32_t)b[7] << 24;
    if (map_size < 60 || map_size > size - 8 || size - 8 - map_size < 61 ||
        b[8] != 4 || (b[12] != 4 && b[12] != 1) || b[8 + map_size] != 4 ||
        b[12 + map_size] != 1) return -1;
    ENetPacket *map = enet_packet_create(b + 8, map_size, ENET_PACKET_FLAG_RELIABLE);
    ENetPacket *spawn = enet_packet_create(b + 8 + map_size, size - 8 - map_size,
                                           ENET_PACKET_FLAG_RELIABLE);
    if (!map || !spawn || enet_peer_send(peer, 0, map) != 0) {
        if (map) enet_packet_destroy(map);
        if (spawn) enet_packet_destroy(spawn);
        return -1;
    }
    if (enet_peer_send(peer, 0, spawn) != 0) {
        enet_packet_destroy(spawn);
        return -1;
    }
    return 0;
}

static int serve(ENetHost *host) {
    unsigned char port[2] = {host->address.port, host->address.port >> 8};
    if (fwrite(port, 1, 2, stdout) != 2) return 1;
    unsigned char catalog_pending[PEER_LIMIT] = {0};
    for (;;) {
        ENetEvent event = {0};
        int rc = enet_host_service(host, &event, 10);
        if (rc < 0) return 1;
        ENetPeer *peer = rc ? event.peer : NULL;
        ENetPacket *packet = event.type == ENET_EVENT_TYPE_RECEIVE ? event.packet : NULL;
        size_t length = packet ? packet->dataLength : 0;
        if (peer && event.type != ENET_EVENT_TYPE_RECEIVE)
            catalog_pending[peer->incomingPeerID] = 0;
        if (packet && (length > PACKET_LIMIT || event.channelID != 0 ||
                       (!catalog_pending[peer->incomingPeerID] && send_queue_full(peer)))) {
            enet_packet_destroy(packet);
            enet_peer_disconnect_now(peer, 0);
            event.type = ENET_EVENT_TYPE_DISCONNECT;
            event.channelID = 0;
            packet = NULL;
            length = 0;
        }
        unsigned char header[5] = {event.type, peer ? peer->incomingPeerID : 0,
                                   event.channelID, length, length >> 8};
        if (fwrite(header, 1, 5, stdout) != 5) return 1;
        if (packet) {
            size_t sent = fwrite(packet->data, 1, length, stdout);
            enet_packet_destroy(packet);
            if (sent != length) return 1;
        }
        if (fflush(stdout)) return 1;
        // 64-slot disconnect mask followed by a little-endian payload length.
        unsigned char reply[12];
        size_t reply_length = fread(reply, 1, sizeof reply, stdin);
        if (reply_length != sizeof reply) return reply_length == 0 && feof(stdin) ? 0 : 1;
        uint32_t response = (uint32_t)reply[8] | (uint32_t)reply[9] << 8 |
                            (uint32_t)reply[10] << 16 | (uint32_t)reply[11] << 24;
        if (response > RESPONSE_LIMIT) return 1;
        if (response) {
            if (!peer || (event.type != ENET_EVENT_TYPE_CONNECT &&
                          event.type != ENET_EVENT_TYPE_RECEIVE)) return 1;
            unsigned slot = peer->incomingPeerID;
            if (reply[slot/8] & (1u << (slot%8))) return 1;
        }
        for (unsigned i=0; i<PEER_LIMIT; ++i) {
            if (reply[i/8] & (1u << (i%8))) {
                enet_peer_disconnect_now(&host->peers[i], 0);
                catalog_pending[i] = 0;
            }
        }
        if (response) {
            ENetPacket *out = enet_packet_create(NULL, response, ENET_PACKET_FLAG_RELIABLE);
            if (!out) return 1;
            if (fread(out->data, 1, response, stdin) != response) {
                enet_packet_destroy(out);
                return 1;
            }
            if (out->data[0] == 'K') {
                host->maximumPacketSize = RESPONSE_LIMIT;
                int sent = send_ordered_pair(peer, out);
                host->maximumPacketSize = PACKET_LIMIT;
                enet_packet_destroy(out);
                if (sent != 0) return 1;
                continue;
            }
            if (response > PACKET_LIMIT) {
                if (out->data[0] != 4 || out->data[4] != 16 || catalog_pending[peer->incomingPeerID]) {
                    enet_packet_destroy(out);
                    return 1;
                }
                catalog_pending[peer->incomingPeerID] = 1;
            }
            // enet_peer_send also checks this limit. Raise it only for this send;
            // inbound fragment reassembly always runs with PACKET_LIMIT.
            host->maximumPacketSize = RESPONSE_LIMIT;
            int sent = enet_peer_send(peer, 0, out);
            host->maximumPacketSize = PACKET_LIMIT;
            if (sent != 0) {
                enet_packet_destroy(out);
                return 1;
            }
        }
    }
}

int main(int argc, char **argv) {
    if (limit_process()) return 1;
    if (enet_initialize()) return 1;
    ENetAddress addr = {0};
    if (argc > 2) return 1;
    if (argc == 2) {
        char *end;
        long port = strtol(argv[1], &end, 10);
        if (*end || port < 1 || port > 65535) return 1;
        addr.port = (enet_uint16)port;
    }
    if (enet_address_set_host(&addr, "127.0.0.1")) return 1;
    ENetHost *host = enet_host_create(&addr, PEER_LIMIT, 1, 0, 0);
    if (!host || !host->address.port) return 1;
    host->usingNewPacketForServer = 1;
    host->checksum = enet_crc32;
    host->maximumPacketSize = PACKET_LIMIT;
    host->maximumWaitingData = 65536;
    if (enet_host_compress_with_range_coder(host)) return 1;
    int rc = serve(host);
    enet_host_destroy(host);
    enet_deinitialize();
    return rc;
}
