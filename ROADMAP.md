# Acceptance gates
All gates remain open until evidence is reviewed in a milestone PR.

Start with independent Kelp accounts, worlds and economy. No legacy player transfer is planned. The [preservation matrix](docs/INVENTORY.md) tracks behavior. Exercise it with synthetic fixtures. Optional offline legacy archive checks are outside the release gates.

- [ ] M0 Freeze both dirty sources, reconcile C++ and Rust inventories, capture reproducible workloads and verify redistribution rights.
- [ ] M1 Approve engine ownership, transport boundary, fresh schemas and ownership constraints and failure contracts.
- [ ] M2 Start from validated versioned config, test shutdown and structured telemetry under failure.
- [ ] M3 Validate new registration, authenticated handshake, reconnect, queue pressure, restore and health under overload.
- [ ] M4 Replay every player, world and item row in docs/INVENTORY.md. Reject dangling ownership and name-based inheritance. Assert conservation through concurrent trades and crashes.
- [ ] M5 Test callback budgets, least privilege, moderation audit, social and event persistence.
- [ ] M6 Replay end to end with isolated fixtures and compare persisted state before retiring any old process.
- [ ] M7 Review threats independently, audit dependencies and meet agreed latency and memory budgets on paired runs.
- [ ] M8 Restore Kelp backups into isolation, rehearse rollback, verify clean deployment, release notes and owner signoff.
