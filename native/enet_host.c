// Local-only transport owner. One request outstanding, no native pointers cross IPC.
#include <enet/enet.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <unistd.h>
#include "sandbox.h"
#ifdef __linux__
#include <errno.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netinet/in.h>
#include <string.h>
#include <sys/socket.h>
#endif

enum { PEER_LIMIT = 64, PACKET_LIMIT = 8196, SEND_QUEUE_LIMIT = 64, RESPONSE_LIMIT = 8 * 1024 * 1024 + 60, STRANGER_LIMIT = 500 };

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

static int send_ordered_packets(ENetPeer *peer, const ENetPacket *bundle) {
    const unsigned char *b = bundle->data;
    const size_t size = bundle->dataLength;
    if (size < 4 || b[0] != 'K' || b[1] != 'L' || b[2] != 'P' || b[3] != '3')
        return -1;
    size_t offset = 4;
    unsigned count = 0;
    while (offset < size) {
        if (size - offset < 4 || ++count > 16) return -1;
        const unsigned char *head = b + offset;
        uint32_t length = (uint32_t)head[0] | (uint32_t)head[1] << 8 |
                          (uint32_t)head[2] << 16 | (uint32_t)head[3] << 24;
        offset += 4;
        if (length < 60 || length > size - offset || b[offset] != 4 ||
            (b[offset + 4] != 1 && b[offset + 4] != 4 && b[offset + 4] != 5 && b[offset + 4] != 9 &&
             b[offset + 4] != 20)) return -1;
        ENetPacket *packet = enet_packet_create(b + offset, length, ENET_PACKET_FLAG_RELIABLE);
        if (!packet) return -1;
        if (enet_peer_send(peer, 0, packet) != 0) {
            enet_packet_destroy(packet);
            return -1;
        }
        offset += length;
    }
    return count >= 2 ? 0 : -1;
}

// One 64-bit recipient mask per movement source. The first position after
// either endpoint enters a world must be ordered with spawn and removal.
static uint64_t motion_started[PEER_LIMIT];

static void reset_motion(unsigned slot) {
    motion_started[slot] = 0;
    for (unsigned i = 0; i < PEER_LIMIT; ++i)
        motion_started[i] &= ~(UINT64_C(1) << slot);
}

// A packet of any size for one client that asked earlier, such as the map of a world
// that had to be created first. The server clears its slot when a client leaves, so
// this cannot reach a later client. If it left just now, the packet is discarded.
static ENetPeer *deliver_late(ENetHost *host, const unsigned char *mask) {
    unsigned slot = PEER_LIMIT;
    for (unsigned i = 0; i < PEER_LIMIT; i++) {
        if (!(mask[i/8] & (1u << (i%8)))) continue;
        if (slot != PEER_LIMIT) return NULL;
        slot = i;
    }
    unsigned char size[4];
    if (slot == PEER_LIMIT || fread(size, 1, sizeof size, stdin) != sizeof size) return NULL;
    uint32_t length = (uint32_t)size[0] | (uint32_t)size[1] << 8 |
                      (uint32_t)size[2] << 16 | (uint32_t)size[3] << 24;
    if (length < 60 || length > RESPONSE_LIMIT) return NULL;
    ENetPacket *packet = enet_packet_create(NULL, length, ENET_PACKET_FLAG_RELIABLE);
    if (!packet) return NULL;
    if (fread(packet->data, 1, length, stdin) != length) {
        enet_packet_destroy(packet);
        return NULL;
    }
    ENetPeer *peer = &host->peers[slot];
    if (peer->state != ENET_PEER_STATE_CONNECTED) {
        enet_packet_destroy(packet);
        return peer;
    }
    int failed;
    host->maximumPacketSize = RESPONSE_LIMIT;
    if (packet->data[0] == 'K') {
        reset_motion(slot);
        failed = send_ordered_packets(peer, packet);
        enet_packet_destroy(packet);
    } else {
        failed = packet->data[0] != 4 || enet_peer_send(peer, 0, packet);
        if (failed) enet_packet_destroy(packet);
    }
    host->maximumPacketSize = PACKET_LIMIT;
    if (failed) enet_peer_disconnect(peer, 0);
    return peer;
}

// Kinds of game packets for several clients. src/listener/hub.rs has the same list.
static int is_shared_kind(unsigned char kind) {
    static const unsigned char kinds[] = {0, 1, 3, 5, 8, 9, 12, 14, 15, 19, 20, 31, 33};
    return memchr(kinds, kind, sizeof kinds) != NULL;
}

