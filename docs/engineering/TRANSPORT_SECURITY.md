# Logins from other machines

Design review of 2026-12-30, by the author. An independent review is part of 0.9.1.

## Problem

The browser gets a ticket from Nemo over HTTPS. The client then sends it to Kelp in plain
UDP. Whoever is on the way can read it and connect first. Expiry, single use and binding
to an address do not prevent that. The client also does not check which server answers.

## Options

| Option | Result |
|---|---|
| DTLS, QUIC or another encrypted transport in Kelp | Stock clients cannot speak it. They only know this variant of ENet |
| Encryption of our own inside ENet | Same, and home-made cryptography |
| A proxy program on the player's machine | Possible later. Needs a program for every platform, with the same trust as a tunnel |
| **WireGuard below the game** | Works with every client. Encrypts, authenticates both sides by key, and ties each inner address to one key |
| Plain UDP with warnings | Not acceptable |

## Decision

Kelp serves other machines only through a WireGuard interface, on Linux.

| Configuration | Result |
|---|---|
| Nothing | `127.0.0.1` |
| `KELP_LISTEN=10.8.0.1:17091` and `KELP_TUNNEL=wg0` | Served through the tunnel, if all checks pass |
| Any other address, `0.0.0.0`, IPv6, a port below 1024 | Refuses to start |
| An interface that is not WireGuard, or another one's address | Refuses to start |

**Players without the tunnel cannot connect from other machines.** That is a limit of the
client, not a setting, and there is no switch around it. WireGuard is approved for
development, private tests of 0.9.1 and invited players. It is **not** meant as a condition
for every future public player. Tests through the tunnel say nothing about public play.
What could replace it is evaluated in [public connections](PUBLIC_CONNECTIVITY.md).

Three parts stay separate, so that one can be replaced: `native/enet_host.c` moves packets,
`listener::exposure` decides which network is safe enough, and `admission` knows who
somebody is. None of them relies on the tunnel for its own checks.

## How it is enforced

1. Kelp asks the kernel for the type of the interface.
2. The helper checks that the address belongs to that interface.
3. The helper ties the socket to the interface. Without this Linux also accepts packets for
   the address that arrive on the public interface. `tools/tunnel_qa.py` fails if the line
   is removed, which was tried.
4. Then the helper gives up all other rights, before it reads a packet.

Kelp changes no firewall, route or interface.

## Tickets

| Property | How |
|---|---|
| Short life | Two minutes from the login until the game connects. Was 15 |
| Used once, also by two connections at a time | One loop redeems tickets one after another and replaces them at once |
| For this server only | Known only to the process that issued it. A restart forgets all |
| Bound to a session | The connection keeps the replacement. The client never sees it |
| Revoked | By a logout, a ban or a newer login |
| Not in logs | Kelp logs account numbers and results, no tokens |

Kelp accepts no passwords over UDP. A client may still send the field in which it keeps
its remembered login. Kelp ignores it, and it is one more reason for the tunnel.

## Limits for each address

The address comes from ENet, which has seen the client answer there. Inside the tunnel it
also belongs to a key. Nothing a client says is used, and there is no support for proxies.

| Limit | Value |
|---|---|
| Connections of one address, `KELP_CONNECTIONS_PER_ADDRESS` | 8, at most 64 |
| Of those not logged in | 4 |
| Not logged in, everybody | 32 of 64 |
| New connections of one address, `KELP_ATTEMPTS_PER_ADDRESS` | 20 at once, then one a second |
| The same for a `/24` or `/64` network | 100 at once, then ten a second |
| A refused login | Counts like five connections |
| Unfinished handshakes | End after three seconds |
| Datagrams of strangers | 500 a second altogether, the rest is dropped unread |
| Time to log in | Ten seconds |

Rates use Comfort's Shield with at most 4,096 entries, which are forgotten after a minute.
IPv4 addresses written as IPv6 count as the same. Real IPv6 addresses cannot occur, because
the game protocol only knows IPv4, but the limits handle them.

In the measurements `network` is `tunnel` or `loopback`. Addresses inside a tunnel are
given out by the operator. They do not show where a player is, and are not the addresses
that a public server would see. With `127.0.0.1` everybody has the same
address, so only the limits for everybody apply.

A family behind one router shares an address outside, but has one tunnel address for each
machine, so they do not get in each other's way.

## Requirements

Linux 5.7 or newer on x86-64 or ARM64, for tying the socket without root. WireGuard in the
kernel. The sandbox needs Linux 4.14.

## Evidence

`tools/tunnel_qa.py` builds two networks with WireGuard between them and checks play, all
refusals, the limit for one address, that nothing is readable outside, and that nothing
answers around the tunnel. It ran on Linux 6.12 on ARM. It needs the ENet sources, so CI
cannot run it.
