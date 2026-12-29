# Building

Install Rust 1.95 or newer with Cargo, and Git. Run `cargo build --locked --release` from the workspace root. The first build needs access to GitHub and crates.io. Keep Cargo.lock with the source. Record rustc -Vv and the binary digest for each rehearsal.

The network helper needs a C compiler and the pinned [ENet](docs/engineering/DEPENDENCY_MATRIX.md#enet):

```sh
bash tools/fetch_enet.sh
bash tools/build_transport.sh target/enet target/transport
```
