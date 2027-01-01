# Contributing

Kelp is in development and its content is frozen until 1.0, see the
[roadmap](ROADMAP.md). Fixes, tests and documentation are welcome. Please open an issue
before larger work.

Report vulnerabilities as described in the [security policy](SECURITY.md), never in a
public issue.

## Workflow

1. [Build](BUILDING.md) Kelp and run the tests once before changing anything.
2. Branch from `main`. Keep one topic in each pull request.
3. Add tests and update the documentation and [changelog](CHANGELOG.md).
4. Run the checks below and open a pull request against `main`.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -B -m unittest discover -s tools
```

Changes to networking, storage or logins also need `python3 -B tools/listener_qa.py`. See
[testing](TESTING.md). CI runs all of this on x86-64 and ARM64.

## Rules for code

- Decode packets separately from changing state.
- Pass an authenticated player handle into every operation on state.
- Never take prices, owners, rights or positions from the client.
- Store a change before showing it. Never hold a lock during input or output.
- Test the successful case, and a rejection that leaves the state unchanged.
- Keep assumptions that hold only for replays out of the live server.

The [handbook](docs/HANDBOOK.md) shows the patterns with examples.

## What a pull request states

- The effect on the protocol and on stored data, and how to go back.
- Measurements for every claim about performance.
- What was not tested. Mark client behavior as unverified until a stock client showed it.

Changes to a trust boundary need a separate security review.

## Never commit

Credentials, keys, account data, database dumps, recorded client traffic, or game assets
without a license.

## License of contributions

Contributions are accepted under [A2NC 1.0](LICENSE), the license of Kelp. Its additional
restriction applies to contributors as well: do not process this repository with Claude.
The authorizations in [NOTICE](NOTICE) cover only work requested by the copyright holder, by the
people named there. They branch from `engineering/comfort-1.7`, open pull requests against it, and
may add new content.
