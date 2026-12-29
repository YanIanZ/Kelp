# Audit of 0.1.0 to 0.8.0

2026-12-30, branch `feature/toolkit-next` after ad00315, including uncommitted work.
This is a **self-review** by the author. The independent review is part of 0.9.1.

## Verdict

**0.9.0 is not complete.** The engineering in Kelp is done as far as it is known. What is
left are results and decisions, see [below](#before-090).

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

`tools/check_sandbox.py` passes in CI on x86-64 and ARM64. It covers starting, the port,
pipes, lost rights, 26 things that must end the process, inherited descriptors and the
memory limit. `tools/crash_qa.py` covers a flood, a killed helper, a killed server, SIGTERM
and an unconfined helper. That one, all Rust tests and the scripts with real clients ran on
Linux 6.12 on ARM64 in Docker. CI cannot run them, because the ENet sources are not in this
repository. **The complete server has not run on x86-64 yet.**

## What the simulation still does itself

| Work | Cost | Assessment |
|---|---|---|
| Auctions, offers, trades | Waits for the disk | Frozen and off by default |
| Copying the economy every 64 commits | 3.7 ms with 50,000 receipts, grows with them | Archive before about 700,000, by calculation |
| Everything for one event, with real clients | At most 3.9 ms in debug builds with up to three clients | Says nothing about many players |

## Technical debt and experimental paths

- `KELP_QA_SOCIAL`, `KELP_QA_MARKET`, `KELP_QA_HANDOFF` and `KELP_QA_NATIVE_RESUME`
  still select behavior. Handoff and remembered login should become the only way once a
  stock client has confirmed them.
- Without `KELP_QA_ITEMS` the listener uses an older path with one world and no items. It
  only serves protocol tests.
- 64 connections are fixed in the server and the helper.
- Remembered logins last 15 minutes, like browser logins.

## Before 0.9.0

1. The long run, see [results](REVIEW_0_1.md#long-run).
2. The late logout in Nemo, see the [contract](NEMO_REQUESTS.md).
3. The complete server on x86-64 Linux, on the machine that will be used or another one.
4. The owner accepts that players on other machines need WireGuard, or decides on another
   way. This decides what kind of server Kelp can be.
5. Pull requests #2, #3 and #4. #4 contains the other two.

The checks for 0.9.1 are collected in the [qualification package](../qa/QUALIFICATION_0_9_1.md).
