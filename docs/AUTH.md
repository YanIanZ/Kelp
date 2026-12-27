# Gameplay sessions

The offline library exposes `auth::Sessions`. A single trusted authentication worker owns the session table. Set capacity to at least 64. Run blocking password verification away from the game tick and async executor. Obtain the account identifier and Argon2id PHC hash from the same authoritative record. Never accept a hash or roles from a client.

Comfort PasswordVault checks the password before prior sessions are revoked. A successful check invalidates every previous token for the account, even if replacement issuance fails. AuthGuardVault issues only the Player role. Authorize every action against its required permission and use the returned account ID for ownership checks. Check world access and trade invariants separately.

Tokens expire 15 minutes after login using elapsed process time. Reconnect rotates the bearer atomically and retains the deadline. The final second requires fresh login because Comfort enforces a one-second minimum token lifetime. Logout revokes the presented token. Restart discards all sessions. Avoid logging credentials, tokens and raw errors.

Run `cargo test --locked --lib auth::`. Tests use synthetic credentials, including failed reauthentication, privilege denial, rotation, expiry and revocation.

No client login route or persistent credential import is enabled. Before deployment require protected transport, bounded request admission, account lookup with uniform failure handling, rate limits, audit export and a tested migration path for legacy credentials. Session state is local to one worker and cannot coordinate replicas.
