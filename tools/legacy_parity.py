"""Run trusted legacy integration tests in a disposable loopback checkout."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def inject(path, old, new):
    text = path.read_text()
    if text.count(old) != 1:
        raise ValueError("Legacy source changed. Recheck test insertion point.")
    path.write_text(text.replace(old, new))


def run(source, items):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        copy = root / "server" / "legacy"
        copy.mkdir(parents=True)
        for name in ["src", "vendor", "tests"]:
            shutil.copytree(source / name, copy / name)
        for name in ["Cargo.toml", "Cargo.lock", "build.rs"]:
            shutil.copyfile(source / name, copy / name)
        (copy / "tools").mkdir()
        wishlist = "tools/capture-wishlist.json"
        shutil.copyfile(source / wishlist, copy / wishlist)
        fixture = root / "GTYD/server/database"
        fixture.mkdir(parents=True)
        shutil.copyfile(items, fixture / "items.dat")
        inject(copy / "vendor/enet_shim.c", '"0.0.0.0"', '"127.0.0.1"')
        inject(copy / "vendor/enet_shim.c", "return enet_host_create(NULL, 1, 1, 0, 0);",
               """ENetAddress local = {0};
               if (enet_address_set_host(&local, "127.0.0.1") != 0) return NULL;
               return enet_host_create(&local, 1, 1, 0, 0);""")
        shutil.copyfile("src/protocol.rs", copy / "tests/common/kelp.rs")
        for name in ["server_login", "server_movement"]:
            test = copy / "tests" / (name + ".rs")
            with test.open("a") as out:
                out.write('\n#[path="common/kelp.rs"] mod kelp;\n')
            inject(test, "if let Some(packet) = event.take_packet() {",
                   """if let Some(packet) = event.take_packet() {
                    let raw = packet.as_slice();
                    if raw.len() >= 5 && raw[0] == 4 && matches!(raw[4], 0 | 4 | 5) {
                        kelp::decode_from(kelp::Direction::Server,event.channel(),raw).expect("movement/map event rejected");
                        let dir = std::env::temp_dir();
                        std::fs::write(dir.join(format!("decoded-{}", raw[4])), []).unwrap();
                    }""")
        inject(copy / "tests/server_login.rs", 'peer.send_text(1, &request);',
               """let wire = wureta_server::proto::encode_text(1, &request);
               assert!(kelp::login_token(&wire).unwrap() == token);
               peer.send_text(1, &request);""")
        env = {k: v for k, v in os.environ.items() if k in
               ("PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "LANG", "SDKROOT")}
        env.update(TMPDIR=tmp, WURETA_RUN_DIR=str(fixture.parent))
        subprocess.run(["cargo", "test", "--locked", "--offline", "--no-fail-fast", "--test", "server_login",
                        "--test", "server_movement", "--test", "server_trade",
                        "--", "--test-threads=1"], env=env, cwd=copy, check=True)
        if not all((root / f"decoded-{kind}").is_file() for kind in (0, 4)):
            raise RuntimeError("Movement or world data missing")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
