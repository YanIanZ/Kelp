# Configuration

KELP_CONFIG_VERSION accepts only 1 and defaults to 1 if absent. The runtime takes Comfort defaults with the server name Kelp Server. The default invocation starts no listener. Explicit Unix QA mode requires an initialized fresh account store and a trusted host binary. See [local setup](docs/LISTENER.md). Keep credentials outside the checkout. There is no supported legacy configuration converter yet.

## Item downloads in native QA

Point Kelp's `KELP_QA_ITEMS` and Nemo's JSON `items_dat` at the same
immutable file. Set `KELP_QA_CDN_HOST` to the hostname on Nemo's TLS
certificate, without a scheme, port or path. The client must be able to
reach Nemo at that hostname. Restart both processes after changing the file.
Without a CDN hostname the existing logon host and prefix remain unchanged.

## Research telemetry

Set `KELP_RETRO_DIR` to an existing absolute directory to write telemetry v1 for Retro. It
is off by default, and an unusable directory stops the start. `KELP_RETRO_ORIGIN` is
`simulation` (default) or `live`. Use `live` only for real people playing.

Every run creates one file with mode 0600. Peers appear as numbers that change with every
connection. Account names, account IDs, tickets, addresses and packet text are not
written. World names are. Events go through a bounded queue, so a slow disk drops events
instead of delaying a step. Dropped events leave gaps in `seq` and are counted at the end.

Bags and balances are reported when a player enters a world and whenever they change.
`reason` is `harvest`, `place` or `purchase` if a request of the last two seconds explains
the change, otherwise `unknown`, for example for trades and auctions.
