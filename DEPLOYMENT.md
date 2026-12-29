# Deployment

No public deployment is supported until the gates in [ROADMAP.md](ROADMAP.md) pass. The
network helper only accepts connections from the same machine.

## Linux

Kelp and its helper run as an ordinary user. The helper confines itself and Kelp checks
that, see the [audit](docs/reports/FOUNDATION_AUDIT.md#isolation-of-the-network-helper-on-linux).
Docker is not needed. Run `tools/check_sandbox.py` once on the machine as that user.

An example for systemd, not tested as a unit so far:

```ini
[Service]
User=kelp
ExecStart=/opt/kelp/kelp-server loopback /var/lib/kelp/accounts /opt/kelp/enet_host
Restart=on-failure
RestartSec=1
TimeoutStopSec=30
NoNewPrivileges=yes
UMask=0077
```

SIGTERM and SIGINT store everything and end with zero. If the helper dies Kelp ends with
an error and can be started again at once. A control socket left by a crash is replaced.

## Rehearsal

Build as described in [BUILDING.md](BUILDING.md). Start the server as an unprivileged user
without production data or routes. Send SIGTERM and require exit code zero.
