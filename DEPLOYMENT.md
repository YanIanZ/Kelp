# Deployment

No public deployment is supported until the gates in [ROADMAP.md](ROADMAP.md) pass.

## Requirements

Linux 5.7 or newer, x86-64 or ARM64. macOS works for development. Other systems are
refused, because the network helper cannot be confined there. Docker is not needed.

Kelp and its helper run as an ordinary user. Run `tools/check_sandbox.py` once on the
machine as that user.

## Network

Kelp serves only its own machine unless told otherwise. For other machines set up
WireGuard first, then:

```sh
KELP_LISTEN=10.8.0.1:17091   # address of the WireGuard interface
KELP_TUNNEL=wg0              # its name
KELP_CONNECTIONS_PER_ADDRESS=8   # 1 to 64
KELP_ATTEMPTS_PER_ADDRESS=20     # at once, then one a second
KELP_METRICS=1               # a line of measurements every minute
```

Every player needs a WireGuard key of their own. Give each key one address. The firewall
must allow the port of WireGuard, not the one of Kelp. Kelp changes no firewall, route or
interface. The reasons are in the
[review](docs/engineering/TRANSPORT_SECURITY.md).

## systemd

An example, not tested as a unit so far:

```ini
[Unit]
After=wg-quick@wg0.service
Requires=wg-quick@wg0.service

[Service]
User=kelp
Environment=KELP_LISTEN=10.8.0.1:17091 KELP_TUNNEL=wg0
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
