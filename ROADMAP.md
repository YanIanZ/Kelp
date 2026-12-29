# Roadmap

Current version: **0.1.0-dev**. Owner's schedule of 2026-12-29. Versions up to 0.9.0
build the foundation. Checks that need a person or a stock client are collected in
0.9.1 and do not hold up the versions before it. No version is published or tagged
without the owner.

| Version | Content | Gates below | Engineering | Qualification |
|---|---|---|---|---|
| 0.1.0-dev | Audit and known defects | M0 | In progress, see the [review](docs/reports/REVIEW_0_1.md) | 0.9.1 |
| 0.2.0-alpha | Core architecture, reliable builds | M0 | CI blocked by the Comfort pin | 0.9.1 |
| 0.3.0-alpha | Networking, connection lifecycle | M1 | Partly done | 0.9.1 |
| 0.4.0-alpha | Authentication, authorization, security | M2, M8, M9 | Partly done | 0.9.1 |
| 0.5.0-alpha | Storage, persistence, recovery | M3, M6 | Partly done | 0.9.1 |
| 0.6.0-alpha | Worlds and generation | M4 | Partly done | 0.9.1 |
| 0.7.0-alpha | Core gameplay, state synchronization | M5, M7 | Partly done | 0.9.1 |
| 0.8.0-alpha | Performance, efficiency, reliability | M10 | Done but for Linux and long runs, see the [audit](docs/reports/FOUNDATION_AUDIT.md) | 0.9.1 |
| 0.9.0-beta | Foundation complete, integration freeze | All of the above | Not started | 0.9.1 |
| 0.9.1-beta | Testing and qualification | See below | Not started | |
| 0.9.x | Fixes and stabilization | | | |
| 1.0.0 | First stable release | M11 | | |

"Engineering" means built and covered by automated tests. It never means that a stock
client or an independent reviewer has confirmed anything.

## Collected for 0.9.1

- The [manual client checklist](docs/qa/MANUAL_CLIENT_CHECKLIST.md), all sections, and
  every "stock client" item further down in this file.
- Look of terrain and dialogs, full play-through.
- Kelp, Comfort and Nemo together.
- Independent security review. All reviews so far were made by the author.
- Storage recovery on the target system, long runs, realistic multiplayer load.
- Steps toward 5,000 active sessions. Idle connections do not count as active. 20,000
  remains a research goal.

## Frozen until the foundation is complete

Market, auctions, trades, groups, mail, quests, events, monetization, further
currencies and other optional content. Existing code and its tests stay.
`KELP_QA_MARKET` stays off by default.

# Release gates

PR #1 established offline migration discovery. PR #2 extends it with private UDP and fresh local account QA. Review PR #2 before starting another milestone PR. All production gates below remain open.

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

## Reconciliation for 0.2.0-alpha

Main 3645949 → PR #2 2cc2e3b → PR #3 ffcd159 → local observer work d98f538.
Both PR heads had successful CI. Local work requires separate validation.
Comfort 1792ba9 passed the Rust, native and Nemo regression suites.
Local coverage includes REEF isolation, macOS sandbox rejection, protected
Nemo v1 logout, PostgreSQL login, ledger retries and backup recovery.

Remaining alpha gates include persistent world and inventory integration,
gameplay wire synchronization, independent sandbox review, production abuse
limits, real-client transition recovery, and capacity evidence with actual
ENet clients. A 500-session in-process run exceeded the 50 ms tick budget.
Keep higher tiers experimental.

## World selection QA

Verify the stock 5.63 login panel at world selection and after a cold restart using a disposable profile. WebKit restart and synthetic ENet handoff cover separate parts of this gate.

## Catalog acceptance

Verify that a stock client with a fresh cache requests the advertised
catalog from Nemo and reaches the world menu. Confirm mixed-case GrowID
after a cold restart. Repeat after changing the catalog checksum.

## Internal Comfort QA

Before public CI or release, verify availability of the pinned Comfort revision from an approved source. Repeat regression tests if the revision changes.

## World directory

Verify category actions, colors and count formatting on the stock client. Persist ownership together with world contents before making permanent claims available.

## Player and terrain acceptance

Check foot alignment, slopes, jumping and remote movement on stock clients.
Persist terrain revisions and validate saved positions before restoring them.

## Entrance and player follow-up

Check the EXIT label, activation, and respawn with a stock client.
Verify starter tools, foot contact with lava and /checkpoint on a stock client.
Extend inventory beyond four items. Commit terrain and inventory together,
add ownership rules, and test storage under contention.

## Kelp Supply follow-up

Verify native Store layout and confirmation on a dedicated client. Keep
credits in QA pending persistent terrain, auditable transaction IDs and
a reviewed Comfort ledger integration for any transferable economy.

Validate the dialog studio, preview and Wrench colors on stock clients.

## Developer toolkit

Verdict on 2026-12-29: [FOUNDATION_PARTIAL](docs/reports/FOUNDATION_READINESS.md).
Connect the listener in the order given in the
[progress file](docs/engineering/FOUNDATION_PROGRESS.md) before adding content.
