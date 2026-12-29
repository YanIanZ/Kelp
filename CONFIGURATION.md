# Configuration

KELP_CONFIG_VERSION accepts only 1 and defaults to 1 if absent. The runtime takes Comfort defaults with the server name Kelp Server. The default invocation starts no listener. Explicit Unix QA mode requires an initialized fresh account store and a trusted host binary. See [local setup](docs/LISTENER.md). Keep credentials outside the checkout. There is no supported legacy configuration converter yet.

## Item downloads in native QA

Point Kelp's `KELP_QA_ITEMS` and Nemo's JSON `items_dat` at the same
immutable file. Set `KELP_QA_CDN_HOST` to the hostname on Nemo's TLS
certificate, without a scheme, port or path. The client must be able to
reach Nemo at that hostname. Restart both processes after changing the file.
Without a CDN hostname the existing logon host and prefix remain unchanged.
