# Security notes

**Release blocked.** This review covers legacy HTTP source in the local working tree. It establishes requirements for Kelp. No live traffic, credentials or production databases were inspected. Runtime enforcement, game transport and the deployed edge remain unverified.

## Trust boundaries and acceptance tests

| Legacy evidence | Migration control | Required evidence before enabling traffic |
|---|---|---|
| `rust/src/http/app.rs` uses `handle_scheme` and `read_body` to bound request targets, concurrent readers, duration and cumulative frame bytes. Some screening depends on optional state. | Keep mandatory bounds before routing, including when optional screening is disabled. Start with the legacy 8192-byte target, 1 MiB body and five-second maximum body deadline. | Synthetic boundary tests at limit and limit plus one, fragmented bodies, cancellation and timed-out reads. Verify permits return and no handler runs on rejection. |
| `rust/src/security/protect.rs` defines route buckets, IP and subnet limits, proxy trust and global connection limits. | Default to socket identity. Require explicit trusted ingress networks and sanitized identity headers. Apply per-origin and aggregate budgets before expensive work. Bound limiter state. | Test direct and trusted ingress, IPv4 and IPv6 normalization, shared addresses, budget exhaustion, expiry and recovery. Confirm route accounting under concurrency. |
| `rust/src/http/aio.rs` separates HTTPS login formatting in `growid_validate` from game authentication. Legacy login material can contain credentials. | Treat the entire exchange as secret. Require authoritative account verification before creating a principal. Disable guest access by default. Bind sessions to the account, expire and revoke them. Gate any ticket format change on client compatibility. | Synthetic login, invalid credentials, expiration, replay, logout and reconnect tests. Confirm denied sessions cannot read private state or mutate the world. Check traces, metrics and crash reports for synthetic secret markers. |
| `rust/src/http/app.rs` checks HTTPS and bearer authorization for capture access. | Keep captures outside public routing and release artifacts. Isolate diagnostics and administration on private ingress with individual identity, explicit roles and action-level checks. | Deny anonymous, ordinary player and revoked operator access. Verify audits record actor, action, target, result and request ID without payloads. |
| HTTP controls only cover the HTTP boundary. | Validate game packet lengths and state transitions before dispatch. Enforce ownership and permissions inside each mutation. Apply independent UDP budgets and bounded queues. | Reject malformed input and unauthorized actions without mutation. Exercise duplicate transfers, disconnect during commit and restart recovery. Verify conserved totals and one durable outcome per transaction. |

## Operations

Require upstream filtering and capacity planning for TCP and UDP. Application limits cannot prevent saturation of the network link. Restrict direct origin access, monitor ingress drops, queue depth and rejection rates, and rehearse upstream escalation before launch.

Inject secrets at runtime from restricted storage. Reject missing required secrets at startup. Rotate on exposure and invalidate affected sessions. Exclude local configuration, captures, account records, backups and keys from Git, images and support bundles.

Before each release, review the locked dependency graph with an advisory scanner, scan the staged artifact for secrets, and record tool versions, findings and remediation owners. Require independent review of security-sensitive changes and regression tests for each fix. Block release on unresolved critical or high findings.

Report concerns privately to the maintainer through repository security advisories when enabled. Include the affected revision and redacted observations. Keep credentials, captures and personal data out of public issues.

## PR #2 local listener

The private account directory and Unix socket trust the operator identity. The helper exchanges bounded frames over inherited pipes and binds IPv4 loopback. It rejects root and mismatched effective identities, disables core dumps and limits open descriptors. The helper still shares the operator UID and filesystem permissions. Public exposure requires OS-enforced separation from account files and verified protected credential exchange. Single-use UDP tickets are visible to observers of the plaintext transport until redeemed or expired.

## Loopback transport limits

The ENet catalog exception to the 64-command input backpressure check ends
when ENet releases the fragmented packet. The exception still applies during
transfer. On macOS a deny-by-default sandbox restricts the helper to
loopback UDP and denies account access and process forks. The independent
probe checks reads, writes, fork and connection to a live control socket.
Other Unix targets still require external containment. The macOS profile
requires platform-specific review before public use. The reference ENet fork also produces a packed
member alignment warning in protocol.c during local builds.

