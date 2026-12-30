# Roadmap

Current version: **0.9.0-dev**, in development toward 0.9.0-beta.

Versions up to 0.9.0 build the foundation. Checks that need a person or a stock client are
collected in 0.9.1 and do not hold up the versions before it. No version is published or
tagged without the owner.

## Versions

| Version | Content | Gates | Engineering |
| --- | --- | --- | --- |
| 0.1 | Audit and known defects | M0 | Done |
| 0.2 | Core architecture, reliable builds | M0 | Done |
| 0.3 | Networking, connection lifecycle | M1 | Done |
| 0.4 | Authentication, authorization, security | M2, M8, M9 | Done |
| 0.5 | Storage, persistence, recovery | M3, M6 | Done |
| 0.6 | Worlds and generation | M4 | Done |
| 0.7 | Core gameplay, state synchronization | M5, M7 | Done |
| 0.8 | Performance, efficiency, reliability | M10 | Done |
| **0.9.0-beta** | **Foundation complete, integration freeze** | All of the above | **In development, waits for [the owner's decision](docs/reports/FOUNDATION_AUDIT.md#before-090)** |
| 0.9.1-beta | Testing and qualification | All of the above | Not started |
| 0.9.x | Fixes and stabilization | | |
| 1.0.0 | First stable release | M11 | |

"Done" means built and covered by automated tests. It never means that a stock client or
an independent reviewer has confirmed anything. Versions 0.1 to 0.8 were steps of
development and were not released. Details are in the
[audit](docs/reports/FOUNDATION_AUDIT.md#milestones).

## Collected for 0.9.1

The [qualification package](docs/qa/QUALIFICATION_0_9_1.md) gives the order of the work.

- The [manual client checklist](docs/qa/MANUAL_CLIENT_CHECKLIST.md) and a full play-through:
  - Login panel, account name and item download, also with an empty cache and after a cold
    restart
  - World menu, with its buttons, colors and counts
  - Look of terrain, foot position, slopes, jumps and movement of other players
  - EXIT, respawn, lava, `/checkpoint` and starter tools
  - Store, dialog studio and Wrench colors
- Kelp, Comfort and Nemo together.
- Independent security review, including the sandbox of the network helper. All reviews so
  far were made by the author.
- Storage recovery on the target system, long runs, realistic multiplayer load.
- Steps toward 5,000 active sessions. Idle connections do not count as active. 20,000
  remains a research goal.

## Frozen until the foundation is complete

Market, auctions, trades, groups, mail, quests, events, monetization, further currencies
and other optional content. Existing code and its tests stay. `KELP_QA_MARKET` stays off by
default.

## Release gates

All gates are open until 0.9.1 has produced the evidence.

| Milestone | Required evidence |
|---|---|
| M0 Audit | Repository, dependency, CI and preservation review with prioritized blockers. |
| M1 Networking | Authorized real clients connect, transfer fragmented maps, move and reconnect concurrently under controlled loss and reordering. |
| M2 Authentication | Protected credential exchange, expiring and revocable sessions, abuse controls and independently reviewed helper isolation. |
| M3 Persistence | Fresh PostgreSQL schema with migrations, bounded async access, transaction recovery and rehearsed backup restore. |
| M4 World runtime | Comfort owns persistent world lifecycle, multi-world multiplayer visibility and reconnect cleanup. |
| M5 Items | Item serialization, inventory and atomic pickup tested under contention and crashes. |
| M6 Economy | Durable and auditable currency and item transfers conserve value under retry, contention and crashes. |
| M7 Gameplay | Each row of the [preservation matrix](docs/INVENTORY.md) has behavioral, integration and applicable persistence evidence. |
| M8 Moderation | Authoritative validation, deterministic abuse controls, audited staff permissions and false-positive tests. |
| M9 Infrastructure | TLS and HTTP controls, private administration and upstream origin filtering tested. |
| M10 Performance | Comparable measurements for verified active populations from 100 through 20,000. |
| M11 Release | Full validation, recovery, security review, operating docs and owner approval before release. |
