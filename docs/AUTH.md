# Gameplay sessions

The offline library exposes `auth::Sessions`. A single trusted authentication worker owns the session table. Set capacity to at least 64. Run blocking password verification away from the game tick and async executor. Obtain the account identifier and Argon2id PHC hash from the same authoritative record. Never accept a hash or roles from a client.

Comfort PasswordVault checks the password before prior sessions are revoked. A successful check invalidates every previous token for the account, even if replacement issuance fails. AuthGuardVault issues only the Player role. Authorize every action against its required permission and use the returned account ID for ownership checks. Check world access and trade invariants separately.

Tokens expire 15 minutes after login using elapsed process time, unused game tickets after two. Reconnect rotates the bearer atomically and retains the deadline. While a player is connected, `Admission::expire` replaces the server-side grant once half of its time is over, so play does not end after 15 minutes. There is no upper limit. Unused tickets, pending handoffs and browser refresh tokens are never extended. Logout, a new login and a ban end an extended session like any other. Every login has a number. The last token of the newest browser login still ends its game session after the 15 minutes, but gives nothing else, and never touches a later login. See `listener::browsers`. The final second requires fresh login because Comfort enforces a one-second minimum token lifetime. Logout revokes the presented token. Restart discards all sessions. Avoid logging credentials, tokens and raw errors.

Run `cargo test --locked --lib auth::`. Tests use synthetic credentials, including failed reauthentication, privilege denial, rotation, expiry and revocation.

The [local control socket](LISTENER.md) registers and verifies new Kelp accounts. No old credentials are imported. Before deployment require protected transport, bounded request admission, account lookup with uniform failure handling, rate limits, audit export and tested recovery for the new account store. Session state is local to one worker and cannot coordinate replicas.

## Connection ownership

Admission owns the session vault and a bounded slot table. The transport calls connect once per peer and retains the returned handle with each queued operation. A process-wide generation makes delayed events invalid across slot reuse and transport replacement. A connection has ten seconds to authenticate. Run expire from the transport timer, close returned peers, and call disconnect for normal termination. The owner must have its own rate limits before granting slots or performing password work.

In the integration test, a trusted local issuer verifies a synthetic password and supplies a Comfort ticket. The test client sends it once in the legacy protocol and ltoken fields on channel zero. The server validates the configured protocol, checks gameplay permission and rotates the ticket. Its replacement stays on the server. Reconnect requires fresh issuance. The ENet driver waits for successful validation before sending a map, then passes the returning movement through the same admission table. Synthetic tickets travel through anonymous pipes and loopback only.

A live legacy login endpoint still needs its own credential migration and protected issuance flow. Never send a reusable password envelope or a production bearer over plain UDP. This test does not enable public login.

Use one Admission per Comfort engine and always pass that same engine state. After verifying access to the chosen world, spawn binds a player to the connection generation. Movement validates that binding before changing position. A client net ID cannot select another player. Run expire before a replacement spawn. Expiry and disconnect remove the entity and its spatial interest entry. The loopback engine is ephemeral and has no persistence hook. Do not use it with live inventory or worlds. Displacement bounds are still per sample and cannot enforce a speed limit over time.

## Handoff and remembered login

`KELP_QA_HANDOFF=1` tells a client to connect a second time with `UUIDToken|H1.` and a
random token. It works once, within ten seconds, and moves the login to the new
connection. `KELP_QA_NATIVE_RESUME=1` gives the client a grant, `K1.`, that Nemo can
exchange once for a browser login within 15 minutes. A new login, a logout or a ban ends
it. Both need `KELP_QA_ITEMS`.
