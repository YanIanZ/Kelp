"""Run from Kelp root with a trusted local legacy src/net/proto.rs."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def extract(text, pattern):
    match = re.search(pattern, text, re.M | re.S)
    if not match:
        raise SystemExit("Decoder source changed. Review extraction boundaries.")
    return match.group()


def main(proto):
    legacy = Path(proto).read_text()
    candidates = [p.read_text() for p in Path("src").rglob("*.rs")
                  if "fn coordinates(" in p.read_text()]
    kelp, = candidates
    snippet = "\n".join([
        "use comfort::prelude::*;",
        extract(legacy, r"^pub struct PlayerMoving \{.*?^\}"),
        extract(legacy, r"^impl PlayerMoving \{.*?^\}"),
        extract(legacy, r"^fn read_i32\(.*?^\}"),
        extract(legacy, r"^fn read_f32\(.*?^\}"),
        extract(kelp, r"^(?:pub(?:\(crate\))? )?fn coordinates\(.*?^\}"),
        Path("tools/paired.rs").read_text(),
    ])
    print("harness sha256", hashlib.sha256(snippet.encode()).hexdigest(), flush=True)
    output = subprocess.check_output(
        ["cargo", "build", "--locked", "--message-format=json"], text=True)
    comfort, = [Path(f) for msg in map(json.loads, output.splitlines())
                if msg.get("target", {}).get("name") == "comfort"
                for f in msg.get("filenames", []) if f.endswith(".rlib")]
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / "run.rs"
        source.write_text(snippet)
        binary = Path(tmp) / "run"
        subprocess.run(["rustc", "--edition=2021", "-O", "--extern",
                        f"comfort={comfort}", "-L", f"dependency={comfort.parent}",
                        source, "-o", binary], check=True)
        subprocess.run([binary], check=True)


if __name__ == "__main__":
    main(sys.argv[1])
