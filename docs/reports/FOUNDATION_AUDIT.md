# Audit of 0.1.0 to 0.8.0

2026-12-30, on `main` with pull requests #2, #3 and #4. Work goes on in `v0.9`.
This is a **self-review**. The independent review is part of 0.9.1.

## Verdict

**The engineering in Kelp is complete as far as it is known. 0.9.0 is not declared yet**,
because two conditions are open, see [below](#before-090). Nobody but the author has
reviewed any of this. The automatic reviews of the pull requests never ran.

## One implementation for each responsibility

| Responsibility | Runs in | State |
|---|---|---|
| Storage, recovery | `listener::ledger` | Done |
| Terrain | `listener::generated` on `worlds::generation` | Done |
| Dialogs | `listener::studio` on `dialogs` | Done |
| World lifecycle | `listener::ledger`, `listener::arrivals` | Done |
| Inventory | `listener::ledger` | Done for four items |
| Permissions | `World::check_action`, called by the ledger | Done. Always on, no switch |
| Authentication | `auth`, `accounts` | Done. Files or PostgreSQL |
| Sessions, logout | `admission`, `listener::browsers` | Done in Kelp. A logout after 15 minutes [needs Nemo](NEMO_REQUESTS.md) |
| Bans | `Connections::admit` | Done |
| Movement | `motion`, Comfort | At most one tile for each step. Flying is not detected |
| Networking | `native/enet_host.c`, `listener::pump` | Done. This machine, or others [through WireGuard](../engineering/TRANSPORT_SECURITY.md) |
| Admission by address | `listener::door`, Comfort's Shield | Done |
| Helper isolation | `native/helper.sb`, `native/sandbox.h`, `listener::helper` | Done on macOS and Linux |
| Start, stop, crash | `listener::helper` | Done. SIGINT and SIGTERM, abandoned socket is replaced |

## Isolation of the network helper on Linux

The helper is written in C and reads packets of strangers. The threat is a defect in it
that lets somebody run code. It runs as the user of Kelp and must not reach accounts,
Kelp or the kernel.

| Mechanism | Used | Why |
|---|---|---|
| seccomp | Yes | After the port is bound only reading stdin, writing stdout and stderr, messages on that port, waiting, clocks and data memory are left. Everything else ends the process |
| `no_new_privs` | Yes | Needed for seccomp without root |
| Capabilities | Dropped | A service manager may hand some down |
| Resource limits | Yes | No files, processes or core dumps, 512 MiB of memory |
| Descriptors | Closed at start | Nothing of the parent is inherited |
| Landlock | No | It restricts which files can be opened. None can |
| Containers, namespaces | No | Not needed. Docker was used for tests only |

Kelp reads `/proc/PID/status` before it reports that it is ready, and refuses a helper
that is not confined. It does not start on other systems than macOS and Linux. A helper
that dies ends the server with an error. All confirmed changes are stored, and a service
manager can start it again.

What is left: the helper can send UDP messages to any address, because that is its work.
With a tunnel they only leave through it. Otherwise a firewall can limit that. `hidepid` for `/proc` must allow Kelp to see its own child.

CI runs on x86-64 and ARM64 with Linux 7.0: the sandbox with 26 things that must end the
process, then the complete server with the real helper and real UDP clients. That covers
start, login, creating and entering worlds, movement, rights, storage, bans, floods, killed
processes, SIGTERM, recovery, and two machines with WireGuard between them.

## What the simulation still does itself

| Work | Cost | Assessment |
|---|---|---|
| Auctions, offers, trades | Waits for the disk | Frozen and off by default |
| Copying the economy every 64 commits | 3.7 ms with 50,000 receipts, grows with them | Archive before about 700,000, by calculation |
| Everything for one event, with real clients | p99 0.2 to 0.4 ms with three players | Says nothing about many players. 11 events of 584,244 took over 50 ms on a busy machine, [not explained](REVIEW_0_1.md#long-run) |

## Technical debt and experimental paths

- `KELP_QA_SOCIAL`, `KELP_QA_MARKET`, `KELP_QA_HANDOFF` and `KELP_QA_NATIVE_RESUME`
  still select behavior. Handoff and remembered login should become the only way once a
  stock client has confirmed them.
- Without `KELP_QA_ITEMS` the listener uses an older path with one world and no items. It
  only serves protocol tests.
- 64 connections are fixed in the server and the helper.
- Remembered logins last 15 minutes, like browser logins.

## Milestones

| Version | Engineering | Left for 0.9.1 |
|---|---|---|
| 0.1, 0.2 | Audit, one implementation of each part, builds from public sources, CI on Linux | |
| 0.3 | Transport with loss, handoff, limits by address | Stock client |
| 0.4 | Logins, logout, bans, confined helper, tunnel | Independent review |
| 0.5 | One ledger, crashes at every write, PostgreSQL, going back | Recovery on the target system |
| 0.6 | Worlds created beside the simulation, owned, stored | Look of the terrain |
| 0.7 | Four items, purchases, building, what others see | Stock client. Flying is not detected |
| 0.8 | Nothing waits for the disk except the frozen market. Measurements | Hours with more players, a remote database |

## Before 0.9.0

1. Nemo's part of the late logout is committed. Its current version refuses
   [every login from a WebView](NEMO_REQUESTS.md#open-logins-from-the-webview-are-refused).
   That has to be fixed there.
2. Kelp closed the session of an idle player in three of four runs of 16 minutes on
   30 December before noon, and in none of eight later runs. The cause is not known, see the [handoff](../engineering/SESSION_HANDOFF.md).

Done since the last version of this audit: connections from other machines, the complete
server on x86-64, the long run ([one open question](REVIEW_0_1.md#long-run)), and the
decision that invited players use WireGuard. It is not a decision about public players, see
[public connections](../engineering/PUBLIC_CONNECTIVITY.md).

The checks for 0.9.1 are collected in the [qualification package](../qa/QUALIFICATION_0_9_1.md).
