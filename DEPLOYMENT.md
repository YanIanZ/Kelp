# Offline rehearsal
Build per [building](BUILDING.md). Start target/release/kelp-server as an unprivileged user with no production mounts or inbound routes. Send SIGINT and require exit code zero. Discard the isolated process on failure. No public deployment is supported until ROADMAP.md gates pass.
