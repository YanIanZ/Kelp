# Validation
Run cargo fmt --check, cargo test --locked and python3 -B tools/test_verify_snapshot.py with SQLite and zstd installed. Replay accepts a 60-byte little-endian type 4 movement packet with optional final zero. The synthetic spawn is (4,5) tiles at 32 pixels per tile. The one-tile displacement cap is for replay only. Verify live units, timing, session binding and movement variants before network use. See PERFORMANCE.md for unmeasured scenarios.

Run `python3 -B -m unittest discover -s tools` for all snapshot and reconciliation checks. Run the [external loopback test](docs/PROTOCOL.md) separately. See [blocker evidence](docs/BLOCKERS.md) for coverage limits.
