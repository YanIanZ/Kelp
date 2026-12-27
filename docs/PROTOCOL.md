# UDP compatibility evidence

The compatibility boundary is one complete channel-zero ENet receive event. Keep transport ownership in the legacy fork. No public socket is added to Kelp. Neither Comfort format can serve as a wire replacement for that fork.

| Layer | Framing and ownership | Delivery |
|---|---|---|
| Legacy vendor/enet/include/enet/protocol.h, protocol.c and vendor/enet_shim.c | Client sends three additional 16-bit integrity words before peer/session/flags. Server replies use the normal header. Bit 15 enables a sent-time field, bit 14 indicates compression. Transport fields use network byte order. CRC32 and range coding enabled on both hosts. | CONNECT and VERIFY_CONNECT establish peers. Commands share datagrams. Acknowledged commands carry per-channel 16-bit reliable sequence numbers. ACK includes received sequence and sent time. Timers drive retry and disconnect. Unreliable sends have their own sequencing. Fragment commands describe start sequence, count, index, total length and offset. Deliver only after reassembly. Disconnect and release session ownership before reusing a peer. |
| Comfort 14b1526 crates/comfort-net/src/codec.rs | CF magic, version 1, channel and big-endian u32 length in eight bytes. High channel bit marks batching. | TCP stream or UDP codec. No legacy connection negotiation or ENet retransmission in that header. |
| Comfort adapters/enet/src/lib.rs | CE magic, packet type, then type-specific fields. Hello, cookie challenge, confirmation and connect ACK precede data. | Reliable data carries channel, u32 sequence, ACK base and 32-bit mask. Separate ACK-only and sequenced unreliable packets. Retries are bounded. Default MTU 1200. Send rejects payloads exceeding MTU with overhead. No legacy fragment commands. |

Legacy server.rs sends kind 1 with an empty string on connect. Before login it accepts text kinds 1–3 containing protocol and ltoken fields. The offline reader accepts LF or CRLF, a single optional terminating NUL and unambiguous credentials. Parsing a token gives no authority. No issuer has been connected. The protocol version still needs a supported-version policy.

The application envelope begins with a little-endian u32 kind. Kind 4 carries a 56-byte header. Byte 4 selects update type, offset 16 contains flags, bit 3 enables the u32 extra length at 56. The map builder writes subtype 4, length, then payload without a terminator. Raw packets can include one final zero. Plain movement reads pixel coordinates at offsets 28 and 32. Ignore claimed player ID for authority. Never concatenate receive events or split binary data on zeros.

The client decoder rejects unsupported kinds, unexpected trailing data, non-UTF8 text, embedded NULs, text above 8192 bytes and events above 8 MiB. These are conservative offline limits. Legacy text decoding is more permissive. Retain legacy routing until version and size distributions, extension semantics and missing kinds are verified.

## Reproduce

Run `bash tools/loopback.sh /trusted/path/to/legacy-rust` from the Kelp root with Bash, Unix cc and Cargo. This compiles the supplied C sources outside the source tree. Only use audited inputs. The fork emits a packed-member alignment warning in protocol.c. Review portability before deployment.

Two sessions reuse one server slot. The test verifies hello, synthetic login text, fragmented 8192-byte synthetic map body, adjacent movement, returned client movement and disconnect. It compares bytes before decoding and drives the replay binary through a Comfort tick. The ordinary Cargo suite skips this external fixture test. Rust issues a fresh synthetic ticket per connection and authenticates each returned login via Admission before allowing map transfer. The driver uses the same fork at both ends. Real client handshake, token acceptance, map rendering, actual multi-user state, packet loss, reordering and stale datagram rejection remain open.

## Legacy regression harness

Run `python3 tools/legacy_parity.py /trusted/path/to/legacy-rust /trusted/path/to/items.dat` from Kelp after caching the legacy Cargo.lock dependencies. This executes local Rust and C code and requires a matching fixture. Treat build and test output as private. The runner copies sources and the fixture to a temporary tree, restricts the ENet test hosts to loopback, and runs Cargo offline. Source insertion fails closed when the expected test hook is absent or ambiguous.

The login test encodes a synthetic request using the legacy encoder and checks Kelp extraction before sending. The login and two-player tests validate received movement and map envelopes against the Kelp decoder compiled inside the legacy test crate. Both packet types must be observed. The trade test remains a legacy behavioral baseline. The original tests disable their login anti-cheat gate. They do not exercise Kelp credential verification or a retail client. The external suite links the legacy Comfort pin. Run the separate Kelp suite for its own pinned revision.

## Directional event validation

The transport assigns direction. Client updates retain the strict suffix rule. Server updates may have one arbitrary trailer byte. The legacy tile_update_frame_for writer is a separate case. Its subtype 5, extended flag, zero declared length and at least 56 bytes of padded tile visual followed by zero are accepted only from the server. Keep the original packet when forwarding. The returned slices describe fields, not a re-encoding.

Server kinds 6 and 7 pass through as opaque nonempty payloads. The counted sections for server kinds 9 and 10 follow dungeon_net.rs. Client kind 10 contains up to 16 projectile records and kind 11 contains five to nine bytes. Gameplay permissions and state checks still belong to the authenticated dispatcher.

Run `python3 tools/check_events.py /trusted/offline/capture` on a frozen export after building dependencies. No trace is committed. The tool verifies blob filenames against legacy FNV-1a and size metadata, then passes complete events over a local pipe. An invalid event or empty corpus fails. Exit 2 indicates skipped payloads in an otherwise accepted corpus. The legacy writer normalizes and redacts text and omits inbound channel metadata. Assume channel zero only for those inbound records.

Local evidence includes 101,873 structurally accepted events from 39 files and 29 omitted payloads. The records start after ENet reassembly. They cannot prove datagram or real client parity. In a separate loopback regression, one incoming datagram of at least 1000 bytes is discarded during the second session. Only the fragmented synthetic map can reach that size. The receiver must recover it exactly once before the next movement.
