//! The tools as a developer runs them, including inside the server's runtime.
use std::process::{Command, Output};

fn dev(dir: &std::path::Path, args: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kelp-server"))
        .arg("dev")
        .args(args.split_whitespace())
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
fn tools_succeed_on_fixtures_and_reject_bad_input() {
    let dir = std::env::temp_dir().join(format!("kelp-devtools-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(dev(&dir, "world-generate --out a.world --structures")
        .status
        .success());
    assert!(dev(&dir, "world-generate --out b.world --seed 2")
        .status
        .success());
    assert!(dev(&dir, "fixture-generate --out fx").status.success());
    let good = [
        "",
        "dialog-preview",
        "dialog-preview --format html",
        "dialog-preview --format native",
        "dialog-preview --format json",
        "dialog-test",
        "world-preview --in a.world",
        "world-inspect --in a.world",
        "world-validate --in a.world",
        "world-validate --seeds 1",
        "world-compare --in a.world --with b.world",
        "world-gallery --size 50x30 --features",
        "world-gallery --preset desert --count 3 --size 50x30 --out g.png",
        "world-diff --in a.world --with b.world",
        "world-survey --in a.world",
        "world-survey --size 60x40 --min-reachable 5 --features",
        "dialog-lint",
        "permission-explain",
        "permission-explain --world REEF",
        "item-validate --in fx/items.json",
        "item-inspect --find ore",
        "inventory-test",
        "economy-test",
        "command-test",
        "permission-test",
        "event-trace",
        "config-check --in fx/config.json",
        "simulation --players 2 --ticks 50",
        "recovery-test",
    ];
    let bad = [
        "nope",
        "nemo-verify",
        "nemo-verify --in fx --key 00 --release 00",
        "world-preview --bogus 1",
        "world-generate --size 5x5",
        "world-generate --seed x",
        "world-inspect",
        "world-gallery --preset nowhere",
        "world-gallery --scale 500",
        "world-diff --in a.world",
        "world-survey --size 60x40 --min-reachable 99999 --attempts 2",
        "permission-explain --account 0",
        "permission-explain --in fx/items.json",
        "world-inspect --in fx/items.json",
        "item-validate --in fx/config.json",
        "config-check --in missing.json",
        "economy-test --seed 3",
        "simulation --players 0",
        "ledger-inspect",
        "ledger-inspect --in missing.wal",
    ];
    std::thread::scope(|s| {
        for (list, expected) in [(&good[..], true), (&bad[..], false)] {
            for chunk in list.chunks(6) {
                let dir = &dir;
                s.spawn(move || {
                    for args in chunk {
                        let out = dev(dir, args);
                        let text = String::from_utf8_lossy(&out.stderr);
                        assert_eq!(out.status.success(), expected, "{args}: {text}");
                        assert!(!text.contains("panicked"), "{args}: {text}");
                    }
                });
            }
        }
    });
    assert!(dir.join("target/kelp-dev/world.png").is_file());
    std::fs::remove_dir_all(&dir).unwrap();
}
