# Public connections, an evaluation

2026-12-30. For decisions after 1.0. Nothing here is planned for 0.9, and nothing is built.
Until one of these exists, public networking stays off.

## What is needed

Players connect from anywhere without exchanging keys with the operator first. Nobody on
the way can read or take over a login. The player's side knows that it talks to the right
server. Unmodified clients only speak ENet over UDP without encryption, and nothing in
Kelp can change that.

## Options

| | WireGuard for everybody | Small helper program next to the client | Client with secure transport |
|---|---|---|---|
| How | The operator hands out keys | A program of ours listens on the player's machine. The client connects to it. It speaks QUIC with TLS 1.3 to a gateway beside Kelp | An authorized client speaks QUIC or DTLS itself |
| Unmodified client | Yes | Yes, it must be told to use `127.0.0.1` | No |
| Who proves what | Both sides by key | The server by certificate, the player by the login of Nemo | Same |
| For the player | Install, import a key, switch on | Install once, start before the game | Nothing |
| Platforms | All, also phones | Windows and macOS well. Android with effort. iOS hardly, because nothing can run beside a game | Whatever the client supports |
| Delay | Under a millisecond of work, 60 bytes for each packet | About the same, plus two hops inside the machine. QUIC datagrams avoid waiting for lost packets | Lowest |
| Work for the operator | Keys of every player, does not scale | Certificates, updates and signing of the program, support | Belongs to whoever makes the client |
| Risks | Lost keys, a wrong route reaches more than the game | Players trust and update a program of ours. A copy with bad intent is worse than no program | None new |
| Libraries | Kernel | `quinn` with `rustls` | The same |

DTLS would do instead of QUIC. Fewer maintained Rust libraries exist for it, and QUIC
already covers changing addresses and both ordered and unordered data.

TLS over TCP makes every lost packet hold up all others. It is only a fallback where UDP
is blocked.

## Recommendation

1. Now: WireGuard for invited players.
2. If a public server for unmodified clients is wanted: the helper program, as a project of
   its own, with a gateway process that hands packets to Kelp the way `enet_host` does. The
   gateway must pass on the player's address over an authenticated local channel.
3. If there will be a client with permission to change it: transport in the client, with
   the same gateway.

2 and 3 share the server side, so that part is not lost.

## To clarify before

- Whether the terms for the client allow a program beside it, and any change to it.
- Whether stock clients accept `127.0.0.1` as address of the game on every platform.
- Which platforms matter. Without phones option 2 is much smaller.
- A measurement of the delay on real lines. The numbers above are estimates.
