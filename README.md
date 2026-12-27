# Kelp Server
Rust migration workspace for Comfort Framework. Experimental [Unix loopback listener](docs/LISTENER.md) with new Kelp accounts. Public deployment remains blocked.

Run `cargo run --locked` to tick until Ctrl-C. Use `cargo run --locked -- replay < motion.bin` to process one decoded movement payload in an isolated world.

See [architecture](ARCHITECTURE.md), [integration](COMFORT_INTEGRATION.md), [preservation decisions](docs/INVENTORY.md), [migration](MIGRATION.md), [security](SECURITY.md) and [release gates](ROADMAP.md).

Licensed under [A2NC](LICENSE), which incorporates Apache 2.0 with additional restrictions.