// Direct replies precede observer frames, so a joining client sees its map first.
// The count is one byte, which bounds the work of one reply.
static int deliver_observers(ENetHost *host, unsigned count, const ENetPeer *source) {
    for (unsigned n = 0; n < count; n++) {
        unsigned char header[10], body[512];
        if (fread(header, 1, sizeof header, stdin) != sizeof header) return -1;
        unsigned length = header[8] | (unsigned)header[9] << 8;
        if (length == 0xffff) {
            const ENetPeer *target = deliver_late(host, header);
            if (!target) return -1;
            source = target;
            continue;
        }
        if (length < 60 || length > sizeof body || fread(body, 1, length, stdin) != length ||
            body[0] != 4 || !is_shared_kind(body[4])) return -1;
        for (unsigned i = 0; i < PEER_LIMIT; i++) {
            if (!(header[i/8] & (1u << (i%8)))) continue;
            ENetPeer *target = &host->peers[i];
            if (target->state != ENET_PEER_STATE_CONNECTED) continue;
            const uint64_t recipient = UINT64_C(1) << i;
            if (!body[4] && (!source || source->incomingPeerID >= PEER_LIMIT)) return -1;
            // Slow clients miss movement, except for the first one after somebody appears.
            const int needed = body[4] || !(motion_started[source->incomingPeerID] & recipient);
            if (!needed && send_queue_full(target)) continue;
            // Allow room for a fragmented map and a full roster, three packets for each avatar.
            if (enet_list_size(&target->sentReliableCommands) +
                enet_list_size(&target->outgoingSendReliableCommands) +
                enet_list_size(&target->outgoingCommands) >= 512) {
                enet_peer_disconnect(target, 0);
                continue;
            }
            // Clients send a movement only when something changes. If the last one were lost,
            // the others would see somebody walk on the spot for ever.
            ENetPacket *packet = enet_packet_create(body, length, ENET_PACKET_FLAG_RELIABLE);
            if (!packet) return -1;
            if (enet_peer_send(target, 0, packet)) {
                enet_packet_destroy(packet);
                enet_peer_disconnect(target, 0);
            } else if (!body[4]) {
                motion_started[source->incomingPeerID] |= recipient;
            }
        }
    }
    return 0;
}

// ENet retains a packet until all fragments are acknowledged or discarded.
// Static storage outlives serve() during enet_host_destroy().
static unsigned char catalog_pending[PEER_LIMIT];

static void ENET_CALLBACK catalog_released(ENetPacket *packet) {
    unsigned char *pending = packet->userData;
    *pending = 0;
}

// Handshakes that are never completed must not keep a slot for long.
static void hurry_handshakes(ENetHost *host) {
    for (unsigned i = 0; i < PEER_LIMIT; ++i) {
        ENetPeer *peer = &host->peers[i];
        if (peer->state == ENET_PEER_STATE_ACKNOWLEDGING_CONNECT && peer->timeoutMaximum != 3000)
            enet_peer_timeout(peer, 8, 1500, 3000);
    }
}

// Datagrams of addresses without a connection share one budget, so that nonsense costs
// little. Those of connected players are not counted.
static int ENET_CALLBACK sift(ENetHost *host, ENetEvent *event) {
    (void)event;
    static uint32_t second, seen;
    for (unsigned i = 0; i < PEER_LIMIT; ++i) {
        const ENetPeer *peer = &host->peers[i];
        if (peer->state == ENET_PEER_STATE_CONNECTED && peer->address.host == host->receivedAddress.host &&
            peer->address.port == host->receivedAddress.port) return 0;
    }
    const uint32_t now = enet_time_get() / 1000;
    if (now != second) {
        second = now;
        seen = 0;
    }
    return ++seen > STRANGER_LIMIT;
}

