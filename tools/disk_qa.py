"""A server on a full disk: backups fail and leave nothing, and what it confirms is kept.

The database still has room inside its file here. A unit test covers one that has to grow,
`a_full_disk_refuses_changes_and_keeps_all_that_it_confirmed`.

Usage: disk_qa.py SERVER TRANSPORT_DIRECTORY. Needs macOS, for a disk image of 60 MB.
"""
import os
from pathlib import Path
import secrets
import signal
import subprocess
import sys
import tempfile
import time

from crash_qa import start
from listener_qa import request, require
from world_qa import FIST, Player, ground


def main(binary, transport):
    password, host = secrets.token_urlsafe(24).encode(), transport / "enet_host"
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp).resolve()
        image, disk = tmp / "small.dmg", tmp / "disk"
        disk.mkdir()
        subprocess.run(["hdiutil", "create", "-quiet", "-size", "60m", "-fs", "HFS+", "-volname", "kelpqa", image], check=True)
        subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", "-owners", "on", "-mountpoint", disk, image], check=True)
        server = None
        try:
            root, saved, ballast = disk / "accounts", disk / "backups", disk / "ballast"
            subprocess.run([binary, "init-accounts", root], check=True)
            saved.mkdir(mode=0o700)
            catalog = tmp / "synthetic.bin"
            catalog.write_bytes(secrets.token_bytes(4096))
            env = {"PATH": "/usr/bin:/bin", "KELP_QA_ITEMS": str(catalog)}

            def play(port, world="HARBOR"):
                token = request(root, 2, password, b"Digger")
                player = Player(transport / "enet_pipe", port, "Digger", token)
                player.join(world)
                return player

            def dug(player, spot):
                return player.map[spot[1] * player.width + spot[0]] == 0
            server, port = start(binary, root, host, env)
            require(request(root, 1, password, b"Digger") == 1, "registration")
            player = play(port)
            first = ground(player)
            player.edits(FIST, *first, True)
            player.quit()
            server.terminate()
            require(server.wait(timeout=20) == 0, "a clean stop")
            # Something else fills the disk to the last block.
            with open(ballast, "wb", buffering=0) as out:
                for size in (1 << 20, 4096, 512):
                    try:
                        while True:
                            out.write(bytes(size))
                    except OSError:
                        pass
            require(os.statvfs(disk).f_bavail == 0, "the disk is not full")
            full = dict(env, KELP_BACKUP_DIR=str(saved))
            server, port = start(binary, root, host, full)
            require(port, "no start on a full disk")
            time.sleep(1)
            require(not list(saved.iterdir()), f"left by a failed backup: {list(saved.iterdir())}")
            player = play(port)
            require(dug(player, first), "an edit of before is gone")
            second = ground(player)
            player.edits(FIST, *second, True)
            player.leave()
            player.join("FULL")
            require(request(root, 1, password, b"Another") == 1, "registration on a full disk")
            server.send_signal(signal.SIGKILL)
            server.wait()
            # Room again. Everything that was confirmed is there, and backups work.
            ballast.unlink()
            server, port = start(binary, root, host, full)
            require(port, "no start with room again")
            require(request(root, 2, password, b"Another") != 0, "an account is gone")
            player = play(port)
            require(dug(player, first) and dug(player, second), "a confirmed edit is gone")
            end = time.monotonic() + 20
            while not list(saved.glob("*.json")):
                require(time.monotonic() < end, "no backup with room again")
                time.sleep(0.05)
            player.quit()
            server.terminate()
            require(server.wait(timeout=20) == 0, "a clean stop at last")
            text = subprocess.check_output(
                [binary, "dev", "ledger-inspect", "--in", root / "database/kelp.redb"], text=True)
            require("reconciled" in text and "world FULL:" in text, "ledger")
        finally:
            if server and server.poll() is None:
                server.kill()
                server.wait()
            subprocess.run(["hdiutil", "detach", "-quiet", "-force", disk], check=True)
    print("Full disk: the server starts, a failed backup leaves nothing, and a kill loses nothing that was confirmed.")


if __name__ == "__main__":
    require(len(sys.argv) == 3, __doc__)
    if sys.platform != "darwin":
        sys.exit(print("Full disk: skipped, needs hdiutil."))
    main(*(Path(p).resolve() for p in sys.argv[1:]))
