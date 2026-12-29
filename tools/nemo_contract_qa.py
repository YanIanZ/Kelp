"""Contract version 1 between Kelp and the real Nemo service, on loopback.

  python3 -B tools/nemo_contract_qa.py NEMO_BINARIES [TRANSPORT]

NEMO_BINARIES holds `nemo` and `nemo-registry` from a Nemo checkout with a signed
registry. This is a real integration, not the stand-in: Nemo serves a release over
HTTPS, this script copies it as docs/engineering/NEMO_CONTRACT.md describes, and
Kelp verifies the copy and starts with it. All content is synthetic.
"""
from http.client import HTTPSConnection
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import signal
import ssl
import subprocess
import sys
import tempfile

from listener_qa import listener, require

FIXTURE = Path(__file__).resolve().parent.parent / "fixtures/nemo"


class Origin:
    def __init__(self, port, cert):
        self.port, self.context = port, ssl.create_default_context(cafile=cert)

    def get(self, path, expect=200, **headers):
        connection = HTTPSConnection("localhost", self.port, context=self.context, timeout=5)
        try:
            connection.request("GET", path, headers={k.replace("_", "-"): v for k, v in headers.items()})
            answer = connection.getresponse()
            body = answer.read()
            require(answer.status == expect, f"{path}: {answer.status}, expected {expect}")
            return body, answer
        finally:
            connection.close()


def copy(origin, target, release):
    """Copies a release. The manifest comes last, so an interrupted copy is unusable."""
    target.mkdir()
    manifest, _ = origin.get("/cache/registry/manifest.json")
    require(hashlib.sha256(manifest).hexdigest() == release, "origin serves another release")
    signature, _ = origin.get("/cache/registry/signature.bin")
    listed = json.loads(manifest)
    for digest in {listed["items"], *listed["assets"].values()}:
        body, answer = origin.get(f"/cache/sha256/{digest}")
        require(hashlib.sha256(body).hexdigest() == digest, "object digest")
        require("immutable" in answer.getheader("Cache-Control", ""), "immutable objects")
        (target / digest).write_bytes(body)
    (target / f"{release}.sig").write_bytes(signature)
    (target / release).write_bytes(manifest)
    return listed


def caching(origin, listed):
    path = "/cache/registry/items.dat"
    body, answer = origin.get(path)
    tag = answer.getheader("ETag")
    require(tag == f'"{listed["items"]}"', f"ETag {tag}")
    origin.get(path, 304, If_None_Match=tag)
    origin.get(path, 200, If_None_Match='"0"')
    part, answer = origin.get(path, 206, Range="bytes=4-", If_Range=tag)
    require(part == body[4:] and answer.getheader("Content-Range"), "resumed download")
    whole, _ = origin.get(path, 200, Range="bytes=4-", If_Range='"stale"')
    require(whole == body, "stale resume")
    origin.get(path, 416, Range="bytes=99999999-")
    origin.get(f"/cache/sha256/{'0' * 64}", 404)


def run(nemo, transport):
    target = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"]))["target_directory"]
    kelp, host = Path(target) / "debug/kelp-server", transport / "enet_host"
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        root = Path(tmp).resolve()

        def admin(*args):
            return subprocess.check_output([nemo / "nemo-registry", *args], text=True).strip()

        shutil.copytree(FIXTURE, root / "content")
        spec = root / "content/catalog.json"
        key = admin("keygen", root / "signing")
        release = admin("publish", root / "store", root / "signing", spec)
        cert, private = root / "cert.pem", root / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-nodes", "-days", "1", "-newkey", "rsa:2048",
                        "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost",
                        "-keyout", private, "-out", cert], check=True, stderr=subprocess.PIPE)
        private.chmod(0o600)
        config = root / "nemo.json"
        config.write_text(json.dumps({
            "listen": "127.0.0.1:0", "game": "127.0.0.1:64645", "login_host": "localhost",
            "certificate": str(cert), "private_key": str(private),
            "registry": {"root": str(root / "store"), "public_key": key, "release": release}}))

        def verify(directory, pin=release, public=key):
            return subprocess.run([kelp, "dev", "nemo-verify", "--in", directory, "--key", public,
                                   "--release", pin], capture_output=True, text=True)

        with subprocess.Popen([nemo / "nemo", config], stdout=subprocess.PIPE) as service:
            try:
                require(select.select([service.stdout], [], [], 10)[0], "Nemo startup")
                status = json.loads(service.stdout.readline())
                origin = Origin(int(status["listen"].rsplit(":", 1)[1]), cert)
                require(origin.get("/healthz")[0] == b"ready", "readiness")
                listed = copy(origin, root / "copy", release)
                caching(origin, listed)
                # A client without the certificate learns nothing.
                try:
                    HTTPSConnection("localhost", origin.port, timeout=5,
                                    context=ssl.create_default_context()).request("GET", "/healthz")
                    raise RuntimeError("untrusted certificate accepted")
                except ssl.SSLCertVerificationError:
                    pass
            finally:
                service.send_signal(signal.SIGINT)
                service.wait(timeout=10)
        print("Nemo: readiness, manifest, objects, validators, ranges and TLS passed.")

        good = verify(root / "copy")
        require(good.returncode == 0 and f'Release("{release}")' in good.stdout
                and "items=5 not_activated=1" in good.stdout, good.stdout + good.stderr)
        require(verify(root / "copy", public="0" * 64).returncode != 0, "foreign key accepted")
        victim = root / "copy" / listed["assets"]["reed.txt"]
        saved = victim.read_bytes()
        victim.write_bytes(saved[:-1] + b"!")
        require(verify(root / "copy").returncode != 0, "changed asset accepted")
        victim.write_bytes(saved)
        # Correctly signed, but it would change what players already own.
        data = json.loads(spec.read_text())
        data["items"][0].update(stack=100, version=2)
        spec.write_text(json.dumps(data))
        second = admin("publish", root / "store", root / "signing", spec)
        changed = verify(root / "store", second)
        require(changed.returncode != 0 and "differs from the server" in changed.stderr, "changed item")
        print("Kelp: signature, digests, pin and item compatibility checked on real releases.")

        accounts = root / "accounts"
        subprocess.run([kelp, "init-accounts", accounts], check=True)
        env = dict(os.environ, KELP_QA_NEMO_COPY=str(root / "copy"), KELP_QA_NEMO_KEY=key,
                   KELP_QA_NEMO_RELEASE=release)
        with listener(kelp, accounts, host, env):
            pass  # Nemo is stopped. A verified copy is enough to run.
        refused = subprocess.run([kelp, "loopback", accounts, host], timeout=10,
                                 env=dict(env, KELP_QA_NEMO_RELEASE=second),
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        require(refused.returncode != 0, "server started with a release it cannot verify")
        print("Listener: starts with a verified copy while Nemo is down, refuses any other.")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(),
        Path(sys.argv[2] if len(sys.argv) > 2 else "target/transport").resolve())