static int serve(ENetHost *host) {
    unsigned char port[2] = {host->address.port, host->address.port >> 8};
    if (fwrite(port, 1, 2, stdout) != 2) return 1;
    for (;;) {
        ENetEvent event = {0};
        int rc = enet_host_service(host, &event, 10);
        if (rc < 0) return 1;
        hurry_handshakes(host);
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
        // The address a connection really comes from. ENet has confirmed that it can
        // receive there. Clients cannot influence these bytes otherwise.
        const int connected = event.type == ENET_EVENT_TYPE_CONNECT;
        if (connected) {
            enet_peer_timeout(peer, 0, 0, 0);
            length = sizeof peer->address.host;
        }
        unsigned char header[5] = {event.type, peer ? peer->incomingPeerID : 0,
                                   event.channelID, length, length >> 8};
        if (fwrite(header, 1, 5, stdout) != 5) return 1;
        if (connected && fwrite(&peer->address.host, 1, length, stdout) != length) return 1;
        if (packet) {
            size_t sent = fwrite(packet->data, 1, length, stdout);
            enet_packet_destroy(packet);
            if (sent != length) return 1;
        }
        if (fflush(stdout)) return 1;
        // 64-slot disconnect mask then u24 payload length and u8 observer frame count.
        unsigned char reply[12];
        size_t reply_length = fread(reply, 1, sizeof reply, stdin);
        if (reply_length != sizeof reply) return reply_length == 0 && feof(stdin) ? 0 : 1;
        uint32_t response = (uint32_t)reply[8] | (uint32_t)reply[9] << 8 |
                            (uint32_t)reply[10] << 16;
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
                reset_motion(peer->incomingPeerID);
                host->maximumPacketSize = RESPONSE_LIMIT;
                int sent = send_ordered_packets(peer, out);
                host->maximumPacketSize = PACKET_LIMIT;
                enet_packet_destroy(out);
                if (sent != 0 || deliver_observers(host, reply[11], peer)) return 1;
                continue;
            }
            if (response > PACKET_LIMIT) {
                if (out->data[0] != 4 || out->data[4] != 16 || catalog_pending[peer->incomingPeerID]) {
                    enet_packet_destroy(out);
                    return 1;
                }
                catalog_pending[peer->incomingPeerID] = 1;
                out->userData = &catalog_pending[peer->incomingPeerID];
                out->freeCallback = catalog_released;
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
        if (deliver_observers(host, reply[11], peer)) return 1;
    }
}

#ifdef __linux__
// The address must belong to the interface, not to another one of this machine.
static int belongs(const char *name, enet_uint32 address) {
    struct ifaddrs *all, *one;
    if (getifaddrs(&all)) return 0;
    int found = 0;
    for (one = all; one && !found; one = one->ifa_next)
        found = one->ifa_addr && one->ifa_addr->sa_family == AF_INET && !strcmp(one->ifa_name, name) &&
                ((struct sockaddr_in *)one->ifa_addr)->sin_addr.s_addr == address;
    freeifaddrs(all);
    return found;
}

// Linux also accepts packets for this address that arrive on another interface, where
// nothing protects them. Tie the socket to the device and drop what came before.
static int only_from(int udp, const char *name) {
    char tied[IFNAMSIZ] = {0}, byte;
    socklen_t size = sizeof tied;
    if (setsockopt(udp, SOL_SOCKET, SO_BINDTODEVICE, name, (socklen_t)strlen(name) + 1) ||
        getsockopt(udp, SOL_SOCKET, SO_BINDTODEVICE, tied, &size) || strcmp(tied, name))
        return -1;
    while (recv(udp, &byte, 1, MSG_DONTWAIT | MSG_TRUNC) >= 0) {}
    return errno == EAGAIN || errno == EWOULDBLOCK ? 0 : -1;
}
#endif

// PORT, or PORT ADDRESS INTERFACE for other machines.
int main(int argc, char **argv) {
    close_inherited();
    if (limit_process()) return 1;
    if (enet_initialize()) return 1;
    ENetAddress addr = {0};
    if (argc != 1 && argc != 2 && argc != 4) return 1;
    if (argc >= 2) {
        char *end;
        long port = strtol(argv[1], &end, 10);
        if (*end || port < 1 || port > 65535) return 1;
        addr.port = (enet_uint16)port;
    }
    if (enet_address_set_host(&addr, argc == 4 ? argv[2] : "127.0.0.1")) return 1;
    if (argc == 4) {
#ifdef __linux__
        if (!belongs(argv[3], addr.host)) {
            fputs("the address does not belong to the tunnel\n", stderr);
            return 1;
        }
#else
        return 1;
#endif
    }
    ENetHost *host = enet_host_create(&addr, PEER_LIMIT, 1, 0, 0);
    if (!host || !host->address.port) return 1;
    host->usingNewPacketForServer = 1;
    host->checksum = enet_crc32;
    host->maximumPacketSize = PACKET_LIMIT;
    host->maximumWaitingData = 65536;
    if (enet_host_compress_with_range_coder(host)) return 1;
    host->intercept = sift;
#ifdef __linux__
    if (argc == 4 && only_from(host->socket, argv[3])) {
        fputs("the socket cannot be tied to the tunnel\n", stderr);
        return 1;
    }
#endif
    // Nothing from the network has been read so far.
    if (confine(host->socket)) {
        fputs("network helper could not be confined\n", stderr);
        return 1;
    }
    int rc = serve(host);
    enet_host_destroy(host);
    enet_deinitialize();
    return rc;
}