Debug builds optimize Argon2 while retaining the same password parameters.
The ten-second control deadline and four-second helper deadline remain distinct.

## Logout scope

Only the current refresh token authorizes control v1 logout. Kelp queues
revocation on the same bounded channel that issues tickets. The runtime
invalidates pending and active grants before acknowledging cleanup.
Nemo 18d705b adopted v1. The gateway fixture covers protected logout and revoked credentials.

## Shield and local storage

The Rust pump calls Comfort Shield for loopback connection admission,
pre-authentication packets and authenticated session budgets. Disconnect
and timer events remain available under rate limiting. The current IPC does
not convey a remote address. Public use requires verified source attribution.

PostgreSQL QA accepts only a trusted local Unix socket. No connection
credentials go to the native child. Use a separate account root and a fresh
database. Keep the socket directory private and restrict SQL privileges.
The temporary cluster uses local trust inside a mode-0700 directory.

## World selection QA

KELP_QA_HANDOFF=1 is for isolated synthetic accounts only. The two positive 31-bit aliases travel together over plaintext loopback UDP. Their combined value authorizes one transfer for up to ten seconds. Pending transfers are limited to the admission capacity and vanish on restart. Never expose this transport publicly or use either field as a durable login.

The item checksum selects a catalog version and provides no authenticity
guarantee. Publish only authorized assets from trusted immutable paths.
The optional CDN host is operator configuration. Client fields cannot
select the server file or change registered GrowID spelling.

## Internal Comfort QA

The build uses the published but unreleased Comfort commit 1c00bbb. Keep the Git source and lockfile aligned. The branch name does not establish release status.

## World directory

The server validates the original world name before Comfort normalization. Special characters including underscore, hyphen and whitespace are rejected. The runtime creator tag only controls menu presentation. It grants no moderation or building privileges.

Native terrain generation validates dimensions before populating up to
65,536 tiles. The server chooses spawn coordinates and rejects landings
that overlap solid tiles or existing players. Movement remains subject to
the authenticated peer, one-tile displacement bound and Comfort collision.

Door activation checks the player's current world, tile coordinates,
interactive tile type and distance from the authoritative player body.
Respawn accepts no destination from the client. The cooldown is per peer
and persists across world transitions within that connection.

Checkpoint writes use the authenticated account and Comfort body only.
Successful capture starts a five-second per-connection throttle. Restore
checks world identity, solid support, lava, clearance and occupancy.
A regenerated world with the same name can reuse a valid point.
The event loop awaits storage before confirming a save. Slow storage can
delay other players and must be tested before capacity increases.

## Tool authorization

One in-world writer per account per runtime. Tool requests use the admitted
player, owned item, server position and current tile. A per-slot cooldown
limits use to six actions per simulation second or less. The listener
rejects placement on players and protects the entrance and its headroom.
Only Dirt, Rock, Fist and Wrench are supported in the native inventory.
Duplicate or unknown persisted stacks fail entry. File and PostgreSQL
storage are serialized through the event loop and require latency testing.

## Store limits

Only the active in-world inventory writer can purchase. Each slot has one
random catalog key valid for one attempt within 60 simulation seconds.
Reopening replaces it. Leaving the world clears it. The server ignores
client price claims by rejecting extra buy fields. Store opens are limited
to two per simulation second. Failed or ambiguous writes terminate the
session so reconnect loads durable state. A repeated key cannot grant again.
The last five grants are visible only to the account writer. They are
not an audit ledger. No real-money payments are supported. A tab change
replaces the previous offers. Daily purchases recheck the WIB day.

Dialog edits are private to the authenticated in-world writer. Only typed
fields pass the allowlist. No raw markup, arbitrary actions or global edits
are accepted. Each editor step consumes a session-specific dialog name
valid for 120 simulation seconds. Save uses the previewed server draft.

## World rights, commands and the market

Rights in owned worlds are always enforced. Chat commands and the market are off by
default. See [permissions](PERMISSIONS.md) for the rules and
[the integration status](../reports/INTEGRATION_STATUS.md) for open points. Typed lines name a wish. Account,
world, prices and rights come from the server. Unknown and forbidden commands get the
same answer. Operators are named in the server's environment and must already exist.
