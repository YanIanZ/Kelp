#!/bin/bash
# Local owner regression suite. All gameplay and account data are disposable.
set -euo pipefail
cd "$(dirname "$0")/.."
unset KELP_PG_SOCKET KELP_QA_PORT KELP_QA_PROTOCOL KELP_QA_ITEMS KELP_QA_TRACE
legacy=${1:-../wureta-review/main}
nemo=${2:-../Nemo}
test -f "$legacy/vendor/enet/protocol.c" || { echo 'Pass the trusted ENet source root as argument 1' >&2; exit 1; }
test -f "$nemo/tests/kelp_qa.py" || { echo 'Pass the Nemo root as argument 2' >&2; exit 1; }
cargo fmt --check
cargo test --locked -j 2
cargo clippy --locked --all-features --all-targets -j 2 -- -D warnings
cargo build --locked -j 2
target=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
bash tools/build_transport.sh "$legacy" "$target/transport"
bash tools/loopback.sh "$legacy"
if [[ $(uname) == Darwin ]]; then bash tools/check_helper.sh; fi
python3 -B tools/listener_qa.py "$target/transport"
(
    cd "$nemo"
    cargo build --locked -j 2
    for version in 228 230; do
        python3 -B tests/kelp_qa.py "$target" --observers --protocol "$version"
    done
    ENET_QA_DROP_AFTER_SPAWN=1 python3 -B tests/kelp_qa.py "$target" --observers --protocol 230
)
bash tools/postgres_qa.sh
