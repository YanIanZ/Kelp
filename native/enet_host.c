// Local-only transport owner. One request outstanding, no native pointers cross IPC.
#include <enet/enet.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>

static int serve(ENetHost *host) {
    unsigned char port[2] = {host->address.port, host->address.port >> 8};
    if (fwrite(port, 1, 2, stdout) != 2) return 1;
    for (;;) {
        ENetEvent event = {0};
        int rc = enet_host_service(host, &event, 10);
        if (rc < 0) return 1;
        ENetPeer *peer = rc ? event.peer : NULL;
        ENetPacket *packet = event.type == ENET_EVENT_TYPE_RECEIVE ? event.packet : NULL;
        size_t length = packet ? packet->dataLength : 0;
        if (length > 8196 || (packet && event.channelID != 0)) {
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
        // The reply contains a 64-slot disconnect mask and one optional response.
        unsigned char reply[9], bytes[255];
        if (fread(reply, 1, 9, stdin) != 9) return feof(stdin) ? 0 : 1;
        for (unsigned i=0; i<64; ++i) {
            if (reply[i/8] & (1u << (i%8))) enet_peer_disconnect_now(&host->peers[i], 0);
        }
        if (reply[8]) {
            if (!peer || fread(bytes, 1, reply[8], stdin) != reply[8]) return 1;
            ENetPacket *out = enet_packet_create(bytes, reply[8], ENET_PACKET_FLAG_RELIABLE);
            if (!out) return 1;
            if (enet_peer_send(peer, 0, out) != 0) {
                enet_packet_destroy(out);
                return 1;
            }
        }
    }
}

int main(void) {
    if (enet_initialize()) return 1;
    ENetAddress addr = {0};
    if (enet_address_set_host(&addr, "127.0.0.1")) return 1;
    ENetHost *host = enet_host_create(&addr, 64, 1, 0, 0);
    if (!host || !host->address.port) return 1;
    host->usingNewPacketForServer = 1;
    host->checksum = enet_crc32;
    host->maximumPacketSize = 8196;
    host->maximumWaitingData = 65536;
    if (enet_host_compress_with_range_coder(host)) return 1;
    int rc = serve(host);
    enet_host_destroy(host);
    enet_deinitialize();
    return rc;
}
