"""Several players on a private loopback server: rights, chat and the market.

Uses synthetic accounts in a temporary directory. Shows that the listener behaves as described. It
does not show how a stock client displays any of it.
"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import secrets
import select
import struct
import subprocess
import sys
import tempfile
import time

from listener_qa import listener, request, require

# The small store sells dirt, which most scenarios build with. `original` tests the other one.
ON = {"KELP_QA_SOCIAL": "toolkit", "KELP_QA_MARKET": "toolkit", "KELP_QA_STORE": "supply",
      # Says why the server closed a session, if it does.
      "KELP_QA_TRACE": "1"}
GEMS = 112
FIST, DIRT, ROCK = 18, 2, 10


class Player:
    """One connection. Every packet is built and read here, not in the server."""

    def __init__(self, pipe, port, name, token, life=120, prefix=(), host=()):
        self.name, self.bag, self.credits = name, {}, None
        self.lines, self.panels, self.tiles, self.failed = [], [], [], 0
        self.ids, self.moves, self.puts, self.looks, self.thawed = {}, [], [], {}, 0
        self.map, self.closed, self.buffer = None, False, b""
        # Player, strength and place of every punch that did not break a block.
        self.hits = []
        # Clothes of every player in sight, by place on the body.
        self.worn, self.skins, self.bubbles, self.stands = {}, {}, [], {}
        # The trade window: who with, what each side shows, and lines on the screen.
        self.trading, self.offers, self.over = None, {}, []
        # Foreground and background of each changed tile, by place.
        self.layers, self.trees, self.signs, self.doors = {}, {}, {}, {}
        # Paint, glue, fire and the side that a block shows, as clients get it.
        self.decor = {}
        # Effects that were drawn, and lines in the water by player.
        self.sparks, self.lines_out, self.pets = [], {}, {}
        # Sounds the server asked for, and every name that changed, in order.
        self.sounds, self.door_sounds, self.renames = [], [], []
        self.tills = 0
        self.acts = []
        # Switches that are on and gates that are open, and the checkpoint that counts.
        self.on, self.home = set(), None
        # What lies around, by the number that clients give it: item, count, x, y.
        self.objects, self.last = {}, 0
        self.process = subprocess.Popen([*prefix, pipe, port, str(life), *host], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, bufsize=0)
        self.wait(lambda: self.hello, "hello")
        self.send(b"\x02\0\0\0protocol|228\nltoken|" + token)

    hello = False
    # Number of dialogs before the last button or line.
    turned = 0
    # Punches until a block breaks. More than one if the server read an item file.
    punches = 1

    def send(self, data):
        try:
            self.process.stdin.write(data.hex().encode() + b"\n")
        except BrokenPipeError:
            raise RuntimeError(f"{self.name} (disconnected); last lines {self.lines[-3:]}") from None

    def text(self, body):
        self.send(b"\x02\0\0\0" + body.encode())

    def read(self, seconds):
        if self.closed or not select.select([self.process.stdout], [], [], seconds)[0]:
            return False
        data = os.read(self.process.stdout.fileno(), 1 << 20)
        self.closed |= not data
        self.buffer += data
        *lines, self.buffer = self.buffer.split(b"\n")
        for line in lines:
            if line == b"closed":
                self.closed = True
            else:
                self.packet(bytes.fromhex(line.decode()))
        return True

    def packet(self, b):
        if b[0] == 1:
            self.hello = True
        elif b[0] == 4 and b[4] == 0:
            self.moves.append((struct.unpack_from("<I", b, 8)[0], b))
        elif b[0] == 4 and b[4] == 20:
            self.looks[struct.unpack_from("<I", b, 8)[0]] = b
        elif b[0] == 4 and b[4] == 1:
            values, at = [], 61
            for _ in range(b[60]):
                kind, at = b[at + 1], at + 2
                size = {1: 4, 3: 8, 4: 12, 5: 4, 9: 4, 10: 8}
                if kind == 2:
                    n = struct.unpack_from("<I", b, at)[0]
                    # The seed diary is sent like a text, but is none.
                    values.append(b[at + 4:at + 4 + n].decode(errors="replace"))
                    at += 4 + n
                else:
                    values.append(b[at:at + size[kind]])
                    at += size[kind]
            name = values[0]
            if name == "OnSetClothing":
                worn = [round(n) for v in values[1:4] for n in struct.unpack("<fff", v)]
                self.worn[struct.unpack_from("<I", b, 8)[0]] = worn
                self.skins[struct.unpack_from("<I", b, 8)[0]] = struct.unpack("<I", values[4])[0]
            elif name == "OnPlayPositioned":
                if values[1] == "audio/cash_register.wav":
                    self.tills += 1
                else:
                    (self.door_sounds if "/door_" in values[1] else self.sounds).append(values[1])
            elif name == "OnNameChanged":
                self.renames.append((struct.unpack_from("<I", b, 8)[0], values[1]))
            elif name == "OnParticleEffect":
                self.sparks.append(struct.unpack("<i", values[1])[0])
            elif name == "OnTalkBubble":
                self.bubbles.append(values[2])
            if name == "OnConsoleMessage":
                self.lines.append(values[1])
            elif name == "OnStartTrade":
                self.trading, self.offers = struct.unpack("<i", values[2])[0], {}
            elif name == "OnTradeStatus":
                slots = tuple((int(i), int(n)) for i, n in re.findall(r"add_slot\|(\d+)\|(\d+)", values[4]))
                self.offers[struct.unpack("<i", values[1])[0]] = slots, "accepted|1" in values[4]
            elif name == "OnForceTradeEnd":
                self.trading = None
            elif name == "OnTextOverlay":
                self.over.append(values[1])
            elif name == "OnSetCurrentWeather":
                self.sky = struct.unpack("<i", values[1])[0]
            elif name == "OnSetFreezeState":
                self.thawed += 1
            elif name == "OnSetPos":
                self.puts.append(struct.unpack("<ff", values[1]))
            elif name == "SetRespawnPos":
                self.home = struct.unpack("<i", values[1])[0]
            elif name == "OnSpawn":
                if "type|local" in values[1]:
                    self.own = values[1]
                fields = dict(line.split("|", 1) for line in values[1].splitlines() if "|" in line)
                self.ids[fields["name"]] = fields["netID"]
                left, top = fields["posXY"].split("|")
                self.stands[fields["name"]] = (int(float(left)) + 10) // 32, int(float(top)) // 32
            elif name == "OnDialogRequest":
                self.panels.append(values[1])
            elif name == "OnFailedToEnterWorld":
                self.failed += 1
            elif name == "OnSetBux":
                self.credits = struct.unpack("<q", values[1])[0]
        elif b[0] == 4 and b[4] == 33:
            self.pets[struct.unpack_from("<I", b, 8)[0]] = struct.unpack_from("<I", b, 52)[0]
        elif b[0] == 4 and b[4] == 31:
            who, x, y = (struct.unpack_from("<H", b, at)[0] for at in (8, 48, 52))
            self.lines_out[who] = (x, y) if b[7] == 0 else None
        elif b[0] == 4 and b[4] == 8 and not any(b[24:28]):
            # A punch without damage rolls a dice.
            self.dice[struct.unpack_from("<II", b, 48)] = b[7]
        elif b[0] == 4 and b[4] == 8:
            self.hits.append((str(struct.unpack_from("<I", b, 8)[0]), *struct.unpack_from("<I", b, 24),
                              *struct.unpack_from("<II", b, 48)))
        elif b[0] == 4 and b[4] == 14:
            what, who = struct.unpack_from("<ii", b, 8)
            count, value, x, y = struct.unpack_from("<fIff", b, 20)
            if what == -1:
                self.last += 1
                self.objects[self.last] = value, int(count), int(x), int(y)
            elif what == -3:
                self.objects[who] = value, int(count), int(x), int(y)
            else:
                self.objects.pop(value, None)
        elif b[0] == 4 and b[4] == 9:
            count = struct.unpack_from("<H", b, 65)[0]
            rows = [struct.unpack_from("<HB", b, 67 + 4 * i) for i in range(count)]
            self.bag = {item: n for item, n in rows if item}
        elif b[0] == 4 and b[4] == 15:
            place, n = struct.unpack_from("<II", b, 48), struct.unpack_from("<H", b, 12)[0]
            require(len(b) == 60 + 2 * n == 60 + struct.unpack_from("<I", b, 56)[0], "length of a lock")
            for tile in struct.unpack_from(f"<{n}H", b, 60):
                self.parents[tile % self.width, tile // self.width] = place
        elif b[0] == 4 and b[4] in (3, 12):
            # What a client animates: who, which item (18 for a break), and where.
            who, item = struct.unpack_from("<I", b, 8)[0], struct.unpack_from("<I", b, 24)[0]
            self.acts.append((b[4], who, item, *struct.unpack_from("<II", b, 48)))
        elif b[0] == 4 and b[4] == 5:
            b = self.under(struct.unpack_from("<II", b, 48), b, 64)
            place, layers = struct.unpack_from("<II", b, 48), struct.unpack_from("<HH", b, 60)
            self.tiles.append((*place, layers[0]))
            self.layers[place] = layers
            self.trees[place], self.signs[place] = self.tree(b, 64), self.sign(b, 64)
            self.doors[place] = self.door(b, 64)
            self.dice[place], self.cases[place] = self.die(b, 64), self.case(b, 64)
            self.turn(place, b, 64)
        elif b[0] == 4 and b[4] == 4:
            self.read_map(b[60:])

    def under(self, place, b, at):
        """Notes the lock that a tile is under, and takes its number out of the bytes."""
        decor = struct.unpack_from("<I", b, at)[0] & 0xFC200000
        self.decor[place] = decor
        if decor:
            b = b[:at] + struct.pack("<I", struct.unpack_from("<I", b, at)[0] & ~decor) + b[at + 4:]
        if not b[at + 2] & 2:
            self.parents.pop(place, None)
            return b
        lock = struct.unpack_from("<H", b, at + 4)[0]
        self.parents[place] = lock % self.width, lock // self.width
        return b[:at + 2] + bytes([b[at + 2] & ~2]) + b[at + 3:at + 4] + b[at + 6:]

    def turn(self, place, b, at):
        """Notes whether the switch in a tile is on."""
        on = struct.unpack_from("<I", b, at)[0] & 0x400000
        (self.on.add if on else self.on.discard)(place)

    @staticmethod
    def tree(b, at):
        """Seconds since a tree was planted and its fruit, if there is one."""
        flags, kind, age, fruit = struct.unpack_from("<IBiB", b.ljust(at + 10, b"\0"), at)
        return (age, fruit) if flags == 0x100000 and kind == 4 else None

    @staticmethod
    def sign(b, at):
        """What a sign says, if there is one."""
        flags, kind, length = struct.unpack_from("<IBH", b.ljust(at + 7, b"\0"), at)
        # A mailbox with letters is an empty sign with one more flag.
        if flags & ~0x400000 != 0x10000 or kind != 2:
            return None
        require(b[at + 7 + length:at + 11 + length] == b"\xff" * 4, "end of a sign")
        return b[at + 7:at + 7 + length].decode()

    @staticmethod
    def case(b, at):
        """The items that a display block or a shelf shows, or sign and clothes of a mannequin."""
        flags, kind = struct.unpack_from("<IB", b.ljust(at + 5, b"\0"), at)
        if flags == 0x10000 and kind == 14:
            length = struct.unpack_from("<H", b, at + 5)[0]
            text, end = b[at + 7:at + 7 + length].decode(), at + 7 + length
            require(b[end:end + 5] == b"\0" + b"\xff" * 4, "look of a mannequin")
            return text, *struct.unpack_from("<9H", b, end + 5)
        if flags & ~0x400000 == 0x10000 and kind == 24:
            item, price = struct.unpack_from("<Ii", b, at + 5)
            require(bool(flags & 0x400000) == bool(item), "flag of a machine")
            return "machine", item, price
        if flags == 0x10000 and kind == 54:
            require(b[at + 5:at + 7] == b"\0\0", "text of a box")
            return ("box",)
        if flags == 0x10000 and kind == 9:
            return "provider", struct.unpack_from("<i", b, at + 5)[0]
        if flags == 0x10000 and kind == 55:
            require(b[at + 5:at + 25] == bytes(20), "bytes of an oven")
            return ("oven",)
        if flags == 0x10000 and kind == 74:
            return ("vault",)
        if flags == 0x10000 and kind == 31:
            n = struct.unpack_from("<H", b, at + 6)[0]
            age, _, dance, state, food, water, color, ill = struct.unpack_from("<IIIBII4sI", b, at + 8 + n)
            require(state in (0, 2) and color[0] == 255, "bytes of a silkworm")
            return "worm", b[at + 8:at + 8 + n].decode(), bool(b[at + 5]), age, state == 2, food, water, tuple(color[1:]), ill
        if flags == 0x10000 and kind == 36:
            n = struct.unpack_from("<H", b, at + 5)[0]
            return "cage", b[at + 7:at + 7 + n].decode(), struct.unpack_from("<III", b, at + 7 + n)
        if flags == 0x10000 and kind == 37:
            n = struct.unpack_from("<H", b, at + 5)[0]
            count = struct.unpack_from("<I", b, at + 7 + n)[0]
            return "trainer", b[at + 7:at + 7 + n].decode(), struct.unpack_from(f"<{count}I", b, at + 11 + n)
        if flags == 0x10000 and kind == 27:
            return "forge", struct.unpack_from("<I", b, at + 5)[0]
        if flags == 0x10000 and kind == 53:
            return "tank", *struct.unpack_from("<II", b, at + 5)
        if flags == 0x10000 and kind == 32:
            n = struct.unpack_from("<I", b, at + 5)[0]
            return "sewing", struct.unpack_from(f"<{n}I", b, at + 9)
        if flags & ~0x800000 == 0x10000 and kind == 3:
            settings, owner, n = struct.unpack_from("<BII", b, at + 5)
            require(struct.unpack_from("<II", b, at + 14 + 4 * n) == (1, 0), "end of a lock")
            return "lock", bool(flags & 0x800000), n - 1, settings
        if flags & ~0x400000 == 0x10000 and kind in (40, 49, 77):
            return "sky", kind, b[at + 5:at + 4 + {40: 5, 49: 10, 77: 9}[kind]]
        places = {23: 1, 43: 4}.get(kind)
        return struct.unpack_from(f"<{places}I", b, at + 5) if flags == 0x10000 and places else None

    @staticmethod
    def die(b, at):
        """The face of a dice, counted from zero, if there is one."""
        flags, kind, face = struct.unpack_from("<IBB", b.ljust(at + 6, b"\0"), at)
        return face if flags == 0x10000 and kind == 8 else None

    @staticmethod
    def door(b, at):
        """What stands on a door and whether it is locked, if there is one."""
        flags, kind, length = struct.unpack_from("<IBH", b.ljust(at + 7, b"\0"), at)
        if flags != 0x10000 or kind != 1:
            return None
        return b[at + 7:at + 7 + length].decode(), b[at + 7 + length] == 8

    def enter(self, x, y):
        """Goes through a door, as clients ask for it."""
        header = bytearray(60)
        header[0], header[4] = 4, 7
        header[48:56] = struct.pack("<II", x, y)
        time.sleep(0.2)
        self.send(bytes(header))

    def read_map(self, b):
        n = struct.unpack_from("<H", b, 6)[0]
        at = 8 + n
        width, height, count = struct.unpack_from("<III", b, at)
        at += 17
        self.on, self.dice, self.cases, self.parents, self.width = set(), {}, {}, {}, width
        # A new map brings back the ordinary weather.
        self.sky = 0
        self.map, self.width, self.layers, self.trees, self.signs, self.doors = [], width, {}, {}, {}, {}
        for _ in range(count):
            b = self.under((len(self.map) % width, len(self.map) // width), b, at + 4)
            fg, bg, extra = struct.unpack_from("<HHI", b, at)
            self.layers[len(self.map) % width, len(self.map) // width] = fg, bg
            tree = self.trees[len(self.map) % width, len(self.map) // width] = self.tree(b, at + 4)
            sign = self.signs[len(self.map) % width, len(self.map) // width] = self.sign(b, at + 4)
            self.turn((len(self.map) % width, len(self.map) // width), b, at + 4)
            door = self.doors[len(self.map) % width, len(self.map) // width] = self.door(b, at + 4)
            die = self.dice[len(self.map) % width, len(self.map) // width] = self.die(b, at + 4)
            case = self.cases[len(self.map) % width, len(self.map) // width] = self.case(b, at + 4)
            at += (14 if tree else 15 + len(sign.encode()) if sign is not None
                   else 12 + len(door[0].encode()) if door else 10 if die is not None
                   else 34 + len(case[0].encode()) if case and len(case) == 10
                   else 17 if case and case[0] == "machine"
                   else 13 if case and case[0] in ("provider", "forge")
                   else 29 if case == ("oven",)
                   else 11 if case == ("box",) else 9 if case == ("vault",)
                   else 9 + len(case[2]) if case and case[0] == "sky"
                   else 30 + 4 * case[2] if case and case[0] == "lock"
                   else 17 if case and case[0] == "tank"
                   else 41 + len(case[1]) if case and case[0] == "worm"
                   else (23 if case[0] == "cage" else 27) + len(case[1]) if case and case[0] in ("cage", "trainer")
                   else 13 + 4 * len(case[1]) if case and case[0] == "sewing"
                   else 9 + 4 * len(case) if case else 8)
            # Clients read these bytes for a box whatever the flags say.
            require(fg not in (6286, 6288) or case == ("box",), f"box {fg} without its bytes")
            require(fg != 4618 or case == ("oven",), "oven without its bytes")
            require(fg != 4432 or case and case[0] == "tank", "tank without its bytes")
            require(fg != 872 or case and case[0] == "provider", "hen without its bytes")
            require(fg != 3548 or case and case[0] == "cage", "cage without its bytes")
            require(fg != 3554 or case and case[0] == "trainer", "trainer without its bytes")
            require(fg != 3316 or case and case[0] == "worm", "silkworm without its bytes")
            require(fg not in (3832, 5958, 10058) or case and case[0] == "sky", "machine without its bytes")
            self.map.append(fg)
        require(len(self.map) == width * height, "map size")
        n, self.last = struct.unpack_from("<II", b, at + 12)
        at, self.objects = at + 20, {}
        for _ in range(n):
            item, x, y, count, _, number = struct.unpack_from("<HffBBI", b, at)
            self.objects[number] = item, count, int(x), int(y)
            at += 16
        require(len(b) == at + 12, f"{len(b) - at} bytes after the objects")

    def wait(self, done, what, seconds=6):
        deadline = time.monotonic() + seconds
        while not done():
            left = deadline - time.monotonic()
            if left <= 0 or (self.closed and not done()):
                raise RuntimeError(f"{self.name}{' (disconnected)' if self.closed else ''}: no {what}; last lines {self.lines[-3:]}, over {self.over[-2:]}")
            self.read(min(left, 0.2))

    def join(self, world, expect=True):
        self.map, before, at = None, self.failed, len(self.lines)
        self.text(f"action|join_request\nname|{world}")
        self.wait(lambda: self.map or self.failed > before, f"answer to entering {world}")
        require(bool(self.map) == expect, f"{self.name} entering {world}: {bool(self.map)}")
        if expect:
            self.hears("^World `w.*`` entered", at)

    def leave(self):
        self.text("action|quit_to_exit")
        time.sleep(0.15)

    def type(self, line):
        # The server allows bursts of five commands, then two per second.
        time.sleep(0.25)
        self.turned = len(self.panels)
        self.text(f"action|input\n|text|{line}")

    def ask(self, line, answer, panel=False):
        """Types a line and waits for an answer that matches."""
        source = self.panels if panel else self.lines
        self.drain()
        at = len(source)
        self.type(line)
        self.wait(lambda: any(re.search(answer, s) for s in source[at:]), f"{answer!r} after {line!r}")
        return next(s for s in source[at:] if re.search(answer, s))

    def sees(self, *patterns):
        """Waits until the newest dialog matches every pattern."""
        def shown():
            return self.panels and all(re.search(p, self.panels[-1]) for p in patterns)
        try:
            self.wait(shown, f"dialog with {patterns}")
        except RuntimeError as error:
            raise RuntimeError(f"{error}; {self.panels[-1:]}") from None
        return self.panels[-1]

    def sees_new(self, act):
        """Waits for a dialog that opens because of `act`."""
        self.drain()
        shown = len(self.panels)
        act()
        self.wait(lambda: len(self.panels) > shown, "dialog")

    def press(self, button, panel=None, **fields):
        """Presses a button of the newest dialog, or of an older one."""
        panel = panel or self.panels[-1]
        listed = re.search(rf"button\|(?:small\|.*\|)?{re.escape(button)}\|", panel)
        # Clients do not name the button that they draw themselves beside the one that closes.
        drawn = button in ("write", "save", "buy", "enter", "give", "part", "remove") and re.search(r"end_dialog\|[^|]+\|[^|]*\|[^|]+\|", panel)
        require(listed or drawn, f"button {button} in {panel}")
        named = f"buttonClicked|{button}\n" if listed else ""
        token = re.search(r"end_dialog\|([^|]+)\|", panel)[1]
        typed = "".join(f"\n{k}|{v}" for k, v in fields.items())
        # Buttons type commands, which have a limit.
        time.sleep(0.5)
        self.turned = len(self.panels)
        self.text(f"action|dialog_return\ndialog_name|{token}\n{named}{typed}")

    def hears(self, pattern, at=0):
        self.wait(lambda: any(re.search(pattern, s) for s in self.lines[at:]), f"line {pattern!r}")

    def use(self, item, x, y, extra=None):
        header = bytearray(60)
        header[0], header[4] = 4, 3
        header[24:28] = struct.pack("<I", item)
        header[48:56] = struct.pack("<II", x, y)
        for offset, value in (extra or {}).items():
            header[offset:offset + 4] = struct.pack("<I", value)
        # One edit per five simulation steps.
        time.sleep(0.32)
        self.send(bytes(header))

    def wear(self, item):
        """Puts clothes on or takes them off, as a click in the bag does."""
        header = bytearray(60)
        header[0], header[4] = 4, 10
        header[24:28] = struct.pack("<I", item)
        time.sleep(0.4)
        self.send(bytes(header))

    def touch(self, number):
        header = bytearray(60)
        header[0], header[4] = 4, 11
        header[24:28] = struct.pack("<I", number)
        self.send(bytes(header))

    def at(self, x, y):
        """Numbers of everything that lies on a tile."""
        return [n for n, (_, _, px, py) in self.objects.items() if ((px + 8) // 32, (py + 8) // 32) == (x, y)]

    def gather(self, x, y):
        """Picks up what lies on a tile, which the stock client does by walking over it."""
        self.wait(lambda: self.at(x, y), f"something on {x}, {y}")
        asked = set()

        def done():
            # A second thing may be announced after the first one.
            for number in set(self.at(x, y)) - asked:
                asked.add(number)
                self.touch(number)
            return not self.at(x, y)
        self.wait(done, f"an empty tile {x}, {y}")
        self.read(0.1)
        self.wait(done, f"an empty tile {x}, {y}")

    def loot(self, x, y):
        """Picks up what a broken block left, which can be nothing, and tells what it was."""
        self.drain()
        left = {}
        for number in self.at(x, y):
            item, count = self.objects[number][:2]
            left[item] = left.get(item, 0) + count
        if left:
            self.gather(x, y)
        return left

    def crack(self, x, y):
        """Punches until a crack shows. On a busy machine two punches can come so close
        together that the server takes them for one."""
        for _ in range(5):
            seen = len(self.hits)
            self.use(FIST, x, y)
            deadline = time.monotonic() + 1
            while len(self.hits) == seen and time.monotonic() < deadline:
                self.read(0.1)
            if len(self.hits) > seen:
                return
        raise RuntimeError(f"{self.name}: no crack at {x}, {y}")

    def drain(self):
        while self.read(0.1):
            pass

    def edits(self, item, x, y, allowed, **kw):
        """Uses an item on a tile. Only the new tile or a refusal counts as an answer."""
        self.drain()
        tiles, lines = len(self.tiles), len(self.lines)
        self.use(item, x, y, **kw)
        new = (x, y, 0 if item == FIST else item)
        if allowed:
            for _ in range(self.punches - 1 if item == FIST else 0):
                require(new not in self.tiles[tiles:], "a block that broke too soon")
                self.use(item, x, y, **kw)
            self.wait(lambda: new in self.tiles[tiles:], f"tile {new}")
            if item == FIST:
                # Without an item file every block comes back.
                (self.gather if self.punches == 1 else self.loot)(x, y)
        else:
            self.hears("You may not do this in this world", lines)
            require(len(self.tiles) == tiles, "refused edit changed a tile")

    def buy(self, pack, tab=None):
        pages = []
        original = self.packet

        def watch(b):
            pages.append(b)
            original(b)
        self.packet = watch
        self.text(f"action|buy\nitem|{tab}_menu" if tab else "action|store")
        found = []

        def offered():
            found[:] = re.findall(rb"kelp_%s_[0-9a-f]{16}" % pack.encode(), b"".join(pages))
            return found
        self.wait(offered, "store page")
        before = dict(self.bag)
        self.text(f"action|buy\nitem|{found[0].decode()}")
        self.wait(lambda: self.bag != before, "purchase")
        self.packet = original

    def quit(self):
        self.process.stdin.close()
        self.process.wait(timeout=5)


def ground(player):
    """A diggable block beside the entrance and the free tile above it."""
    door = player.map.index(6)
    x, y = door % player.width, door // player.width
    for dx in (2, -2, 1, -1, 3):
        below = player.map[(y + 1) * player.width + x + dx]
        above = player.map[y * player.width + x + dx]
        if below == DIRT and above == 0:
            return x + dx, y + 1
    raise RuntimeError("no ground")


def strangers(p, other):
    """Everything that only the owner and managers may do, tried by somebody without rights."""
    for line in (f"role {other} co-owner", f"role {other} visitor", f"role {p.name} co-owner", f"remove {other}", f"ban {other}",
                 f"allow {p.name} place", f"deny {other} break", f"reset {other} break", "open", "lock", "limit 1", "show", "hide",
                 f"transfer {p.name}", "accept", "log"):
        # Five commands at once, and after that two in a second.
        time.sleep(0.5)
        p.ask("/world " + line, "insufficient access|cannot remove|only the owner|nobody offers|only managers")


def rights(a, b, c):
    a.join("HARBOR")
    x, y = ground(a)
    a.edits(FIST, x, y, True)
    a.edits(DIRT, x, y, True)
    b.join("HARBOR")
    c.join("HARBOR")
    b.edits(FIST, x, y, False)
    # Claims inside the packet do not matter, only the connection does.
    b.edits(FIST, x, y, False, extra={8: 1, 12: 0, 16: 0xFFFF_FFF0})
    b.ask("/world role Bravo builder", "insufficient access")
    b.ask("/world open", "insufficient access")
    b.ask("/world transfer Bravo", "only the owner")
    b.ask("/world accept", "nobody offers")
    b.ask("/world log", "only managers")
    strangers(b, "Charlie")
    a.ask("/world role Nobody builder", "no player with this name")
    a.ask("/world role bravo builder", "Bravo is now builder")
    b.hears("You are now builder in HARBOR")
    b.edits(FIST, x, y, True)
    b.edits(DIRT, x, y, True)
    b.ask("/world role Charlie builder", "insufficient access")
    a.ask("/world deny Bravo break", "break is denied to Bravo")
    b.edits(FIST, x, y, False)
    a.ask("/world role Bravo administrator", "administrator")
    b.ask("/world role Charlie administrator", "equal or higher")
    b.ask("/world role Charlie builder", "Charlie is now builder")
    c.edits(FIST, x, y, True)
    c.edits(DIRT, x, y, True)
    b.ask("/world hide", "insufficient access")
    # Taken away while both are inside. The next action already fails.
    a.ask("/world remove Bravo", "taken off")
    b.edits(FIST, x, y, False)
    strangers(b, "Charlie")
    a.ask("/world remove Charlie", "taken off")
    c.edits(FIST, x, y, False)
    a.ask("/world open", "Everyone may build")
    c.edits(FIST, x, y, True)
    c.edits(DIRT, x, y, True)
    # A listed visitor cannot leave the list to build in an open world.
    a.ask("/world role Bravo visitor", "Bravo is now visitor")
    b.edits(FIST, x, y, False)
    b.ask("/world remove Bravo", "rights you do not have")
    b.edits(FIST, x, y, False)
    a.ask("/world remove Bravo", "taken off")
    b.edits(FIST, x, y, True)
    b.edits(DIRT, x, y, True)
    a.ask("/world lock", "Only listed")
    c.edits(FIST, x, y, False)
    log = a.ask("/world log", "Alpha", panel=True)
    require("Bravo became administrator" in log, log)
    a.ask("/world limit 1", "saved")
    c.leave()
    c.join("HARBOR", expect=False)
    a.ask("/world limit 40", "saved")
    c.join("HARBOR")
    a.ask("/world info", "belongs to Alpha", panel=True)
    # The shared world stays open for everyone.
    c.leave()
    c.join("REEF")
    p = ground(c)
    c.edits(FIST, *p, True)
    c.edits(DIRT, *p, True)
    c.ask("/world info", "Nobody owns")
    c.ask("/world open", "no rights|insufficient")
    c.leave()
    c.join("HARBOR")
    return x, y


def chat(a, b, c):
    marks = [len(p.lines) for p in (a, b, c)]
    # A field separator makes the packet ambiguous, so it is ignored. Other markup
    # arrives as plain characters.
    b.type("sneaky|add_button")
    b.type("hello `4there <CR>")
    for p, at in zip((a, b, c), marks):
        p.hears(r"^Bravo: hello '4there \(CR\)$", at)
        require(not any("sneaky" in s for s in p.lines), "ambiguous line was delivered")
    c.ask("/ignore Bravo", "no longer read")
    at = len(c.lines)
    b.type("second line")
    a.hears("Bravo: second line")
    a.ask("/msg Charlie are you there", r"\[private\] Alpha: are you there")
    c.hears(r"\[private\] Alpha: are you there", at)
    require(not any("second line" in s for s in c.lines[at:]), "ignored player was heard")
    require(not any("are you there" in s for s in b.lines), "private line leaked")
    a.ask("/all good evening", r"\[all\] Alpha")
    b.hears(r"\[all\] Alpha: good evening")
    a.ask("/all again", "slow mode")
    a.ask("/friend Bravo", "was asked")
    b.ask("/friend Alpha", "your friend now")
    a.ask("/friends", "Bravo", panel=True)
    a.ask("/who", "Charlie", panel=True)
    a.ask("/help", "/auction", panel=True)
    a.ask("/nonsense", "unknown command")


def operators(a, b, c):
    b.ask("/report Charlie sells the same thing twice", "sent to the operators")
    b.ask("/reports", "unknown command")
    b.ask("/sanction mute Alpha 1h because", "unknown command")
    b.ask("/fill dirt 1,1 2,2", "unknown command")
    a.ask("/reports", "Bravo about Charlie: sells the same", panel=True)
    a.ask("/sanction mute Charlie 1h repeated spam", "Charlie is restricted")
    c.hears("restricted you for")
    c.ask("/all let me speak", "you are muted")
    # Leaving and entering again changes nothing.
    c.leave()
    c.join("HARBOR")
    c.type("still here")
    c.hears("you are muted")
    a.ask("/sanction trade Bravo 1h unfair trade", "Bravo is restricted")
    b.ask("/auction list", "may not trade")
    # Both appeal once. Only operators read and decide it.
    c.ask("/restrictions", r"You may not speak(.|\n)*repeated spam", panel=True)
    number = re.search(r"appeal\.(\d+)", c.panels[-1])[1]
    c.press(f"appeal.{number}")
    c.sees("Say why it should end")
    c.press("send", text="it was my brother")
    c.hears("operators will read it")
    c.ask(f"/appeal {number} once more please", "appealed against this once")
    b.ask(f"/appeal {number} this is not mine", "no such restriction")
    b.ask(f"/decide {number} lift because", "unknown command")
    b.ask("/restrictions", "You may not trade", panel=True)
    other = re.search(r"appeal\.(\d+)", b.panels[-1])[1]
    b.ask(f"/appeal {other} the trade was fair", "operators will read it")
    a.ask("/reports", f"Appeal of Charlie against {number}(.|\n)*Appeal of Bravo against {other}", panel=True)
    a.press(f"plea.{number}")
    a.sees("Charlie was told: You may not speak", "Reason of Alpha: repeated spam", "it was my brother")
    a.press("keep", reason="the same address")
    c.hears("restriction is kept: the same address")
    c.ask("/restrictions", "appeal was refused: the same address", panel=True)
    a.ask(f"/decide {number} lift because", "no open appeal")
    a.ask(f"/decide {other} lift looked at the log", f"Restriction {other} lifted")
    b.hears("restriction is lifted: looked at the log")
    b.ask("/auction list", "Dirt|No auctions", panel=True)
    b.ask("/ban Alpha because", "unknown command")
    a.ask("/ban Alpha because", "cannot sanction")


def bans(a, c, connect, login):
    """A ban ends the session at once and refuses every later login."""
    a.ask("/tempban Charlie 1h cheating", "Charlie is banned for 1h")
    c.wait(lambda: c.closed, "closed connection")
    c.process.wait(timeout=5)
    require(login("Charlie") == 0, "banned account got a ticket")
    a.ask("/ban Charlie cheating again", "banned for good")
    a.ask("/unban Charlie appeal accepted", "no longer restricted")
    c = connect("Charlie")
    c.join("HARBOR")
    return c


def bulk(a, b):
    """Operators fill rectangles, but only from their bag and with rights."""
    a.drain()
    held, seen = a.bag.get(DIRT, 0), len(b.tiles)
    a.ask("/fill dirt 2,1 3,1", "2 tiles changed")
    b.wait(lambda: {(x, 1, DIRT) for x in (2, 3)} <= set(b.tiles[seen:]), "filled tiles")
    a.wait(lambda: a.bag.get(DIRT, 0) == held - 2, "used blocks")
    a.ask("/fill dirt 0,2 40,2", "insufficient|not enough|too many")
    a.ask("/fill air 2,1 3,1", "2 tiles changed")
    a.wait(lambda: a.bag.get(DIRT, 0) == held, "returned blocks")


def market(a, b, c):
    a.buy("dirt")
    require(a.bag.get(DIRT, 0) >= 10, f"bought dirt {a.bag}")
    start = a.bag[DIRT]
    number = re.search(r"Auction (\d+) started", a.ask("/auction sell dirt 5 10 1h", "started")).group(1)
    a.wait(lambda: a.bag.get(DIRT) == start - 5, "goods set aside")
    a.ask(f"/auction bid {number} 10", "own auction")
    b.ask(f"/auction bid {number} 9", "at least 10")
    b.ask(f"/auction bid {number} 1000", "not enough money")
    b.ask(f"/auction bid {number} 10", "You lead")
    b.wait(lambda: b.credits == 90, "credits in escrow")
    c.ask(f"/auction bid {number} 20", "You lead")
    b.hears("You were outbid")
    b.wait(lambda: b.credits == 100, "refund")
    a.ask(f"/auction cancel {number}", "already bid")
    b.ask(f"/auction cancel {number}", "not your auction")
    b.ask("/auction list", f"{number}: 5 Dirt", panel=True)

    offer = re.search(r"Offer (\d+) is listed", a.ask("/offer sell dirt 2 6 1", "listed")).group(1)
    b.drain()
    held = b.bag.get(DIRT, 0)
    b.ask(f"/offer buy {offer} 7 1", "offer has changed")
    b.ask(f"/offer buy {offer} 1 1", "Bought 1")
    b.wait(lambda: b.bag.get(DIRT, 0) == held + 2 and b.credits == 94, "bought goods")
    a.hears("were sold")
    a.ask(f"/offer close {offer}", "closed")

    a.ask("/trade with Bravo", "invited")
    b.hears("Alpha`` wants to trade")
    b.ask("/trade with Alpha", "Trading with Alpha")
    a.ask("/trade give 1 0 0", "accept 1")
    b.ask("/trade give 0 0 4", "accept 2")
    a.ask("/trade accept 1", "offer has changed")
    a.ask("/trade accept 2", "waiting for other")
    b.drain()
    held = b.bag.get(DIRT, 0)
    b.ask("/trade accept 2", "Trade complete")
    b.wait(lambda: b.credits == 90 and b.bag.get(DIRT, 0) == held + 1, "traded goods")
    a.hears("Trade complete")
    movement(a, b)
    cards(a, b)
    # Ends by itself while everyone is online.
    short = re.search(r"Auction (\d+)", a.ask("/auction sell dirt 1 3 10s", "started")).group(1)
    a.drain()
    held = a.bag[DIRT]
    a.wait(lambda: any("Nobody bid" in s for s in a.lines), f"end of auction {short}", 16)
    a.wait(lambda: a.bag.get(DIRT) == held + 1, "goods returned")
    return number


def aside(player, *watchers):
    """Walks three tiles away from the door, out of which everybody comes."""
    x, y = map(int, re.search(r"posXY\|(\d+)\|(\d+)", player.own).groups())
    for n in range(1, 9):
        frame = bytearray(61)
        frame[0] = 4
        frame[16:20] = struct.pack("<I", 0x20)
        frame[28:44] = struct.pack("<ffff", x + 12 * n, y, 250.0, 0.0)
        player.send(bytes(frame))
        time.sleep(0.06)
    for p in (player, *watchers):
        p.stands[player.name] = (x + 96 + 10) // 32, y // 32


def movement(a, b):
    """What the other player sees when one moves, and what the server refuses."""
    me, spot = int(a.ids[a.name]), re.search(r"posXY\|(\d+)\|(\d+)", a.own)
    x, y = float(spot[1]), float(spot[2])
    require(me in a.looks and me in b.looks, "an avatar without skin and abilities")

    def step(to, state, speed, high=0.0):
        frame = bytearray(61)
        frame[0] = 4
        frame[16:20] = struct.pack("<I", state)
        frame[28:44] = struct.pack("<ffff", to, y + high, speed, 0.0)
        a.send(bytes(frame))
    a.drain(), b.drain()
    a.moves, b.moves, a.puts = [], [], []
    # Eight tiles in a second, twice in one step, then a stop.
    for n in range(1, 21):
        step(x + 12 * n, 0x20, 250.0)
        step(x + 12 * n + 1, 0x20, 250.0)
        time.sleep(0.05)
    x += 244
    step(x, 0x30, 0.0)
    b.wait(lambda: b.moves and struct.unpack_from("<f", b.moves[-1][1], 28)[0] == x, "last position")
    a.drain()
    require(len(b.moves) == 41, f"{len(b.moves)} of 41 movements arrived")
    require({who for who, _ in b.moves} == {me}, "movement of somebody else")
    state, speed = (struct.unpack_from(f, b.moves[-1][1], o)[0] for f, o in (("<I", 16), ("<f", 36)))
    require((state, speed) == (0x30, 0.0), f"stop shown as {state:#x} {speed}")
    require(struct.unpack_from("<f", b.moves[0][1], 36)[0] == 250.0, "speed is missing")
    require(not a.moves and not a.puts, "a player was moved by the server")
    # Too far, and into the ground. Both are answered with the true place.
    for to, high in ((x + 640, 0.0), (x, 64.0)):
        time.sleep(1)
        b.moves, a.puts = [], []
        step(to, 0x20, 250.0, high)
        a.wait(lambda: a.puts, "correction")
        require(a.puts[-1] == (x, y), f"put to {a.puts[-1]}, not {(x, y)}")
        b.drain()
        require(not b.moves, "a refused movement was shown")
    # Nobody is stuck afterwards.
    step(x - 32, 0x20, -250.0)
    b.wait(lambda: b.moves, "movement after a correction")
    print("Movement: state, speed, stops, corrections and no echo passed.")


def cards(a, b):
    """A trade in the client's own window, as a player uses it."""
    me, you = int(a.ids["Alpha"]), int(a.ids["Bravo"])
    a.text(f"action|wrench\n|netid|{you}")
    other = a.sees("Bravo", "Trade", "Remove as friend")
    require("Dirt" not in other and "gems" not in other, "private things in a profile")
    b.type("/profile")
    b.sees("add_player_info", "gems", "gui_wrench_wardrobe")
    b.press("wardrobe")
    b.sees("Wardrobe", "not been brought")
    b.press("back")
    b.sees("add_player_info")
    b.press("worlds")
    b.sees("HARBOR")

    def offers(player, mine, theirs):
        """Items and the accept button of both sides, as one player sees them."""
        want = {(me if player is a else you): mine, (you if player is a else me): theirs}
        player.wait(lambda: all(player.offers.get(k) == v for k, v in want.items()),
                    f"offers {want}, not {player.offers}")

    def asked(player, item):
        """Clicks an item of the bag and waits for the question how many."""
        shown = len(player.panels)
        player.text(f"action|mod_trade\n|itemID|{item}")
        player.wait(lambda: len(player.panels) > shown and "Trade how many" in player.panels[-1], "amount")

    def add(player, item, count):
        if player.bag[item] == 1:
            player.text(f"action|mod_trade\n|itemID|{item}")
        else:
            asked(player, item)
            player.press("give", count=count)

    def accept(player, yes=1):
        player.text(f"action|trade_accept\n|status|{yes}")
    # The window opens for the one who asks, and an offer can be made before the other comes.
    a.press("trade")
    a.wait(lambda: a.trading == you, "trade window")
    b.hears("Alpha`` wants to trade")
    add(a, DIRT, 1)
    a.wait(lambda: a.offers.get(me) == (((DIRT, 1),), False), "an early offer")
    b.type("/trade Alpha")
    b.wait(lambda: b.trading == me, "trade window")
    offers(b, ((), False), (((DIRT, 1),), False))
    # More than there is, tools, and things nobody has.
    asked(a, DIRT)
    a.press("give", count=100000)
    a.sees("Trade how many", "`4")
    a.text(f"action|mod_trade\n|itemID|{FIST}")
    a.wait(lambda: any("sorry if you lost" in t for t in a.over), "refusal of a tool")
    a.text("action|mod_trade\n|itemID|9999")
    # Accepting counts only for what was shown.
    accept(b)
    a.wait(lambda: a.offers.get(you) == ((), True), "the other side has accepted")
    a.over.clear()
    add(a, DIRT, 2)
    b.wait(lambda: "The deal has changed" in b.over, "change")
    offers(b, ((), False), (((DIRT, 2),), False))
    offers(a, (((DIRT, 2),), False), ((), False))
    held, before = b.bag.get(DIRT, 0), a.bag.get(DIRT, 0)
    accept(a)
    b.wait(lambda: b.offers.get(me) == (((DIRT, 2),), True), "the other side has accepted")
    accept(a, 0)
    # Their packets arrive in any order, so wait until the withdrawal is seen.
    offers(b, ((), False), (((DIRT, 2),), False))
    accept(b)
    a.wait(lambda: a.offers.get(you) == ((), True), "the other side has accepted")
    require(a.trading == you, "a withdrawn acceptance counted")
    accept(a)
    for player in (a, b):
        player.wait(lambda: player.trading is None, "the window to close")
    two = r"\(`w2``\) Dirt"
    final = a.sees("Trade Confirmation", two, "SCAM WARNING")
    b.sees("Trade Confirmation", two)
    a.press("confirm")
    b.hears("waiting for you")
    a.press("confirm", final)
    b.press("confirm")
    b.wait(lambda: b.bag.get(DIRT, 0) == held + 2, "traded blocks")
    a.wait(lambda: a.bag.get(DIRT, 0) == before - 2, "given blocks")
    for player in (a, b):
        player.hears("Trade complete")
        player.hears("Alpha traded 2 Dirt to Bravo")
    b.sees_new(lambda: b.text("action|friends"))
    b.sees_new(lambda: b.press("trades"))
    b.sees("Bravo's Trade History", "Traded nothing to Alpha for 2 Dirt")
    # Taken back, canceled, and refused at the last question.
    time.sleep(1)
    a.type("/trade Bravo")
    a.wait(lambda: a.trading == you, "trade window")
    b.type("/trade Alpha")
    b.wait(lambda: b.trading == me, "trade window")
    add(b, DIRT, 2)
    offers(a, ((), False), (((DIRT, 2),), False))
    b.text(f"action|rem_trade\n|itemID|{DIRT}")
    offers(a, ((), False), ((), False))
    a.text("action|trade_cancel")
    b.wait(lambda: b.trading is None and "Alpha has canceled the trade" in b.over, "cancellation")
    for close in (True, False):
        time.sleep(0.6)
        b.type("/trade Alpha")
        a.type("/trade Bravo")
        for player, them in ((a, you), (b, me)):
            player.wait(lambda: player.trading == them, "trade window")
        add(b, DIRT, 2)
        offers(a, ((), False), (((DIRT, 2),), False))
        shown = len(a.panels), len(b.panels)
        accept(b)
        accept(a)
        for player, before_it in zip((a, b), shown):
            player.wait(lambda: len(player.panels) > before_it, "the last question")
            player.sees("Trade Confirmation", two)
        a.press("confirm")
        if close:
            token = re.search(r"end_dialog\|([^|]+)\|", b.panels[-1])[1]
            b.text(f"action|dialog_return\ndialog_name|{token}\n")
            a.wait(lambda: "Bravo has canceled the trade" in a.over, "refusal at the end")
            require(a.bag.get(DIRT, 0) == before - 2, "goods of a refused trade")
        else:
            b.press("confirm")
            a.wait(lambda: a.bag.get(DIRT, 0) == before, "blocks returned")
    # A player who leaves the world ends the trade for both.
    time.sleep(1)
    a.type("/trade Bravo")
    b.type("/trade Alpha")
    a.wait(lambda: a.trading == you, "trade window")
    b.wait(lambda: b.trading == me, "trade window")
    world = "HARBOR"
    b.leave()
    a.wait(lambda: a.trading is None and any("left" in t for t in a.over), "end of the trade")
    b.join(world)
    print("Trade: window, early offers, refusals, changes, last question, cancel and leaving passed.")


def menus(a, b, c):
    """The pages behind /menu, and the commands every player expects."""
    def opens(player, *patterns):
        # Titles repeat the label of the button, so the old page would match too.
        player.wait(lambda: len(player.panels) > player.turned, f"page with {patterns}")
        return player.sees(*patterns)
    a.type("/profile")
    opens(a, "Current world: .*HARBOR", "3.* people")
    require("Kelp menu" not in a.panels[-1], "the old menu")
    a.ask("/menu", "[Uu]nknown")
    require(not any("Community" in s for s in a.lines), "something the operator has not set up")
    a.type("/who")
    opens(a, "Players here", "Alpha, you", "Charlie")
    a.press("back")
    opens(a, "Current world")
    # A friend, through names that are looked up beside the simulation.
    require("Friends" not in a.panels[-1], "friends in the profile")
    a.text("action|friends")
    opens(a, "Social Portal", "Show Friends")
    a.press("friends")
    opens(a, "1 of 1 Friends Online", "Bravo")
    a.press("row.0")
    opens(a, "is `2online`` now, but has not made their location public")
    a.press("message")
    opens(a, "Message to Bravo")
    old, at = a.panels[-1], len(b.lines)
    a.press("send", text="see you at the {text} dock")
    b.hears(r"\[private\] Alpha: see you at the \{text\} dock", at)
    # The same page answered twice counts once.
    a.press("send", old, text="a second time")
    b.ask("/r on my way", r"\[private\] Bravo: on my way")
    a.hears(r"\[private\] Bravo: on my way")
    require(not any("a second time" in s for s in b.lines), "a used page counted")
    a.ask("/me waves", r"^\* Alpha waves$")
    b.hears(r"^\* Alpha waves$")
    # Settings and members, with what is stored afterwards.
    a.type("/world info")
    opens(a, "belongs to Alpha, locked", "Your role: owner")
    a.press("members")
    opens(a, "Nobody but the owner yet")
    a.press("builder", player="Charlie")
    a.hears("Charlie is now builder")
    a.type("/world info")
    opens(a, "belongs to Alpha")
    a.press("members")
    opens(a, "Charlie: builder")
    a.press("row.0")
    opens(a, "Role: builder", "Make visitor")
    a.press("rights")
    opens(a, "break: yes", "settings: no")
    a.press("break")
    a.hears("break is denied to Charlie")
    a.ask("/world remove Charlie", "taken off")
    b.type("/world info")
    opens(b, "Your role: visitor")
    require("button|members|" not in b.panels[-1], "members for a visitor")
    # A bid and a purchase with the numbers of the page.
    number = re.search(r"Auction (\d+)", a.ask("/auction sell dirt 1 5 1h", "started")).group(1)
    a.type("/market")
    opens(a, "Market", "Gems")
    a.press("newoffer")
    row = re.search(r"button\|(row\.\d)\|[^\n]*Dirt, you have", opens(a, "What do you want to sell"))[1]
    a.press(row)
    opens(a, "How many together")
    a.press("sell", count=1, price=3, packs=1)
    a.hears(r"Offer \d+ is listed")
    # Clients hear of their balance when it changes. Everybody starts with 100.
    before = 100 if b.credits is None else b.credits
    b.type("/offer list")
    row = re.search(r"button\|(row\.\d)\|[^\n]*1 Dirt for 3 gems", opens(b, "1 Dirt for 3 gems"))[1]
    b.press(row)
    opens(b, "How many packs")
    b.press("buy", packs=2)
    opens(b, "How many packs", "`4")
    b.press("buy", packs=1)
    b.hears("Bought 1 packs")
    b.wait(lambda: b.credits == before - 3, "paid offer")
    b.type("/auction list")
    row = re.search(rf"button\|(row\.\d)\|[^\n]*{number}: 1 Dirt", opens(b, f"{number}: 1 Dirt"))[1]
    b.press(row)
    opens(b, "Your bid")
    b.press("bid", gems=6)
    b.hears(f"You lead auction {number} with 6")
    c.ask(f"/auction bid {number} 7", "You lead")
    b.wait(lambda: b.credits == before - 3, "returned bid")
    print("Menus: pages, names, messages, members, rights, offers and bids passed.")
    essentials(a, b, c)
    return number


def essentials(a, b, c):
    """Home, travel, and moving or banning players in one's own world."""
    a.ask("/time", r"It is \d\d:\d\d WIB")
    a.ask("/stats", "3 players in 1 worlds")
    c.ask("/home", "no home yet")
    c.ask("/kick Alpha", "no rights|insufficient|not")
    a.ask("/kick Alpha", "that is you")
    a.ask("/pull Nobody", "not here")
    entrance = re.search(r"posXY\|(\d+)\|(\d+)", c.own)
    for player in (a, b, c):
        player.drain()
        player.puts = []
    a.ask("/pull Charlie", "You pulled Charlie")
    c.wait(lambda: c.puts, "place beside Alpha")
    c.hears("Alpha pulled you")
    b.wait(lambda: c.puts[-1] in b.puts, "the pull for others")
    a.ask("/kick charlie", "Charlie is at the entrance")
    c.wait(lambda: len(c.puts) == 2, "entrance")
    require(entrance, "a first place")
    c.ask("/sethome", "Checkpoint saved")
    time.sleep(1)
    c.puts = []
    c.type("/respawn")
    c.wait(lambda: c.puts, "safe ground")
    # Typing errors neither create a world nor end the visit.
    c.ask("/warp NOSUCHWORLD", "no such world")
    c.ask("/warp HARBOR", "already there")
    c.ask("/warp not-a-name", "letters and digits")
    c.map, at = None, len(c.lines)
    c.type("/warp reef")
    c.wait(lambda: c.map, "map of the next world")
    c.hears("^World `w.*`` entered", at)
    c.ask("/world info", "Nobody owns")
    a.type("/who")
    require("Charlie" not in a.sees("Players here"), "a player who has left")
    p = ground(c)
    # What was dug up may be lost.
    c.buy("dirt")
    c.edits(FIST, *p, True)
    c.edits(DIRT, *p, True)
    c.ask("/home", r"wait 1?\d more seconds")
    time.sleep(15)
    c.map = None
    c.type("/home")
    c.wait(lambda: c.map, "map of the home world")
    a.type("/who")
    a.sees("Players here", "Charlie")
    # Banned from one world, and only from that one.
    a.ask("/world ban Charlie", "can no longer enter HARBOR")
    c.hears("You were banned from HARBOR")
    c.join("HARBOR", expect=False)
    c.join("REEF")
    c.ask("/home", "cannot enter this world|wait")
    c.leave()
    a.ask("/world remove Charlie", "taken off")
    c.join("HARBOR")
    print("Essentials: private answers, home, warp, pull, kick and world bans passed.")


# Seconds of a day in the life of a silkworm here.
WORM_DAY = 20


# What a server has to know before it makes the cove.
COVE = {442: ("Sand", 17, 1, 0, 0), 1104: ("Foliage", 17, 0, 0, 0), 832: ("Coral", 17, 1, 0, 0), 22: ("Daisy", 17, 0, 0, 0),
        3564: ("Cave Dirt", 17, 1, 0, 0), 3566: ("Cave Column", 17, 0, 0, 0), 3570: ("Stalactite", 6, 1, 0, 0), 696: ("Torch", 12, 0, 0, 0),
        1308: ("Climbing Vine", 14, 2, 0, 0), 3572: ("Cave Platform", 14, 2, 0, 0), 606: ("Barrel", 17, 1, 0, 0), 596: ("Treasure Chest", 32, 4, 0, 0),
        1528: ("Sunken Anchor", 17, 0, 0, 0), 1530: ("Giant Clam", 32, 4, 0, 0), 1238: ("Cobweb", 17, 0, 0, 0), 846: ("Seaweed", 17, 0, 0, 0)}


def item_file(mixes={17: (3, 3)}, more={}):
    """A small item file of version 27: blocks with seeds, clothes and things to leave out."""
    source = Path(__file__).resolve().parent.parent / "src/listener/blocks.rs"
    rows = re.findall(r'^    b\((\d+), "\w+", "([^"]+)", (\w+)', source.read_text(), re.M)
    require(len(rows) > 40, "block table")
    # Action and collision. More blocks than the table has, one of them not for players.
    kinds = {"Solid": (17, 1), "Decor": (17, 0), "Platform": (14, 2), "Wall": (18, 0)}
    items = {int(n): (name, *kinds[kind], 0, 0) for n, name, kind in rows}
    items |= {2: ("Dirt", 17, 1, 0, 0), 10: ("Rock", 17, 1, 0, 0), 482: ("Big Arrow", 17, 0, 0, 0),
              20: ("Sign", 10, 0, 0, 0), 1684: ("Path Marker", 10, 0, 0, 0),
              12: ("Door", 2, 0, 0, 0), 762: ("Password Door", 2, 0, 0, 0), 1682: ("Gateway To Adventure", 2, 0, 0, 0), 546: ("Blue Portal", 26, 0, 0, 0),
              656: ("Mailbox", 33, 0, 0, 0), 658: ("Bulletin Board", 34, 0, 0, 0), 660: ("Letter", 34, 0, 0, 0),
              162: ("Death Spikes", 6, 1, 0, 0), 410: ("Checkpoint", 27, 0, 0, 0),
              456: ("Dice Block", 36, 1, 0, 0), 1300: ("Roshambo Block", 36, 1, 0, 0),
              1452: ("Donation Box", 47, 1, 0, 0), 2946: ("Display Block", 61, 1, 0, 0), 3794: ("Display Shelf", 83, 2, 0, 0),
              1420: ("Mannequin", 49, 0, 0, 0), 2978: ("Vending Machine", 62, 0, 0, 0), 9268: ("DigiVend Machine", 62, 0, 0, 0),
              6286: ("Storage Box Xtreme - Level 1", 97, 1, 0, 0), 6288: ("Storage Box Xtreme - Level 2", 97, 1, 0, 0),
              872: ("Chicken", 38, 0, 0, 0), 874: ("Egg", 8, 0, 0, 0),
              4618: ("Home Oven", 98, 0, 0, 0), 5416: ("Gingerbread Dough", 37, 1, 0, 0), 4610: ("Baking Chocolate", 37, 0, 0, 0),
              5376: ("Chocolate Sprinkles Block", 17, 1, 0, 4), 3836: ("Honey", 8, 0, 0, 0), 4572: ("Sugar", 37, 0, 0, 0),
              5414: ("Gingerbread Man", 20, 1, 0, 0), 5452: ("Gingerbread Cookie", 8, 0, 0, 0),
              932: ("Weather Machine - Sunny", 41, 0, 0, 0), 934: ("Weather Machine - Night", 41, 0, 0, 0),
              936: ("Weather Machine - Staff", 41, 0, 0, 0x80),
              202: ("Small Lock", 3, 1, 0, 0), 242: ("World Lock", 3, 1, 0, 0), 1796: ("Diamond Lock", 3, 1, 0, 0),
              3354: ("Sewing Machine", 73, 0, 0, 0), 3888: ("Sheep", 38, 0, 0, 0), 3890: ("Wool", 8, 1, 0, 0),
              3336: ("Silk Bolt - Red", 8, 1, 0, 0), 3344: ("Silk Bolt - White", 8, 1, 0, 0), 3892: ("Wool Bolt", 8, 1, 0, 0),
              3358: ("Patchwork Mess", 20, 1, 8, 0), 3360: ("Silk Vest - Red", 20, 1, 1, 0),
              912: ("Laboratory", 39, 4, 0, 0), 1358: ("Candy Cane Block", 17, 1, 0, 0), 5374: ("Chocolate Swirl Block", 17, 1, 0, 0), 954: ("Sugar Cane", 17, 0, 0, 0),
              4430: ("Chemsynth Processor", 95, 1, 0, 0), 4432: ("Chemsynth Tank", 96, 1, 0, 0), 4440: ("Chemsynth Solvent", 8, 0, 0, 0), 4444: ("Synthetic Chemical", 37, 0, 0, 0),
              # Blocks here, so that the store has them and the test needs no stations.
              914: ("Chemical G", 17, 0, 0, 0), 916: ("Chemical R", 17, 0, 0, 0), 918: ("Chemical P", 17, 0, 0, 0), 920: ("Chemical B", 17, 0, 0, 0), 924: ("Chemical Y", 17, 0, 0, 0),
              3194: ("Forge", 66, 0, 0, 0), 3176: ("Anvil", 17, 0, 0, 0), 3178: ("Blacksmith's Apron", 20, 1, 8, 0),
              3196: ("Nuclear Fuel", 8, 1, 0, 0), 3180: ("Crystal Smithing Tools", 37, 1, 0, 0), 3744: ("Shark-Tooth Necklace", 20, 1, 8, 0),
              # A block here as well, because it is hidden in sand and nobody can wait for that.
              3762: ("Shark Tooth", 17, 0, 0, 0),
              3316: ("Silkworm", 72, 0, 0, 0), 782: ("Antidote", 8, 0, 0, 0), 3410: ("Silkworm Toy", 8, 0, 0, 0), 3406: ("Sweet Lollipop", 8, 0, 0, 0), 1662: ("Spike Juice", 8, 0, 0, 0),
              2798: ("Well", 38, 0, 0, 0), 822: ("Water Bucket", 8, 0, 0, 0), 3320: ("Silk Thread - Green", 8, 1, 0, 0), 3328: ("Silk Thread - Grey", 8, 1, 0, 0),
              3338: ("Silk Bolt - Green", 8, 1, 0, 0), 3634: ("Leashed Silkworm - Green", 20, 1, 5, 0),
              # A block here, because sewing one needs a high level.
              3628: ("Silkworm Leash", 17, 0, 0, 0),
              528: ("Lucky Clover", 8, 0, 0, 0), 752: ("Flipping Coin", 8, 0, 0, 0), 1368: ("Snowball", 8, 0, 0, 0), 384: ("Valentine", 8, 0, 0, 0),
              3064: ("Water Balloon", 8, 0, 0, 0), 3742: ("Spray Tan", 8, 0, 0, 0), 1488: ("Experience Potion", 8, 0, 0, 0),
              3494: ("Paintbrush", 20, 1, 5, 0), 3478: ("Paint Bucket - Red", 8, 0, 0, 0), 3492: ("Paint Bucket - Varnish", 8, 0, 0, 0), 1866: ("Block Glue", 8, 0, 0, 0),
              2966: ("Enchanted Spatula", 8, 0, 0, 0), 3062: ("Pocket Lighter", 8, 0, 0, 0), 228: ("Grow Spray Fertilizer", 8, 0, 0, 0),
              230: ("Bathtub", 11, 0, 0, 0), 5468: ("Bathroom Mirror", 21, 0, 0, 0), 3822: ("Red Hair Dye", 8, 0, 0, 0), 3830: ("Shampoo", 8, 0, 0, 0), 5458: ("Red Eye Drops", 8, 0, 0, 0),
              2912: ("Fishing Rod", 20, 1, 5, 0), 2914: ("Wiggly Worm", 8, 0, 0, 0), 3034: ("Mahi Mahi", 64, 0, 0, 0),
              3548: ("Battle Pet Cage", 77, 0, 0, 0), 3554: ("Pet Trainer", 78, 0, 0, 0), 3676: ("Pet Trainer Whistle", 8, 0, 0, 0), 3552: ("Battle Leash", 20, 1, 5, 0),
              3672: ("Pet Trainer Medal", 20, 1, 8, 0), 3674: ("Whale Block", 17, 1, 0, 0),
              1552: ("Pet Bunny", 20, 1, 5, 0), 3216: ("Moose Cap", 20, 1, 0, 0), 1742: ("Puppy Leash", 20, 1, 5, 0),
              2762: ("Pineapple Kite", 20, 1, 5, 0), 1540: ("Mid-Pacific Owl", 20, 1, 5, 0), 876: ("Chick Leash", 20, 1, 5, 0),
              3832: ("Rain Machine - Stuff", 89, 0, 0, 0), 5958: ("Epoch Machine", 89, 0, 0, 0),
              10058: ("Infinity Machine", 134, 0, 0, 0),
              3260: ("Steam Tubes", 69, 1, 0, 0), 3270: ("Steam Stomper", 17, 0, 0, 0), 3286: ("Steam Door", 31, 4, 0, 0), 3770: ("Steam Lamp", 17, 0, 0, 0), 3772: ("Steam Spikes", 45, 9, 0, 0),
              598: ("Dragon Gate", 31, 4, 0, 0), 696: ("Torch", 12, 0, 0, 0),
              600: ("Staff Block", 17, 1, 0, 0x04), 602: ("`2[C]`w Made Up", 17, 1, 0, 0)}
    items |= more
    # Only dirt and rock are lost. The others come back, so that nothing here depends on chance.
    items = {n: (*rest, bits if n in (DIRT, ROCK) else bits | 2) for n, (*rest, bits) in items.items()}
    items |= {n + 1: (name + " Seed", 19, 0, 0, 0) for n, (name, *_) in items.items()}
    items |= {48: ("Jeans", 20, 1, 2, 0), 98: ("Pickaxe", 20, 1, 5, 0), 156: ("Fairy Wings", 20, 1, 6, 0), 1542: ("Battle Trout", 20, 1, 5, 0), 700: ("Private Hat", 20, 1, 0, 0x80)}
    key, out = b"PBG892FXX982ABC*", bytearray(struct.pack("<hi", 27, len(items)))
    for n, (name, action, collision, slot, bits) in sorted(items.items()):
        # An arrow has two sides.
        out += struct.pack("<iBBBBH", n, int(n == 482), bits, action, 0, len(name))
        out += bytes(c ^ key[(i + n) % 16] for i, c in enumerate(name.encode()))
        # A laboratory takes ten punches, because each one opens or closes it. Anything else takes
        # three punches, eight seconds until it heals, a rarity of one. Trees and hens take four
        # seconds, and two seeds of dirt make one of grass. Texts are empty.
        seed = action == 19
        # Grass is rare, so that its tree has up to 50 gems.
        weather = {932: 4, 934: 2, 936: 88, 3832: 29, 5958: 400}.get(n, 0)
        rarity = 200 if n == 17 else 999 if weather or n in (3358, 3360, 3178, 3744, 3634, 3494, 528, 752, 1368, 384, 3742, 1488, 3672, 3674) else 1
        out += bytes(15) + struct.pack("<BBiBh", collision, 60 if n == 912 else 18, 8, slot, rarity) + bytes(1 + 2 + 4) + struct.pack("<i", weather) + bytes(8 + 16)
        out += struct.pack("<i", 4 * (seed or n in (872, 2798, 3888))) + bytes(4 + 6 + 80 + 2 + 46 + 4 + 19)
        words = b"Yep, it's `2dirt``." if n == DIRT else b""
        out += struct.pack("<H", len(words)) + words
        out += struct.pack("<hh", *mixes.get(n, (0, 0))) + bytes(1 + 2 + 5 + 2)
    return bytes(out)


def blocks(a, b, c):
    """Buys, places and breaks blocks and walls. Alpha owns the world, Bravo watches."""
    wood, wall, platform = 100, 52, 102
    for pack, tab in (("wood_block", "locks"), ("wooden_background", "bigitems"),
                      ("wooden_platform", "bigitems")):
        # The store opens twice a second at most.
        time.sleep(0.6)
        a.buy(pack, tab)
    require([a.bag.get(i) for i in (wood, wall, platform)] == [10] * 3, f"bag {a.bag}")
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    require(a.layers[x, y] == (0, 0), f"no free tile, {a.layers[x, y]}")

    def step(item, *layers):
        a.use(item, x, y)
        for p in (a, b):
            p.wait(lambda: p.layers[x, y] == layers, f"{layers} after {item}")
    step(wall, 0, wall)
    step(wood, wood, wall)
    # Both layers are taken now.
    at = len(a.lines)
    a.use(platform, x, y)
    a.hears("already here", at)
    a.use(wall, x, y)
    a.wait(lambda: sum("already here" in s for s in a.lines[at:]) == 2, "second refusal")
    # Others may not break it, and somebody who enters later sees both layers.
    at = len(b.lines)
    b.use(FIST, x, y)
    b.hears("You may not do this in this world", at)
    c.leave()
    c.join("HARBOR")
    require(c.layers[x, y] == (wood, wall), f"map shows {c.layers[x, y]}")

    def dig(*layers):
        """Two punches only leave cracks that both see, the third one breaks."""
        before = a.layers[x, y]
        for p in (a, b):
            p.drain()
            p.hits = []
        for n in (1, 2):
            a.use(FIST, x, y)
            for p in (a, b):
                p.wait(lambda: len(p.hits) == n, f"crack {n}")
        for p in (a, b):
            require(p.hits == [(a.ids["Alpha"], 6, x, y)] * 2, f"cracks {p.hits}")
            require(p.layers[x, y] == before, "a block that broke too soon")
        step(FIST, *layers)
        require(len(a.hits) == 2, "a crack in a broken block")
        a.gather(x, y)
    require(not b.hits, "a crack from someone without rights")
    dig(0, wall)
    dig(0, 0)
    step(platform, platform, 0)
    # Damage heals eight seconds after the last punch.
    for _ in range(2):
        a.use(FIST, x, y)
    a.drain()
    time.sleep(8.5)
    dig(0, 0)
    a.wait(lambda: [a.bag.get(i) for i in (wood, wall, platform)] == [10] * 3, "everything back")
    print("Blocks: store, both layers, cracks, healing, refusals, rights, later visitors and return passed.")


NOTE = "Meet at `4the pier<CR>" + "y" * 200


def about(a, b):
    """Status, titles and the notebook, before a crash."""
    me = int(b.ids["Alpha"])
    a.ask("/status away", "You are away now")
    b.ask("/friends", r"Alpha \(away\)", panel=True)
    b.drain()
    b.sees_new(lambda: b.text(f"action|wrench\n|netid|{me}"))
    b.sees("Status", "away")
    a.ask("/status asleep", "one of|must be|expected")
    a.sees_new(lambda: a.type("/profile"))
    a.sees("online_status_2yellow")
    a.sees_new(lambda: a.press("status"))
    a.sees("Now: .*Away")
    a.press("busy")
    a.hears("You are busy now")
    # Favorite worlds. Adding and removing twice changes nothing more.
    a.ask("/favorites", "There are none yet", panel=True)
    a.press("keep")
    a.hears("HARBOR is a favorite now")
    a.ask("/favorite add harbor", "HARBOR is a favorite already")
    a.ask("/favorite add REEF", "REEF is a favorite now")
    a.ask("/favorite add NOSUCHWORLD", "no such world")
    a.ask("/favorite remove KELP", "KELP is not a favorite")
    a.ask("/favorites", r"HARBOR, \d inside(.|\n)*REEF, 0 inside", panel=True)
    a.press("off.1")
    a.hears("REEF is no favorite any more")
    a.ask("/favorite remove REEF", "REEF is not a favorite")
    # Nobody in this test has the level for a title.
    a.ask("/title", "from level 125, you have", panel=True)
    a.ask("/title badge", "have not earned this title")
    a.ask("/notes", "Nothing is written here", panel=True)
    a.sees_new(lambda: a.press("page.3"))
    a.sees_new(lambda: a.press("edit"))
    a.sees("add_text_box_input", "Page 4")
    # The sign between fields cannot be part of one. The form stays open.
    a.sees_new(lambda: a.press("save", note="add_button|x|"))
    a.sees("add_text_box_input", "Page 4")
    a.sees_new(lambda: a.press("save", note=NOTE))
    a.sees("Page 4 of 5", "Meet at", "y{200}")
    require("`4the" not in a.panels[-1] and "CR" not in a.panels[-1], "markup from a note")
    b.ask("/notes", "Nothing is written here", panel=True)


def remembered(a, b):
    require("REEF" not in a.ask("/favorites", r"HARBOR, \d inside", panel=True), "a favorite that was removed")
    b.ask("/friends", r"Alpha \(busy\)", panel=True)
    a.ask("/notes", "Page 1 of 5", panel=True)
    a.sees_new(lambda: a.press("page.3"))
    a.sees("Meet at", "y{200}")
    a.ask("/status online", "You are online now")


def standing(player):
    """Experience of a player in the first level, from the player menu."""
    shown = len(player.panels)
    player.type("/profile")
    player.wait(lambda: len(player.panels) > shown, "player menu")
    return int(re.search(r"add_player_info\|`w\w+``\|1\|(\d+)\|150\|", player.panels[-1])[1])


def farming(a, b, c):
    """Seeds from blocks, planting, mixing, growth and harvest. Alpha owns the world."""
    dirt_seed, grass, grass_seed = 3, 16, 17
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1

    def step(item, front, times=1):
        for _ in range(times - 1):
            a.crack(x, y)
        a.use(item, x, y)
        for p in (a, b):
            p.wait(lambda: p.layers[x, y][0] == front, f"{front} after {item}")
    # Broken blocks are lost. They leave one of themselves, a seed or a gem, or nothing.
    time.sleep(0.6)
    a.buy("soil", "locks")
    a.drain()
    dirt, purse, found, spent = a.bag[DIRT], a.credits, {}, 0
    while found.get(dirt_seed, 0) < 3 and spent < 32:
        step(DIRT, DIRT)
        step(FIST, 0, 3)
        left, spent = a.loot(x, y), spent + 1
        require(sum(left.values()) <= 1 and set(left) <= {DIRT, dirt_seed, GEMS}, f"a block left {left}")
        for item in left:
            found[item] = found.get(item, 0) + 1
    a.drain()
    require(a.bag[DIRT] == dirt - spent + found.get(DIRT, 0), f"{a.bag[DIRT]} dirt of {dirt}, {found} from {spent}")
    require(a.credits == purse + found.get(GEMS, 0), f"{a.credits} gems after {purse} and {found}")
    seeds, dirt = a.bag.get(dirt_seed, 0), a.bag[DIRT]
    require(seeds >= 3, f"only {seeds} seeds")
    step(dirt_seed, dirt_seed)
    age, fruit = b.trees[x, y]
    require(age == 0 and 1 <= fruit <= 6, f"tree {b.trees[x, y]}")
    a.wait(lambda: a.bag.get(dirt_seed, 0) == seeds - 1, "a seed that was spent")
    # A block does not fit into a tree, and nobody else may touch it.
    at = len(a.lines)
    a.use(DIRT, x, y)
    a.hears("already here", at)
    time.sleep(4.2)
    at = len(b.lines)
    b.use(FIST, x, y)
    b.hears("You may not do this in this world", at)
    c.leave()
    c.join("HARBOR")
    require(c.trees[x, y] == (4, fruit), f"a visitor sees {c.trees[x, y]}")
    a.use(dirt_seed, x, y)
    a.wait(lambda: any("too big" in s for s in a.bubbles), "a tree that is too big")
    # Ripe trees need one punch.
    step(FIST, 0)
    a.gather(x, y)
    # Dirt is one of the blocks whose trees carry many.
    a.wait(lambda: 5 <= a.bag[DIRT] - dirt <= 11, "a full harvest")
    a.drain()
    before = a.bag[dirt_seed]
    require(before - seeds in (-1, 0), f"{before} seeds after the harvest")
    step(dirt_seed, dirt_seed)
    step(dirt_seed, grass_seed)
    a.wait(lambda: a.bag.get(dirt_seed, 0) == before - 2, "two seeds that were spent")
    # Only who mixed them reads and hears it, once it is stored.
    a.wait(lambda: any("grow into a `2Grass Tree" in s for s in a.bubbles), f"a splice above the head, not {a.bubbles[-3:]}")
    a.wait(lambda: "audio/success.wav" in a.sounds, "the sound of a splice")
    require(not any("grow into" in s for s in b.bubbles) and "audio/success.wav" not in b.sounds, "others hear of a splice")
    if a.bag.get(dirt_seed):
        a.use(dirt_seed, x, y)
        a.wait(lambda: any("Three seeds" in s for s in a.bubbles), "a third seed refused")
    time.sleep(4.2)
    step(FIST, 0)
    a.wait(lambda: a.at(x, y), "a harvest")
    a.drain()
    b.drain()
    gems, had = sum(a.objects[n][1] for n in a.at(x, y) if a.objects[n][0] == GEMS), a.credits
    a.gather(x, y)
    a.wait(lambda: 4 <= a.bag.get(grass, 0) <= 10, "a full harvest of grass")
    a.wait(lambda: a.credits == had + gems, f"{gems} gems on top of {had}, not {a.credits}")
    b.wait(lambda: not b.at(x, y), "an empty tile for others")
    require(GEMS not in a.bag, f"gems in the bag {a.bag}")
    known = standing(a)
    step(DIRT, DIRT)
    step(FIST, 0, 3)
    a.loot(x, y)
    a.drain()
    require(standing(a) == known + 1, f"experience {standing(a)} after {known}")
    # The words of the item file, and how a seed is made.
    a.sees_new(lambda: a.text(f"action|info\n|itemID|{DIRT}"))
    require(re.search(r"About Dirt(.|\n)*can't be spliced(.|\n)*Yep, it's `2dirt``\.", a.panels[-1]), a.panels[-1])
    print(f"Farming: seeds, trees, refusals, visitors, harvest, mixing and {gems} gems passed.")


def drops(a, b, c):
    """Alpha drops and trashes things, Bravo takes them, Charlie comes later and too late."""
    def part(action, item, count):
        a.sees_new(lambda: a.text(f"action|{action}\n|itemID|{item}"))
        a.press("part", count=count)
    for p in (a, b):
        p.drain()
    held, had, seen = a.bag[DIRT], b.bag.get(DIRT, 0), set(a.objects)
    require(a.objects == b.objects and a.last == b.last, f"{a.objects}, {a.last} and {b.objects}, {b.last}")
    part("drop", DIRT, 2)
    for p in (a, b):
        p.wait(lambda: len(p.objects) == len(seen) + 1, "something on the ground")
    number = (set(a.objects) - seen).pop()
    a.wait(lambda: a.bag[DIRT] == held - 2, "a bag without it")
    # Equal items close by join. Where exactly they land is left to chance.
    part("drop", DIRT, 1)
    for p in (a, b):
        p.wait(lambda: sum(n for i, n, *_ in p.objects.values() if i == DIRT) == 3, "three dirt")
    c.leave()
    c.join("HARBOR")
    require(c.objects == a.objects and c.last == a.last, f"a visitor sees {c.objects}, not {a.objects}")
    lying = [n for n, (item, *_) in b.objects.items() if item == DIRT]
    for n in lying:
        b.touch(n)
        c.touch(n)
        b.touch(n)
    for p in (a, b, c):
        p.wait(lambda: not set(lying) & set(p.objects), "an empty ground")
    for p in (a, b, c):
        p.drain()
    taken = b.bag.get(DIRT, 0) - had, c.bag.get(DIRT, 0)
    require(sum(taken) == 3, f"three were dropped, {taken} taken")
    # Numbers that nobody gave out, tools, and more than there is.
    for n in (number, 0, 0xFFFF_FFFF):
        a.touch(n)
    for action in ("drop", "trash"):
        at = len(a.over)
        a.text(f"action|{action}\n|itemID|{FIST}")
        a.wait(lambda: "You'd be sorry if you lost that!" in a.over[at:], "refusal")
    a.sees_new(lambda: a.text(f"action|drop\n|itemID|{DIRT}"))
    a.press("part", count=held)
    a.drain()
    require(a.bag[DIRT] == held - 3 and not a.closed, "dropped more than there was")
    at = len(a.lines)
    part("trash", DIRT, 1)
    a.hears("1 Dirt trashed", at)
    a.wait(lambda: a.bag[DIRT] == held - 4, "a bag with less")
    # Nothing is destroyed until somebody says how much.
    part("trash", DIRT, 0)
    a.sees_new(lambda: a.text(f"action|info\n|itemID|{DIRT}"))
    at = len(a.panels)
    a.text("action|info\n|itemID|9999")
    a.text("action|info\n|itemID|x")
    a.drain()
    require("About Dirt" in a.panels[-1] and len(a.panels) == at, a.panels[-1])
    require(a.bag[DIRT] == held - 4, "zero is not nothing")
    # A block stands above the door, and whoever enters still comes out of the door.
    door = a.map.index(6)
    x, y = door % a.width, door // a.width
    a.edits(DIRT, x, y - 1, True)
    c.leave()
    c.join("HARBOR")
    spot = re.search(r"posXY\|(\d+)\|(\d+)", c.own)
    there = (int(spot[1]) + 10) // 32, int(spot[2]) // 32
    require(there[1] == y and c.layers[x, y - 1][0] == DIRT, f"came out at {there}, the door is at {x}, {y}")
    a.edits(FIST, x, y - 1, True)
    print("Ground: dropping, joining, taking once, later visitors, refusals and trash passed.")


def clothing(a, b, c):
    """Finds, buys and wears things. Bravo watches, Charlie comes later."""
    jeans, pickaxe, arrow, wings, trout = 48, 98, 482, 156, 1542
    me = int(a.ids["Alpha"])
    a.ask("/find made up", "0 items", panel=True)
    a.ask("/find private hat", "0 items", panel=True)
    a.ask("/find staff block", "0 items", panel=True)
    a.ask("/find big arrow", "1 items", panel=True)
    a.press(f"buy.{arrow}")
    a.wait(lambda: a.bag.get(arrow) == 10, "a block that is only in the item file")
    a.sees("You bought 10 Big Arrow")
    for name, item in (("jeans", jeans), ("pickaxe", pickaxe)):
        a.ask(f"/find {name}", "1 items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 1, name)
        a.sees("You bought 1")
    # Everything that can change hands can also be sold, by name or by number.
    a.ask("/auction sell wrench 1 5 1h", "no such item")
    a.ask("/offer sell 32 1 5 1", "cannot be sold")
    offer = re.search(r"Offer (\d+)", a.ask("/offer sell big_arrow 4 3 2", "is listed"))[1]
    b.ask("/offer list", rf"{offer} v1: 4 Big Arrow for 3 gems", panel=True)
    b.ask(f"/offer buy {offer} 1 1", "Bought 1")
    b.wait(lambda: b.bag.get(arrow) == 4, "goods from the item file")
    a.ask(f"/offer close {offer}", "closed")
    a.wait(lambda: a.bag.get(arrow) == 6, "the rest of the goods")

    def wears(*players, **places):
        outfit = [places.get(k, 0) for k in ("hair", "shirt", "pants", "feet", "face", "hand", "back", "mask", "neck")]
        for p in players:
            p.wait(lambda: p.worn.get(me) == outfit, f"{outfit}, not {p.worn.get(me)}")

    def click(item):
        header = bytearray(60)
        header[0], header[4] = 4, 10
        header[24:28] = struct.pack("<I", item)
        time.sleep(0.32)
        a.send(bytes(header))
    click(jeans)
    wears(a, b, pants=jeans)
    a.ask("/wardrobe", "Pants.*Jeans", panel=True)
    a.press(f"wear.{pickaxe}")
    wears(a, b, pants=jeans, hand=pickaxe)
    # Digging takes nine of the eighteen that dirt has, for everyone to see.
    x, y = a.map.index(6) % a.width + 2, a.map.index(6) // a.width - 1
    a.edits(DIRT, x, y, True)
    for p in (a, b):
        p.drain()
        p.hits = []
    a.use(FIST, x, y)
    for p in (a, b):
        p.wait(lambda: p.hits == [(str(me), 9, x, y)], f"a deeper crack, not {p.hits}")
    a.use(FIST, x, y)
    for p in (a, b):
        p.wait(lambda: p.layers[x, y][0] == 0, "a block that broke with two punches")
    a.loot(x, y)

    def able(*players, bits=0, picture=0, far=128, speed=250, gravity=1000):
        for p in players:
            def seen():
                raw = p.looks[str(me)] if str(me) in p.looks else p.looks[me]
                return struct.unpack_from("<I", raw, 24)[0], raw[5], raw[7], *struct.unpack_from("<ff", raw, 36)
            p.wait(lambda: seen() == (bits, picture, far, speed, gravity), f"abilities, not {seen()}")
    # Abilities come and go with the clothes, and can be looked for.
    able(a, b)
    for name, item in (("double jump", wings), ("long punch", trout)):
        a.ask(f"/find {name}", rf"buy\\.{item}\\|", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 1, name)
        click(item)
    wears(a, b, pants=jeans, hand=trout, back=wings)
    able(a, b, bits=2, picture=15, far=130)
    c.leave(), c.join("HARBOR")
    able(c, bits=2, picture=15, far=130)
    click(wings), click(pickaxe)
    wears(a, b, pants=jeans, hand=pickaxe)
    able(a, b)
    # Not hers, and not something to wear.
    click(700)
    click(DIRT)
    c.leave()
    c.join("HARBOR")
    wears(c, pants=jeans, hand=pickaxe)
    click(jeans)
    wears(a, b, c, hand=pickaxe)
    a.leave()
    a.join("HARBOR")
    me = int(a.ids["Alpha"])
    wears(a, b, hand=pickaxe)
    # Clothes that were put together. What is gone meanwhile does not come back.
    click(jeans), click(wings)
    wears(a, b, pants=jeans, hand=pickaxe, back=wings)
    a.ask("/outfits", "There are none yet", panel=True)
    a.press("save", name="Flight")
    a.hears("Kept as Flight")
    a.sees("Flight: .*Jeans.*Pickaxe.*Fairy Wings", "Wear Flight")
    click(jeans), click(pickaxe), click(wings)
    wears(a, b)
    a.ask("/outfit wear flight", "You wear flight")
    wears(a, b, pants=jeans, hand=pickaxe, back=wings)
    able(a, b, bits=2)
    a.sees_new(lambda: a.text(f"action|trash\n|itemID|{wings}"))
    a.press("part", count=1)
    wears(a, b, pants=jeans, hand=pickaxe)
    able(a, b)
    click(jeans)
    a.ask("/outfit wear flight", "You wear flight, without Fairy Wings")
    wears(a, b, pants=jeans, hand=pickaxe)
    able(a, b)
    a.ask("/outfit wear nothing", "no outfit of this name")
    a.ask("/outfit remove flight", "flight is removed")
    require(a.bag.get(jeans) == 1, "clothes that went with the outfit")
    click(jeans)
    wears(a, b, hand=pickaxe)
    # What is worn stays in the bag, so it comes off when it leaves the bag.
    a.sees_new(lambda: a.text(f"action|drop\n|itemID|{pickaxe}"))
    a.press("part", count=1)
    wears(a, b, c)
    print("Clothes: search, purchase, sale, wearing, outfits, others, later visitors, return and dropping passed.")


def signs(a, b, c):
    """Alpha writes on a sign, Bravo reads it, Charlie comes later."""
    sign, wall, wrench, text = 20, 52, 32, "`4Mind`` the lava, caf\u00e9"
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    a.ask("/find sign", "1 items", panel=True)
    a.press(f"buy.{sign}")
    a.wait(lambda: a.bag.get(sign) == 10, "signs")

    def says(*players, words):
        for p in players:
            p.wait(lambda: p.signs.get((x, y)) == words, f"{words!r}, not {p.signs.get((x, y))!r}")
    a.drain(), b.drain()
    a.use(sign, x, y)
    says(a, b, words="")
    time.sleep(0.4)
    a.sees_new(lambda: a.use(wrench, x, y))
    old = a.panels[-1]
    require("Edit Sign" in old and "What would you like to write on this sign" in old, old)
    # A separator could pass for another field, so the question comes back.
    a.sees_new(lambda: a.press("write", text="one|two"))
    a.press("write", text=text)
    says(a, b, words=text)
    a.press("write", old, text="from a used page")
    # Others only look at it, and somebody far away cannot write.
    b.sees_new(lambda: b.use(wrench, x, y))
    require("Edit Sign" not in b.panels[-1] and "Block inspector" in b.panels[-1], b.panels[-1])
    c.leave()
    c.join("HARBOR")
    says(a, b, c, words=text)
    # The text stays when something is put behind the sign, and is there to be changed.
    time.sleep(0.4)
    a.use(wall, x, y)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y] == (sign, wall), "a wall behind the sign")
    says(a, b, c, words=text)
    a.sees_new(lambda: a.use(wrench, x, y))
    require("Mind" in a.panels[-1], a.panels[-1])
    for _ in range(2):
        a.crack(x, y)
    a.use(FIST, x, y)
    says(a, b, c, words=None)
    a.gather(x, y)
    a.press("write", text="on a sign that is gone")
    a.wait(lambda: any("sign is gone" in s for s in a.over), "a refusal")
    print("Signs: buying, writing, reading, visitors, walls behind them, refusals and breaking passed.")


def boards(a, b, c):
    """Bravo posts on a board and leaves letters for Alpha, who owns the world."""
    mailbox, board, wrench = 656, 658, 32
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    a.ask("/find letter", "0 items", panel=True)
    for item, name in ((mailbox, "mailbox"), (board, "bulletin board")):
        a.ask(f"/find {name}", "1 items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 10, name)

    def put(item):
        time.sleep(0.4)
        a.use(item, x, y)
        for p in (a, b, c):
            p.wait(lambda: p.layers[x, y][0] == item and p.signs.get((x, y)) == "", f"{item} at {x}, {y}")
            require((x, y) not in p.on, "letters in a new one")

    def look(p):
        time.sleep(0.4)
        p.sees_new(lambda: p.use(wrench, x, y))
        return p.panels[-1]

    def dig():
        for _ in range(2):
            a.crack(x, y)
        a.use(FIST, x, y)
        for p in (a, b, c):
            p.wait(lambda: p.layers[x, y][0] == 0, "nothing there")
        a.gather(x, y)

    def post(p, text, answer):
        look(p)
        at = len(p.lines)
        p.press("post", text=text)
        p.hears(answer, at)
    put(mailbox)
    require("mailbox is currently empty" in look(a), a.panels[-1])
    post(b, "secret plan", "You place your letter in the Mailbox")
    for p in (a, b, c):
        p.wait(lambda: (x, y) in p.on, "a mailbox with a letter")
    require("secret" not in look(b) and "secret" not in look(c), "a letter for everyone")
    require("clear|" not in b.panels[-1], b.panels[-1])
    # Too short, and too many.
    b.over.clear()
    look(b)
    b.press("post", text="ab")
    b.wait(lambda: any("not interesting enough" in s for s in b.over), "a refusal")
    for n in range(2):
        post(b, f"letter {n}", "You place your letter")
    require("already crammed" in look(b) and "add_text_input" not in b.panels[-1], b.panels[-1])
    a.over.clear()
    a.crack(x, y)
    a.wait(lambda: any("There are 3 letter" in s for s in a.over), "the number of letters")
    c.leave()
    c.join("HARBOR")
    require((x, y) in c.on, "a mailbox without letters for a visitor")
    text = look(a)
    require('"secret plan"' in text and "Bravo" in text and "3 letters" in text, text)
    a.press("clear")
    for p in (a, b, c):
        p.wait(lambda: (x, y) not in p.on, "an empty mailbox")
    # Letters go with their mailbox, and do not come back with another block.
    post(b, "left inside", "You place your letter")
    time.sleep(8.5)
    dig()
    put(board)
    require("is empty" in look(a), a.panels[-1])
    old = look(b)
    post(b, "hello all", "Bulletin posted")
    post(c, "me too", "Bulletin posted")
    require("Bravo" in look(c) and "hello all" in c.panels[-1] and "remove.0" not in c.panels[-1], c.panels[-1])
    a.sees_new(lambda: (look(a), a.press("remove.0")))
    a.sees("Remove .*hello all")
    at = len(a.lines)
    a.press("remove")
    a.hears("Bulletin removed", at)
    require("hello all" not in look(b) and "me too" in b.panels[-1], b.panels[-1])
    b.press("post", old, text="from a used page")
    look(a)
    a.press("save", text="", open=0, nameless=1)
    a.hears("Saved", at)
    require("me too" in look(b) and "Charlie" not in b.panels[-1] and "add_text_input" not in b.panels[-1],
            b.panels[-1])
    # The page was opened before the board went away.
    look(a)
    page = a.panels[-1]
    time.sleep(8.5)
    dig()
    a.over.clear()
    # Clients send every field of a page, so the settings are part of it.
    a.press("post", page, text="on a board that is gone", open=1, nameless=0)
    a.wait(lambda: any("It is gone" in s for s in a.over), "a refusal")
    print("Boards and mailboxes: posting, secrecy, limits, cleaning, settings, visitors and breaking passed.")


def dicing(a, b, c):
    """Everyone throws the dice of Alpha, who owns the world and holds a contest."""
    dice, hands, wrench = 456, 1300, 32
    door = a.map.index(6)
    x, y = door % a.width - 2, door // a.width - 1
    everyone = (a, b, c)
    # Both are of the kind "Dice", which is searched as well.
    for item, name, n in ((dice, "dice", 2), (hands, "roshambo", 1)):
        a.ask(f"/find {name}", f"{n} items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 10, name)

    def put(item):
        time.sleep(0.4)
        a.use(item, x, y)
        for p in everyone:
            p.wait(lambda: p.layers[x, y][0] == item and p.dice.get((x, y)) == 0, f"{item} at {x}, {y}")

    def look(p):
        time.sleep(0.4)
        p.sees_new(lambda: p.use(wrench, x, y))
        return p.panels[-1]

    def throw(p, answer=r"You rolled a (\d)"):
        """Everyone sees what whoever threw is told."""
        time.sleep(2.1)
        at = len(p.lines)
        p.use(FIST, x, y)
        p.hears(answer, at)
        said = next(m for line in p.lines[at:] if (m := re.search(answer, line)))
        face = int(said[1]) - 1 if said[1].isdigit() else ("Rock", "Paper", "Scissors").index(said[1])
        for q in everyone:
            q.wait(lambda: q.dice[x, y] == face, f"face {face} for {q.name}")
        return face

    def refused(p, why):
        p.over.clear()
        time.sleep(0.3)
        p.use(FIST, x, y)
        p.wait(lambda: any(why in s for s in p.over), why)

    def dig():
        """The first punch throws, the quick ones after it do damage."""
        time.sleep(2.1)
        a.use(FIST, x, y)
        time.sleep(0.3)
        for _ in range(2):
            a.crack(x, y)
        time.sleep(0.3)
        a.use(FIST, x, y)
        for p in everyone:
            p.wait(lambda: p.layers[x, y][0] == 0 and p.dice[x, y] is None, "nothing there")
        a.gather(x, y)
    put(dice)
    require("Nobody has thrown yet" in look(b) and "Owner" not in b.panels[-1], b.panels[-1])
    faces = [throw(p) for p in (a, b, c, b)]
    refused(b, "still rolling")
    page = look(c)
    require([int(n) - 1 for n in re.findall(r"(?:Alpha|Bravo|Charlie): (\d), ", page)] == faces[::-1], page)
    # Somebody who comes later sees the same face.
    c.leave()
    c.join("HARBOR")
    require(c.dice[x, y] == faces[-1], "another face for a visitor")
    # A contest, in which everyone has one throw.
    marks = [len(p.lines) for p in everyone]
    look(a)
    a.press("start", open=1)
    for p, at in zip(everyone, marks):
        p.hears("A contest begins", at)
    mine, theirs = throw(b), throw(c)
    time.sleep(2.1)
    refused(b, "You had your throw")
    marks = [len(p.lines) for p in everyone]
    require("Contest, 2 players" in look(a), a.panels[-1])
    a.press("end", open=1)
    winner = "Bravo and Charlie share" if mine == theirs else ("Bravo" if mine > theirs else "Charlie") + " wins"
    for p, at in zip(everyone, marks):
        p.hears(f"The contest is over. {winner}", at)
    # Only for builders, until the owner opens it again.
    at = len(a.lines)
    look(a)
    a.press("save", open=0)
    a.hears("Saved", at)
    time.sleep(2.1)
    refused(b, "Only those who build here")
    throw(a)
    time.sleep(8.5)
    dig()
    # Two hands within half a minute are a game.
    put(hands)
    shows = r"You show (\w+)"
    mine, at = throw(b, shows), len(b.lines)
    theirs = throw(c, shows)
    b.hears(("A draw", "You lose", "You win")[(theirs - mine) % 3], at)
    dig()
    print("Dice: throws, history, visitors, a contest, rights, hands and breaking passed.")


def showing(a, b, c):
    """Alpha, who owns the world, shows items. Bravo and Charlie leave gifts."""
    box, display, shelf, hat, wrench = 1452, 2946, 3794, 48, 32
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    everyone = (a, b, c)
    for item, name in ((box, "donation box"), (display, "display block"), (shelf, "display shelf")):
        a.ask(f"/find {name}", "1 items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 10, name)
    for p in (a, b):
        p.ask("/find jeans", "1 items", panel=True)
        p.press(f"buy.{hat}")
        p.wait(lambda: p.bag.get(hat) == 1, "jeans")

    def put(item, there):
        time.sleep(0.4)
        a.use(item, x, y)
        for p in everyone:
            p.wait(lambda: p.layers[x, y][0] == item and p.cases[x, y] == there, f"{item} at {x}, {y}")

    def look(p):
        time.sleep(0.4)
        p.sees_new(lambda: p.use(wrench, x, y))
        return p.panels[-1]

    def refused(p, item, why):
        p.over.clear()
        time.sleep(0.4)
        p.use(item, x, y)
        p.wait(lambda: any(why in s for s in p.over), why)

    def shows(*items):
        for p in everyone:
            p.wait(lambda: p.cases[x, y] == items, f"{items} for {p.name}")

    def dig():
        time.sleep(0.4)
        for _ in range(2):
            a.crack(x, y)
        time.sleep(0.4)
        a.use(FIST, x, y)
        for p in everyone:
            p.wait(lambda: p.layers[x, y][0] == 0 and p.cases[x, y] is None, "nothing there")
        a.gather(x, y)
    put(display, (0,))
    refused(b, hat, "Only the owner can place")
    a.use(hat, x, y)
    shows(hat)
    a.wait(lambda: hat not in a.bag, "jeans that left the bag")
    refused(a, box, "Remove what's in there first")
    refused(a, FIST, "Empty the Display Block")
    require("Jeans" in look(b) and "take.0" not in b.panels[-1], b.panels[-1])
    # Whoever comes later sees it too.
    c.leave()
    c.join("HARBOR")
    require(c.cases[x, y] == (hat,), "an empty block for a visitor")
    look(a)
    page = a.panels[-1]
    a.press("take.0")
    shows(0)
    a.wait(lambda: a.bag.get(hat) == 1, "jeans that came back")
    a.press("take.0", page)
    a.drain()
    require(a.bag.get(hat) == 1, "jeans taken twice")
    dig()
    put(shelf, (0, 0, 0, 0))
    for item in (hat, box, display):
        time.sleep(0.4)
        a.use(item, x, y)
        a.wait(lambda: item in a.cases[x, y], f"{item} on the shelf")
    shows(hat, box, display, 0)
    look(a)
    a.press("take.1")
    shows(hat, display, 0, 0)
    look(a)
    a.press("all")
    shows(0, 0, 0, 0)
    a.wait(lambda: (a.bag.get(hat), a.bag.get(box), a.bag.get(display)) == (1, 10, 10), "everything back")
    dig()
    put(box, None)
    require("currently empty" in look(b), b.panels[-1])
    refused(a, box, "rarity 2 or more")
    at = [len(p.lines) for p in everyone]
    time.sleep(0.4)
    b.sees_new(lambda: b.use(hat, x, y))
    b.sees("Jeans", "You will `4LOSE``")
    b.press("give", count=1, note="wear it well")
    for p, seen in zip(everyone, at):
        p.hears("Bravo puts Jeans into the Donation Box", seen)
        p.wait(lambda: (x, y) in p.on, "a box with a gift")
    b.wait(lambda: hat not in b.bag, "a gift that left the bag")
    require("`w1`` gift in the box" in look(c) and "wear it" not in c.panels[-1], c.panels[-1])
    refused(a, FIST, "Empty the Donation Box")
    require("wear it well" in look(a), a.panels[-1])
    # Nothing is chosen, so nothing leaves the box.
    a.press("take", item_0=0)
    a.drain()
    require((x, y) in a.on and a.bag.get(hat) == 1, "a gift that nobody chose")
    look(a)
    a.press("take", item_0=1)
    for p in everyone:
        p.wait(lambda: (x, y) not in p.on, "an empty box")
    a.wait(lambda: a.bag.get(hat) == 2, "a gift that arrived")
    require("Bravo: Jeans" in look(c), c.panels[-1])
    dig()
    print("Goods in blocks: display, shelf, gifts, notes, rights, visitors and breaking passed.")


def doors(a, b):
    """Doors within a world and between two, locked ones, and destinations that do not work."""
    door, marker, wrench = 12, 1684, 32
    a.ask("/find blue portal", "1 items", panel=True)
    # The portal is of the same kind.
    for item, name, found in ((door, "door", 5), (marker, "path marker", 1)):
        a.ask(f"/find {name}", f"{found} items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 10, name)

    def feet(player):
        """Where somebody stands who has just entered."""
        spot = re.search(r"posXY\|(\d+)\|(\d+)", player.own)
        return (int(spot[1]) + 10) // 32, int(spot[2]) // 32

    def beside(player, aside):
        """A free tile that a new player reaches without a step. Their own is protected."""
        x, y = feet(player)
        require(player.layers[x + aside, y] == (0, 0), f"no free tile, {player.layers[x + aside, y]}")
        return x + aside, y

    def setup(x, y, **fields):
        a.sees_new(lambda: a.use(wrench, x, y))
        # Clients send every field of a dialog.
        rest = {"name": "", "to": ""} if "open" in fields else {}
        a.press("write", **rest | fields)

    def put(x, y):
        """Where clients show somebody who comes out at this tile."""
        return (x * 32 + 6.0, y * 32 + 2.0)

    def arrives(player, spot, at):
        player.wait(lambda: spot in player.puts[at:], f"{spot}, only {player.puts[at:]}")
    # A second world of the same owner, with a marker in it.
    a.leave()
    a.join("QUAY")
    far = beside(a, 1)
    a.use(marker, *far)
    a.wait(lambda: a.layers[far][0] == marker, "a marker")
    time.sleep(0.4)
    setup(*far, id="pier")
    a.wait(lambda: a.signs.get(far) == "", "a marker without its ID")
    a.drain()
    a.leave()
    a.join("HARBOR")
    first, second = beside(a, -1), beside(a, 1)
    for spot in (first, second):
        a.use(door, *spot)
        for p in (a, b):
            p.wait(lambda: p.doors.get(spot) == ("", False), f"a new door, not {p.doors.get(spot)}")
        time.sleep(0.4)
    a.ask("/pull Bravo", "You pulled")
    # Within the world, for everyone, and nobody else learns the ID.
    setup(*second, name="Attic", id="up", open="1")
    a.wait(lambda: a.doors[second] == ("Attic", False), "a name")
    setup(*first, name="", to=":up", id="down", open="1")
    a.drain(), b.drain()
    at, seen, free = len(b.puts), len(a.puts), b.thawed
    b.enter(*first)
    arrives(b, put(*second), at)
    arrives(a, put(*second), seen)
    b.wait(lambda: b.thawed > free, "release")
    require("up" not in "".join(d[0] for d in b.doors.values() if d and d[0] != "Attic"), "an ID was shown")
    b.sees_new(lambda: b.use(wrench, *second))
    require("Block inspector" in b.panels[-1] and "Destination" not in b.panels[-1], b.panels[-1])
    # An ID belongs to one door, and a destination has a form.
    at = len(a.over)
    setup(*second, name="Attic", id="down", open="1")
    a.wait(lambda: any("has this ID" in s for s in a.over[at:]), "a refusal of the ID")
    setup(*second, name="Attic", to="two words", id="up", open="1")
    a.wait(lambda: any("A destination is" in s for s in a.over[at:]), "a refusal of the destination")
    # A locked door is for those who may build.
    setup(*first, name="", to=":up", id="down", open="0")
    for p in (a, b):
        p.wait(lambda: p.doors[first][1], "a lock")
    a.ask("/pull Bravo", "You pulled")
    b.drain()
    at, puts = len(b.over), len(b.puts)
    b.enter(*first)
    b.wait(lambda: any("door is locked" in s for s in b.over[at:]), "a locked door")
    require(len(b.puts) == puts, "a locked door let somebody in")
    at = len(a.puts)
    a.enter(*first)
    arrives(a, put(*second), at)
    # Nothing is created by a door, and somebody far away does not get in.
    setup(*second, name="Attic", to="NOWHERE99", id="up", open="1")
    a.drain()
    at = len(a.over)
    a.enter(*second)
    a.wait(lambda: any("no such world" in s for s in a.over[at:]), "a refusal of a new world")
    a.enter(second[0] - 40 if second[0] > 40 else second[0] + 40, second[1])
    # To the other world, and to an ID that is not there.
    setup(*second, name="Attic", to="quay:pier", id="up", open="1")
    a.drain()
    a.map, at = None, len(a.puts)
    a.enter(*second)
    a.wait(lambda: a.map, "the other world")
    arrives(a, put(*far), at)
    require(a.layers[far][0] == marker, "not the world with the marker")
    a.leave()
    # Whoever comes first stands right at the entrance.
    b.leave()
    a.join("HARBOR")
    b.join("HARBOR")
    require(a.doors[second] == ("Attic", False) and a.doors[first] == ("", True), "doors after coming back")
    a.sees_new(lambda: a.use(wrench, *second))
    require("QUAY:PIER" in a.panels[-1], a.panels[-1])
    a.press("write", name="Attic", to="quay:lost", id="up", open="1")
    a.drain()
    b.map, lines, at = None, len(b.lines), len(b.over)
    time.sleep(3)
    a.ask("/pull Bravo", "You pulled")
    b.enter(*second)
    b.wait(lambda: b.map or len(b.over) > at, "an answer for a visitor")
    require(b.map, f"a visitor was refused: {b.over[at:]}")
    b.hears("no door with this ID", lines)
    b.leave()
    b.join("HARBOR")
    for spot in (first, second):
        for _ in range(2):
            a.crack(*spot)
        a.use(FIST, *spot)
        for p in (a, b):
            p.wait(lambda: p.doors.get(spot) is None, "a broken door")
        a.gather(*spot)
    print("Doors: IDs, names, locks, two worlds, markers, refusals and breaking passed.")


def clouding(a, b, c):
    """Alpha has two weather machines. Bravo watches, and Charlie comes later."""
    sunny, night, wrench = 932, 934, 32
    # Enough gems for both.
    a.buy("dirt")
    offer = re.search(r"Offer (\d+)", a.ask("/offer sell dirt 1 60 2", "is listed"))[1]
    for p in (b, c):
        p.ask(f"/offer buy {offer} 1 1", "Bought 1")
    a.ask("/find weather machine", "5 items", panel=True)
    for item in (sunny, night):
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item), "a machine")
        a.ask("/find weather machine", "5 items", panel=True)
    middle = a.map.index(6)
    y = middle // a.width
    first, second = (middle % a.width - 1, y), (middle % a.width + 1, y)
    require(a.layers[first] == a.layers[second] == (0, 0), "no free tiles")
    for item, spot in ((sunny, first), (night, second)):
        a.use(item, *spot)
        for p in (a, b):
            p.wait(lambda: p.layers[spot][0] == item, "a new machine")
    c.leave()

    def sky(number, *players):
        for p in players:
            p.wait(lambda: p.sky == number, f"weather {number}, not {p.sky}")

    def state(spot, text):
        a.sees_new(lambda: a.use(wrench, *spot))
        require(text in a.panels[-1], a.panels[-1])
    require(a.sky == b.sky == 0, "a machine that starts by itself")
    a.crack(*first)
    sky(4, a, b)
    # It rests for a second, so that breaking it does not flicker. The night comes at once.
    a.crack(*first)
    a.drain(), b.drain()
    require(a.sky == b.sky == 4, "a machine that did not rest")
    a.crack(*second)
    sky(2, a, b)
    state(first, "It is off")
    state(second, "It is on")
    c.join("HARBOR")
    sky(2, c)
    # Strangers cannot turn it.
    at = len(b.lines)
    b.use(FIST, *second)
    b.hears("You may not do this", at)
    require(a.sky == b.sky == 2, "weather made by a stranger")
    time.sleep(1)
    a.crack(*second)
    sky(0, a, b, c)
    # Once it is whole again, turn it on and break it. The weather goes with it.
    time.sleep(8.2)
    a.crack(*second)
    sky(2, a, b, c)
    for _ in range(8):
        a.use(FIST, *second)
        a.drain()
        if a.layers[second][0] == 0:
            break
    for p in (a, b, c):
        p.wait(lambda: p.layers[second][0] == 0, "a broken machine")
    sky(0, a, b, c)
    c.leave()
    c.join("HARBOR")
    c.drain()
    require(c.sky == 0, "weather of a machine that is gone")
    print("Weather: one at a time, rests, rights, later visitors and breaking passed.")


def raining(a, *others):
    """Alpha sets up machines with settings. The others watch, and one comes later."""
    b, *_, late = others
    stuff, night, cycle, wrench = 3832, 934, 10058, 32
    a.buy("dirt")
    offer = re.search(r"Offer (\d+)", a.ask("/offer sell dirt 1 100 3", "is listed"))[1]
    for p in others:
        # Whoever starts with a hundred gems can pay exactly this.
        p.ask(f"/offer buy {offer} 1 1", "Bought 1")
    names = {stuff: "stuff", night: "night", cycle: "infinity"}
    for item in names:
        a.ask(f"/find {names[item]}", rf"buy\.{item}\|", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 1, f"machine {item}, not {a.bag}")
    late.leave()
    middle = a.map.index(6)
    x, y = middle % a.width, middle // a.width
    spots = {stuff: (x - 1, y), night: (x + 1, y), cycle: (x + 1, y - 1)}
    for item, spot in spots.items():
        require(a.layers[spot] == (0, 0), "no free tile")
        a.use(item, *spot)
        for p in (a, b):
            p.wait(lambda: p.layers[spot][0] == item, "a new machine")

    def sky(number, *players):
        for p in players:
            p.wait(lambda: p.sky == number, f"weather {number}, not {p.sky}")

    def falls(raw, gravity, flags):
        what = "sky", 49, struct.pack("<IiB", raw, gravity, flags)
        for p in (a, b):
            p.wait(lambda: p.cases[spots[stuff]] == what, f"{what}, not {p.cases[spots[stuff]]}")
    falls(DIRT, 50, 0)
    # The client answers without a button when an item is chosen, and may leave the rest out.
    a.sees_new(lambda: a.use(wrench, *spots[stuff]))
    a.sees("add_item_picker\\|item\\|", "Gravity")
    token = re.search(r"end_dialog\|([^|]+)\|", a.panels[-1])[1]
    time.sleep(0.5)
    a.text(f"action|dialog_return\ndialog_name|{token}\nitem|{ROCK}\n")
    falls(ROCK, 50, 0)
    a.crack(*spots[stuff])
    sky(29, a, b)
    # Settings of a machine that is on reach everyone, and it stays on.
    a.sees_new(lambda: a.use(wrench, *spots[stuff]))
    b.sky = None
    a.press("write", item=ROCK, gravity=-20, spin=1, invert=0)
    falls(ROCK, -20, 1)
    sky(29, a, b)
    require(spots[stuff] in b.on, "a machine that went off")
    a.sees_new(lambda: a.use(wrench, *spots[stuff]))
    at = len(a.over)
    a.press("write", item=31337, gravity=0, spin=0, invert=0)
    a.wait(lambda: any("can't rain" in s for s in a.over[at:]), "refusal of an unknown item")
    # Strangers see no settings.
    shown = len(b.panels)
    b.use(wrench, *spots[stuff])
    b.drain()
    require(not any("item_picker" in p for p in b.panels[shown:]), "settings for a stranger")
    # The one that goes through the others starts with the only plain one, and stops the rain.
    a.crack(*spots[cycle])
    sky(2, a, b)
    for p in (a, b):
        p.wait(lambda: spots[stuff] not in p.on, "a rain that did not stop")
    late.join("HARBOR")
    sky(2, late)
    require(spots[cycle] in late.on and spots[stuff] not in late.on, "state of the machines on the map")
    time.sleep(1.1)
    a.crack(*spots[cycle])
    sky(0, a, b, late)
    print("Weather with settings: picker, refusals, changes while it is on, turns and later visitors passed.")


def fencing(a, b, c):
    """Alpha owns the world and locks a part of it. Bravo gets access, Charlie does not."""
    lock, wrench = 202, 32
    for _ in range(2):
        a.ask("/find small lock", "Small Lock", panel=True)
        held = a.bag.get(lock, 0)
        a.press(f"buy.{lock}")
        a.wait(lambda: a.bag.get(lock) == held + 1, "a lock")
    for p in (b, c):
        p.buy("dirt")
    middle = a.map.index(6)
    x, y = middle % a.width - 2, middle // a.width
    spot = x, y
    require(a.layers[spot] == (0, 0), "no free tile")

    def under(p):
        return {at for at, lock in p.parents.items() if lock == spot}
    a.use(lock, *spot)
    a.wait(lambda: any("Area locked" in s for s in a.lines + a.over), "an answer")
    for p in (a, b, c):
        p.wait(lambda: len(under(p)) == 10 and p.layers[spot][0] == lock, f"ten tiles, not {under(p)}")
        require(p.cases[spot] == ("lock", False, 0, 0), f"look of the lock: {p.cases[spot]}")
        require(p.layers[min(under(p))] is not None and (middle % a.width, y) not in under(p), "the entrance under a lock")
    free = [at for at in sorted(under(a), key=lambda at: abs(at[0] - x) + abs(at[1] - y)) if a.layers[at] == (0, 0) and x - 1 <= at[0] <= x and at[1] < y]
    # Above the players, who stand beside the lock.
    require(len(free) >= 2, f"tiles {sorted(under(a))} around {spot}")
    first, second = free[:2]
    outside = next(at for at in ((x - 1, y - 2), (x, y - 3), (x + 1, y - 3), (x, y - 4)) if at not in under(a) and a.layers[at] == (0, 0))

    def put(p, at, allowed, why=""):
        lines = len(p.lines)
        p.use(DIRT, *at)
        if not allowed:
            return p.hears(why, lines)
        for q in (a, b, c):
            q.wait(lambda: q.layers[at][0] == DIRT, f"{p.name}'s dirt at {at}")
            require(q.parents.get(at) == (spot if at in under(a) else None), "mark of a covered tile")

    def refused(p, tool, why):
        at = len(p.over)
        p.use(tool, *spot)
        p.wait(lambda: any(re.search(why, s) for s in p.over[at:]), f"{why!r}, not {p.over[at:]}")

    def page(p, *patterns):
        p.sees_new(lambda: p.use(wrench, *spot))
        p.sees(*patterns)
    put(b, first, False, "area is owned by Alpha")
    refused(b, FIST, r"Alpha's Small Lock\. \(No access\)")
    refused(b, wrench, "unable to pick")
    # Not inside another area.
    at = len(a.over)
    a.use(lock, *first)
    a.wait(lambda: any("locked already" in s for s in a.over[at:]), "refusal of a lock in an area")
    require(a.bag[lock] == 1, f"locks {a.bag}")
    page(a, "10 of up to 10", "only one with access", "Add Bravo", "Add Charlie")
    a.press("add.0", hours=0, open=0, skips_air=0)
    b.hears("gave you access")
    a.wait(lambda: a.cases[spot][2] == 1, "a member on the lock")
    put(b, first, True)
    put(b, outside, False, "may not do this in this world")
    put(c, second, False, "area is owned by Alpha")
    refused(b, FIST, "Access granted")
    page(b, "owned by Alpha", "Remove My Access")
    b.press("leave")
    b.wait(lambda: b.cases[spot][2] == 0, "a lock without members")
    put(b, second, False, "area is owned by Alpha")
    # Access for one hour, which has four seconds here. A page from before helps nobody.
    page(a, "Hours for new people")
    a.press("add.0", hours=1, open=0, skips_air=0)
    b.hears("gave you access to a Small Lock for a time")
    b.wait(lambda: b.cases[spot][2] == 1, "a member for a time")
    refused(b, FIST, "Access granted")
    page(b, "Remove My Access")
    b.hears("Your access to a Small Lock of Alpha has ended")
    a.hears("Bravo's access to the Small Lock has ended")
    for p in (a, b, c):
        p.wait(lambda: p.cases[spot][2] == 0, "a lock without the member")
    b.press("leave")
    refused(b, FIST, "No access")
    put(b, second, False, "area is owned by Alpha")
    # Open for everyone, also for somebody who comes later.
    page(a, "Allow anyone to Build and Break")
    a.press("save", hours=0, open=1, skips_air=0)
    c.wait(lambda: c.cases[spot][1], "an open lock")
    refused(c, FIST, "Open to public")
    put(c, second, True)
    c.leave()
    c.join("HARBOR")
    require(c.cases[spot] == ("lock", True, 0, 0) and under(c) == under(a), "a lock on the map")
    # Only what is there. The others are free again.
    before = under(a)
    page(a, "Ignore empty air")
    a.press("again", hours=0, open=0, skips_air=1)
    for p in (a, b, c):
        p.wait(lambda: len(under(p)) == 10 and under(p) != before and first in under(p) and all(p.layers[at] != (0, 0) for at in under(p)),
               "ground instead of the air")
    gone = next(at for at in before - under(a) if at[1] < y)
    put(b, gone, False, "may not do this in this world")
    # The lock goes back into the bag, and nothing stays locked.
    for _ in range(3):
        a.use(FIST, *spot)
    for p in (a, b, c):
        p.wait(lambda: p.layers[spot][0] == 0 and not under(p), f"no lock, not {under(p)}")
    a.wait(lambda: a.bag.get(lock) == 2, "the lock in the bag")
    put(b, spot, False, "may not do this in this world")
    print("Locks: tiles, refusals, members, access for a time, public, later visitors, empty air and breaking passed.")


def sewing(a, *others):
    """Alpha sews a vest and a mess, and spins wool. Bravo may only look."""
    b, *_ = others
    machine, sheep, wool, red, white, spun, mess, vest, wrench = 3354, 3888, 3890, 3336, 3344, 3892, 3358, 3360, 32
    a.buy("dirt")
    offer = re.search(r"Offer (\d+)", a.ask("/offer sell dirt 1 100 3", "is listed"))[1]
    for p in others:
        p.ask(f"/offer buy {offer} 1 1", "Bought 1")
    # What is only made has no price.
    a.ask("/find silk vest", "0 items", panel=True)
    for item, name in ((machine, "sewing"), (sheep, "sheep"), (red, "red silk"), (white, "white silk")):
        a.ask(f"/find {name}", rf"buy\.{item}\|", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item), f"item {item}, not {a.bag}")
    middle = a.map.index(6)
    x, y = middle % a.width, middle // a.width
    spot, barn = (x - 1, y), (x + 1, y)
    for item, at in ((machine, spot), (sheep, barn)):
        require(a.layers[at] == (0, 0), "no free tile")
        a.use(item, *at)
        for p in (a, b):
            p.wait(lambda: p.layers[at][0] == item, "a new machine")

    def inside(*bolts):
        for p in (a, b):
            p.wait(lambda: p.cases[spot] == ("sewing", bolts), f"bolts {bolts}, not {p.cases[spot]}")

    def stitch(bolt, number, name):
        a.sees_new(lambda: a.use(bolt, *spot))
        a.sees(name, r"Zigzag, from level 2")
        a.press(f"stitch.{number}")
    inside()
    a.use(red, *spot)
    inside(red)
    # A punch gives the piece back, and the machine stays.
    a.use(FIST, *spot)
    inside()
    a.wait(lambda: a.bag[red] == 5, f"a bolt that came back, not {a.bag}")
    a.use(red, *spot)
    stitch(white, 1, "Straight Stitch")
    inside(red, white)
    a.wait(lambda: (a.bag.get(red), a.bag.get(white)) == (4, 4), "a bolt less of each")
    # The book shows what goes on from here. Strangers only read.
    b.sees_new(lambda: b.use(wrench, *spot))
    b.sees("Pattern book", "1 patterns", "Silk Vest - Red")
    b.sees_new(lambda: b.press(f"pattern.{vest}"))
    b.sees("Normal stitch: Silk Bolt - Red", "Straight stitch: Silk Bolt - White")
    at = len(b.over)
    b.use(FIST, *spot)
    b.wait(lambda: any("isn't yours" in s for s in b.over[at:]), "refusal of a punch")
    stitch(red, 1, "Straight Stitch")
    inside()
    a.wait(lambda: a.bag.get(vest) == 1, f"a vest, not {a.bag}")
    for bolt in (white, white, white):
        if bolt == white and a.cases[spot][1]:
            stitch(bolt, 1, "Straight Stitch")
        else:
            a.use(bolt, *spot)
        a.drain()
    a.wait(lambda: a.bag.get(mess) == 1, f"a mess, not {a.bag}")
    # Two or three harvests give enough wool for a bolt.
    for _ in range(8):
        if a.bag.get(wool, 0) >= 4:
            break
        time.sleep(4.1)
        a.use(FIST, *barn)
        a.drain()
        a.gather(*barn)
    held = a.bag[wool]
    a.use(wool, *spot)
    a.wait(lambda: a.bag.get(spun) == 1 and a.bag.get(wool, 0) == held - 4, f"a wool bolt, not {a.bag}")
    print("Sewing: pieces, taking back, the book, strangers, a vest, a mess and wool passed.")


def purse(a, others):
    """Everyone else gives Alpha nearly all of their gems, for dirt."""
    a.buy("dirt")
    offer = re.search(r"Offer (\d+)", a.ask("/offer sell dirt 1 100 9", "is listed"))[1]
    for p in others:
        p.ask(f"/offer buy {offer} 1 1", "Bought 1")


def order(a, item, name):
    held = a.bag.get(item, 0)
    a.ask(f"/find {name}", rf"buy\.{item}\|", panel=True)
    a.press(f"buy.{item}")
    a.wait(lambda: a.bag.get(item, 0) > held, f"{name}, not {a.bag}")


def brewing(a, b, *others):
    """Alpha mixes sprinkles in a laboratory. Bravo watches and may not close it."""
    lab, candy, swirl, cane, made, wrench = 912, 1358, 5374, 954, 5376, 32
    purse(a, (b, *others))
    for item, name, packs in ((lab, "laboratory", 1), (candy, "candy cane", 2), (swirl, "swirl", 2), (cane, "sugar cane", 3)):
        for _ in range(packs):
            order(a, item, name)
    # What Alpha drops lands beside the entrance.
    for p in (b, a, *others):
        p.leave()
    a.join("HARBOR"), b.join("HARBOR")
    spot = re.search(r"posXY\|(\d+)\|(\d+)", a.own)
    x, y = (int(spot[1]) + 10) // 32 + 1, int(spot[2]) // 32
    require(a.layers[x, y] == (0, 0), "no free tile")
    a.use(lab, x, y)

    def turned(on, answer=None):
        for p in (a, b):
            p.drain()
        at = len(a.lines)
        a.crack(x, y)
        for p in (a, b):
            p.wait(lambda: ((x, y) in p.on) == on, f"a laboratory that is {'open' if on else 'shut'}")
        if answer:
            a.hears(answer, at)

    def drop(item, count):
        a.sees_new(lambda: a.text(f"action|drop\n|itemID|{item}"))
        a.press("part", count=count)
        for p in (a, b):
            p.wait(lambda: piles(p).get(item, 0) >= count, f"{count} of {item} in it, not {piles(p)}")

    def piles(p):
        return {i: sum(p.objects[n][1] for n in p.at(x, y) if p.objects[n][0] == i) for i in {o[0] for o in p.objects.values()}}
    for p in (a, b):
        p.wait(lambda: p.layers[x, y][0] == lab, "a laboratory")
        p.sees_new(lambda: p.use(wrench, x, y))
        p.sees("Recipes", "1 recipes", "Chocolate Sprinkles Block")
    a.sees_new(lambda: a.press(f"mix.{made}"))
    a.sees("25 Sugar Cane, you have 30", "10 Candy Cane Block, you have 20")
    turned(True)
    turned(False, "I need 3 ingredients!")
    turned(True)
    drop(candy, 20), drop(swirl, 13), drop(cane, 24)
    at = len(b.lines)
    b.use(FIST, x, y)
    b.hears("You may not do this in this world", at)
    turned(False, "not enough of everything")
    turned(True)
    drop(cane, 1)
    # The pile has the one that was dropped last too.
    a.wait(lambda: piles(a)[cane] == 25, f"25 of them, not {piles(a)}")
    drop(cane, 1)
    a.wait(lambda: piles(a)[cane] == 26, f"26 of them, not {piles(a)}")
    turned(False, "SCIENCE! It made Chocolate Sprinkles Block")
    want = {candy: 10, swirl: 3, cane: 1, made: 1}
    for p in (a, b):
        p.wait(lambda: piles(p) == want, f"{want}, not {piles(p)}")
    b.leave(), b.join("HARBOR")
    require(piles(b) == want, f"a visitor sees {piles(b)}")
    a.gather(x, y)
    a.wait(lambda: a.bag.get(made) == 1 and a.bag[cane] == 5, f"sprinkles, not {a.bag}")
    print("Laboratory: recipes, three refusals, leftovers, a visitor and the result passed.")


def synthesizing(a, b, *others):
    """Alpha solves a Chemsynth from left to right, with nothing but the solvent."""
    processor, tank, solvent, made, wrench = 4430, 4432, 4440, 4444, 32
    colors = {916: "chemical r", 924: "chemical y", 914: "chemical g", 920: "chemical b", 918: "chemical p"}
    purse(a, (b, *others))
    for item, name in ((processor, "processor"), (tank, "chemsynth tank"), (solvent, "solvent"), *list(colors.items())[1:]):
        order(a, item, name)
    a.ask("/find synthetic", "0 items", panel=True)
    b.leave(), a.leave()
    a.join("HARBOR"), b.join("HARBOR")
    spot = re.search(r"posXY\|(\d+)\|(\d+)", a.own)
    x, y = (int(spot[1]) + 10) // 32, int(spot[2]) // 32
    # Overhead, on the side that has more room.
    first = x if x + 11 < a.width else x - 11
    here = [x]

    def walk(to):
        while here[0] != to:
            here[0] += 1 if to > here[0] else -1
            frame = bytearray(61)
            frame[0] = 4
            frame[28:44] = struct.pack("<ffff", here[0] * 32 + 6.0, y * 32 + 2.0, 0.0, 0.0)
            time.sleep(0.3)
            a.send(bytes(frame))
    row = [(first + n, y - 2) for n in range(1, 11)]
    require(all(a.layers[at] == (0, 0) for at in [(first, y - 2), *row]), "no free tiles")

    def told(text, item, at, who=a):
        who.over.clear()
        who.use(item, *at)
        who.wait(lambda: any(text in s for s in who.over), f"{text!r} in {who.over}")
    walk(first)
    a.use(processor, first, y - 2)
    a.wait(lambda: a.layers[first, y - 2][0] == processor, "a processor")
    for n, at in enumerate(row):
        walk(at[0])
        a.use(tank, *at)
        for p in (a, b):
            p.wait(lambda: p.layers[at][0] == tank and p.cases[at] == ("tank", 0, 0), "an empty tank")
        if n == 0:
            a.sees_new(lambda: a.use(wrench, *at))
            a.sees("Place 10 Chemsynth Tanks")
    told("Wrench the Chemsynth Processor", solvent, row[9])
    walk(first)
    a.sees_new(lambda: a.use(wrench, first, y - 2))
    at = len(a.lines)
    a.press("start")
    a.wait(lambda: any("at least 5 of each" in s for s in a.lines[at:] + a.over + a.panels[-1:]), "a refusal without red")
    order(a, 916, "chemical r")
    a.sees_new(lambda: a.use(wrench, first, y - 2))
    a.press("start")

    def cells(p):
        return [p.cases[at] for at in row]
    for p in (a, b):
        p.wait(lambda: all(c[1] in colors and c[2] in colors for c in cells(p)), "ten chemicals")
    a.wait(lambda: cells(a) == cells(b), "the same for both")
    goal = [c[2] for c in cells(a)]
    b.sees_new(lambda: b.use(wrench, first, y - 2)) if abs(first - x) < 4 else None
    b.leave(), b.join("HARBOR")
    require(cells(a) == cells(b), "a visitor sees something else")
    uses = 0
    for n, at in enumerate(row):
        walk(at[0])
        while a.cases[at][1] != goal[n]:
            old, had = [c[1] for c in cells(a)], a.cases[at][1]
            if not a.bag.get(had):
                order(a, had, colors[had])
            held, uses = a.bag[had], uses + 1
            # A client stands still and is disconnected if nobody reads what it says for long.
            for p in (b, *others):
                while p.read(0):
                    pass
            a.over.clear()
            a.use(solvent, *at)

            def same():
                return any("does nothing on this tank" in s for s in a.over)
            a.wait(lambda: a.bag.get(had, 0) == held - 1 or same(), "a chemical less")
            if same():
                # The random chemical was the old one. That costs nothing.
                require(a.bag[had] == held and [c[1] for c in cells(a)] == old, "a refusal that costs something")
                require(uses < 150, "luck")
                continue
            if a.bag.get(made):
                break
            a.wait(lambda: [c[1] for c in cells(a)][:9] == old[:n] + old[n + 1:], "tanks that moved left")
            require(uses < 150, "luck")
        if a.bag.get(made):
            break
    for p in (a, b):
        p.wait(lambda: cells(p) == [("tank", 0, 0)] * 10, "empty tanks")
    require(a.bag.get(made) == 1 and a.bag.get(solvent) == 1, f"bag {a.bag}")
    print(f"Chemsynth: refusals, tanks, a visitor and a solution with {uses} uses passed.")


def forging(a, b, *others):
    """Alpha heats a forge and makes a necklace on the anvil. Bravo watches and may not."""
    forge, anvil, apron, fuel, tools, tooth, made, wrench = 3194, 3176, 3178, 3196, 3180, 3762, 3744, 32
    purse(a, (b, *others))
    names = {forge: "forge", anvil: "anvil", apron: "apron", fuel: "nuclear", tools: "smithing", tooth: "shark tooth"}
    for item, name in names.items():
        order(a, item, name)
    order(a, fuel, "nuclear")
    a.ask("/find necklace", "0 items", panel=True)
    door = a.map.index(6)
    x, y = door % a.width - 2, door // a.width - 1
    left, right = (x, y), (x + 1, y)
    require(a.layers[left] == a.layers[right] == (0, 0), "no free tiles")
    a.use(anvil, *left)
    a.wait(lambda: a.layers[left][0] == anvil, "an anvil")
    a.sees_new(lambda: a.use(tooth, *left))
    a.sees("Place a Forge right beside", "10 Shark Tooth, you have 10")
    a.use(forge, *right)
    for p in (a, b):
        p.wait(lambda: p.layers[right][0] == forge and p.cases[right] == ("forge", 0), "a cold forge")

    def told(p, text, act):
        p.over.clear()
        at = len(p.lines)
        act()
        p.wait(lambda: any(text in s for s in p.over + p.lines[at:]), f"{text!r} in {p.over + p.lines[at:]}")

    def work(p):
        p.sees_new(lambda: p.use(wrench, *left))
        p.press(f"forge.{made}")
    told(a, "need to wear", lambda: work(a))
    a.wear(apron)
    told(a, "hot enough", lambda: work(a))
    for n in range(1, 11):
        a.use(fuel, *right)
        # It may lose a degree or two while others are busy.
        for p in (a, b):
            p.wait(lambda: 100 * n - 10 <= p.cases[right][1] <= 100 * n, f"{100 * n} degrees, not {p.cases[right]}")
    order(a, fuel, "nuclear")
    a.use(fuel, *right)
    a.wait(lambda: a.cases[right][1] > 1050, "more than enough")
    b.leave(), b.join("HARBOR")
    require(1050 < b.cases[right][1] <= 1100, f"a visitor sees {b.cases[right]}")
    b.sees_new(lambda: b.use(wrench, *right))
    b.sees("Hot enough to work")
    told(b, "need to wear", lambda: work(b))
    told(a, "You forged a Shark-Tooth Necklace", lambda: work(a))
    a.wait(lambda: a.bag.get(made) == 1 and tooth not in a.bag and a.bag[tools] == 4, f"a necklace, not {a.bag}")
    for p in (a, b):
        p.wait(lambda: 950 < p.cases[right][1] <= 1000, f"a cooler forge, not {p.cases[right]}")
    print("Forge: heat, cooling, the apron, a missing forge, visitors and a necklace passed.")


def worming(a, b, *others):
    """Alpha raises a silkworm whose days last some seconds. Bravo watches and may not."""
    worm, antidote, toy, sweet, well, water, leash, wrench = 3316, 782, 3410, 3406, 2798, 822, 3628, 32
    machine, bolt, pet, thread, juice = 3354, 3338, 3634, 3320, 1662
    purse(a, (b, *others))
    names = {worm: "silkworm", antidote: "antidote", toy: "toy", sweet: "lollipop", juice: "spike juice", well: "well", leash: "leash", machine: "sewing"}
    for item, name in names.items():
        order(a, item, name)
    a.ask("/find leashed", "0 items", panel=True)
    door = a.map.index(6)
    x, y = door % a.width, door // a.width
    spot, spring, sewer = (x - 1, y), (x + 1, y), (x + 1, y - 1)
    for item, at in ((well, spring), (machine, sewer)):
        require(a.layers[at] == (0, 0), "no free tile")
        a.use(item, *at)
        a.wait(lambda: a.layers[at][0] == item, f"item {item}")

    def told(p, text, act):
        p.over.clear()
        at = len(p.lines)
        act()
        p.wait(lambda: any(text in s for s in p.over + p.lines[at:]), f"{text!r} in {p.over + p.lines[at:]}")

    def fetch():
        """Waits for the well, whose water comes every four seconds."""
        held, end = a.bag.get(water, 0), time.monotonic() + 15
        while a.bag.get(water, 0) == held:
            require(time.monotonic() < end, "a dry well")
            a.use(FIST, *spring)
            a.drain()
            if a.at(*spring):
                a.gather(*spring)
                a.drain()
    a.use(worm, *spot)
    began = time.monotonic()
    for p in (a, b):
        p.wait(lambda: p.layers[spot][0] == worm and p.cases[spot], "a silkworm")
        require(p.cases[spot][7:] == ((128, 128, 128), 0) and not p.cases[spot][2], f"a new one: {p.cases[spot]}")
    a.sees_new(lambda: a.use(wrench, *spot))
    a.sees("It has thread in", "young", "Rename", "Green: Sweet Lollipop")
    a.press("write", name="Anna 2")
    for p in (a, b):
        p.wait(lambda: p.cases[spot][1] == "Anna 2", "a new name")
    # Strangers may look, and nothing else.
    b.sees_new(lambda: b.use(wrench, *spot))
    require("Rename" not in b.sees("Anna 2"), "a button for a stranger")
    told(a, "grown and healthy", lambda: a.use(leash, *spot))
    told(a, "isn't sick", lambda: a.use(antidote, *spot))
    a.use(toy, *spot)
    for p in (a, b):
        p.wait(lambda: p.cases[spot][4], "a dance")
    # Without water it falls ill after a day, and is cured only with some in it.
    for _ in range(3):
        a.use(sweet, *spot)
    a.wait(lambda: a.cases[spot][7][1] > a.cases[spot][7][0] + 40, f"a greener one, not {a.cases[spot]}")
    fetch()
    time.sleep(max(0, began + WORM_DAY + 1 - time.monotonic()))
    b.leave(), b.join("HARBOR")
    require(b.cases[spot][1] == "Anna 2" and b.cases[spot][8] > 0, f"a visitor sees {b.cases[spot]}")
    told(a, "is thirsty", lambda: a.use(antidote, *spot))
    held = a.bag[water]
    a.use(water, *spot)
    a.wait(lambda: a.bag.get(water, 0) == held - 1, "a bucket less")
    a.use(sweet, *spot)
    told(a, "feels better", lambda: a.use(antidote, *spot))
    a.wait(lambda: a.cases[spot][8] == 0 and a.bag[antidote] == 4, f"a cure, not {a.cases[spot]}")
    # Its juice is yellow, so more of the green comes after it.
    a.use(juice, *spot)
    a.use(sweet, *spot)
    # Grown after two days. A punch takes the thread, and the next one only hits.
    fetch()
    a.use(water, *spot)
    time.sleep(max(0, began + 2 * WORM_DAY + 0.5 - time.monotonic()))
    told(b, "isn't yours", lambda: b.use(FIST, *spot))
    told(a, "made", lambda: a.use(FIST, *spot))
    a.wait(lambda: a.bag.get(thread) == 10, f"a full harvest of green thread, not {a.bag}")
    a.crack(*spot)
    require(a.layers[spot][0] == worm, "a worm that is gone")
    a.use(thread, *sewer)
    a.wait(lambda: a.bag.get(bolt) == 1 and a.bag[thread] == 6, f"a green bolt, not {a.bag}")
    held = a.bag[leash]
    a.use(leash, *spot)
    for p in (a, b):
        p.wait(lambda: p.layers[spot][0] == 0, "no worm")
    a.gather(*spot)
    a.wait(lambda: a.bag.get(pet) == 1 and a.bag[leash] == held - 1, f"a worm on a leash, not {a.bag}")
    print("Silkworm: name, strangers, toy, food, illness, cure, thread, a bolt and a leash passed.")


def mourning(a, b, *others):
    """Nobody cares for Alpha's silkworm. It dies, and leaves nothing."""
    worm, antidote, wrench = 3316, 782, 32
    purse(a, (b, *others))
    order(a, worm, "silkworm"), order(a, antidote, "antidote")
    door = a.map.index(6)
    spot = door % a.width - 1, door // a.width
    require(a.layers[spot] == (0, 0), "no free tile")
    a.use(worm, *spot)
    a.wait(lambda: a.layers[spot][0] == worm, "a silkworm")
    # Ill after one day and dead after three. Broken alive it would come back as a new one.
    time.sleep(3 * WORM_DAY + 1)
    b.leave(), b.join("HARBOR")
    require(b.cases[spot][2], f"a visitor sees {b.cases[spot]}")
    a.sees_new(lambda: a.use(wrench, *spot))
    a.sees("It is dead")
    a.over.clear()
    a.use(antidote, *spot)
    a.wait(lambda: any("is dead" in s for s in a.over), f"a refusal, not {a.over}")
    a.crack(*spot), a.crack(*spot)
    a.use(FIST, *spot)
    for p in (a, b):
        p.wait(lambda: p.layers[spot][0] == 0, "no dead worm")
    a.drain()
    require(not a.at(*spot) and worm not in a.bag, f"a dead worm left {a.at(*spot)}, bag {a.bag}")
    print("Silkworm: illness, death, a visitor, a refusal and breaking passed.")


def enchanting(a, b, c, *others):
    """Alpha uses potions on herself and on Bravo, and throws things. Charlie watches."""
    clover, coin, snow, balloon, tan, antidote, juice, love = 528, 752, 1368, 3064, 3742, 782, 1662, 384
    plain, bronze, icy, pink = 0x8295C3FF, 0x24981FFF, 0xFF6464FF, 0x9696FFFF
    purse(a, (b, c, *others))
    # Everybody else leaves, so that only two can be hit.
    for p in others:
        p.leave()
    names = {clover: "lucky clover", coin: "flipping coin", snow: "snowball", balloon: "water balloon",
             tan: "spray tan", antidote: "antidote", juice: "spike juice", love: "valentine"}
    for item, name in names.items():
        order(a, item, name)
    a.ask("/find experience potion", "5000", panel=True)
    aside(b, a)
    own, hers = (a.stands[n] for n in ("Alpha", "Bravo"))
    require(own != hers, "two players at one place")
    me, her = int(a.ids["Alpha"]), int(a.ids["Bravo"])

    def looks(who, skin=plain, bits=0, gravity=1000.0):
        for p in (a, b, c):
            def seen():
                raw = p.looks[who]
                return p.skins[who], struct.unpack_from("<I", raw, 24)[0], struct.unpack_from("<f", raw, 40)[0]
            p.wait(lambda: seen() == (skin, bits, gravity), f"a look {(skin, bits, gravity)}, not {seen()}")

    def refused(p, item, at, why):
        p.over.clear()
        held = p.bag.get(item, 0)
        time.sleep(0.3)
        p.use(item, *at)
        p.wait(lambda: any(why in s for s in p.over), f"{why!r} in {p.over}")
        require(p.bag.get(item, 0) == held, "something was used up")

    def spend(item, at=own):
        held = a.bag[item]
        time.sleep(0.3)
        a.use(item, *at)
        a.wait(lambda: a.bag.get(item, 0) == held - 1, f"one less of {item}")
    c.leave()
    looks_of = (a, b)
    # Things need somebody at the place where they are used.
    refused(a, tan, (own[0], own[1] - 3), "Must be used on a person")
    at = len(a.lines)
    spend(tan)
    a.hears("Spray Tan: a spray tan for 30m", at)
    spend(clover)
    for p in looks_of:
        p.wait(lambda: p.skins[me] == bronze and struct.unpack_from("<I", p.looks[me], 24)[0] == 1 << 15, "a tan and sparkles")
    a.ask("/profile", r"Effect: a spray tan, 29m", panel=True)
    require("Effect: luck" in a.panels[-1], a.panels[-1])
    # A visitor sees both, and they last until they end.
    c.join("HARBOR")
    looks(me, bronze, 1 << 15)
    # What is thrown hits somebody else, and only for a moment.
    c.leave()
    at = len(b.lines)
    refused(a, snow, own, "somebody else")
    spend(snow, hers)
    b.hears("Alpha used Snowball on you: frozen", at)
    for p in looks_of:
        p.wait(lambda: p.skins[her] == icy and struct.unpack_from("<I", p.looks[her], 24)[0] == 1 << 11, "ice")
    refused(a, snow, hers, "Leave Bravo alone")
    b.hears("It is over: frozen", at)
    for p in looks_of:
        p.wait(lambda: p.skins[her] == plain and struct.unpack_from("<I", p.looks[her], 24)[0] == 0, "no ice")
    at = len(b.lines)
    spend(love, hers)
    b.hears("Bravo is now Alpha's valentine", at)
    b.wait(lambda: b.skins[her] == pink, "a blush")
    b.bubbles.clear()
    spend(coin)
    b.wait(lambda: any(s in ("HEADS", "TAILS") for s in b.bubbles), "a coin")
    a.wait(lambda: a.bag[juice] == 5, "juice")
    spend(juice)
    a.wait(lambda: struct.unpack_from("<I", a.looks[me], 24)[0] == 1 << 15 | 1 << 10, "a shield")
    # An antidote ends everything at once.
    spend(antidote)
    for p in looks_of:
        p.wait(lambda: p.skins[me] == plain and struct.unpack_from("<I", p.looks[me], 24)[0] == 0, "no effects")
    # Whoever does not read somebody is not hit by them either.
    b.ask("/ignore Alpha", "no longer read")
    spend(balloon)
    refused(a, balloon, hers, "don't want anything from you")
    print("Effects: a tan, luck, ice, a rest, a valentine, a coin, a shield, an antidote, later visitors and refusals passed.")


def dyeing(a, b, *others):
    """Alpha chooses a skin and dyes hair and eyes at the right places. Bravo watches."""
    tub, mirror, hair, shampoo, drops = 230, 5468, 3822, 3830, 5458
    purse(a, others)
    for item, name in {tub: "bathtub", mirror: "mirror", hair: "hair dye", shampoo: "shampoo", drops: "eye drops"}.items():
        order(a, item, name)
    me, own = int(a.ids["Alpha"]), a.stands["Alpha"]
    # Nothing can be built at the entrance, so she takes a step aside.
    own = own[0] - 1, own[1]
    require(a.layers[own] == (0, 0), "no free tile")
    frame = bytearray(61)
    frame[0] = 4
    frame[28:44] = struct.pack("<ffff", own[0] * 32 + 6.0, own[1] * 32 + 2.0, 0.0, 0.0)
    time.sleep(0.3)
    a.send(bytes(frame))
    light, tan = 0xC8E5FFFF, 0x8295C3FF

    def looks(*players, skin=light, pupils=0, hair=0, eyes=0):
        for p in players or (a, b):
            def seen():
                raw = p.looks.get(me) or bytes(61)
                return p.skins.get(me), *struct.unpack_from("<I", raw, 12), *struct.unpack_from("<II", raw, 48)
            p.wait(lambda: seen() == (skin, pupils, hair, eyes), f"colors {(skin, pupils, hair, eyes)}, not {seen()}")

    def use(item, at=own):
        time.sleep(0.3)
        a.use(item, *at)

    def refused(item, why, at=own):
        a.over.clear()
        held = a.bag[item]
        use(item, at)
        a.wait(lambda: any(why in s for s in a.over), f"{why!r} in {a.over}")
        require(a.bag[item] == held, "something was used up")
    # Clients send the color of their own picker, and nothing else is a skin.
    for wrong in ("1", "red", str(0xFF0000FF)):
        time.sleep(0.6)
        a.text(f"action|setSkin\ncolor|{wrong}")
    time.sleep(0.6)
    a.text(f"action|setSkin\ncolor|{light - (1 << 32)}")
    looks()
    require(tan not in (a.skins[me], b.skins[me]), "the old skin")
    refused(hair, "outside the Bathtub")
    refused(drops, "Bathroom Mirror")
    use(tub)
    a.wait(lambda: a.layers[own][0] == tub, "a bathtub")
    refused(shampoo, "already clean")
    refused(hair, "used on yourself", (own[0], own[1] - 3))
    use(hair)
    looks(hair=0xEFEFFFFF)
    use(hair)
    looks(hair=0xDFDFFFFF)
    use(shampoo)
    looks()
    use(hair)
    looks(hair=0xEFEFFFFF)
    a.crack(*own), a.crack(*own)
    use(FIST)
    a.wait(lambda: a.layers[own][0] == 0, "no bathtub")
    use(mirror)
    a.wait(lambda: a.layers[own][0] == mirror, "a mirror")
    use(drops)
    looks(hair=0xEFEFFFFF, eyes=0xEFEFFFFF)
    # Both stay for whoever comes later, and after coming back.
    b.leave(), b.join("HARBOR")
    looks(b, hair=0xEFEFFFFF, eyes=0xEFEFFFFF)
    a.leave(), a.join("HARBOR")
    me = int(a.ids["Alpha"])
    looks(hair=0xEFEFFFFF, eyes=0xEFEFFFFF)
    print("Colors: a skin, wrong ones, hair, shampoo, eyes, wrong places, a visitor and coming back passed.")


def angling(a, b, *others):
    """Alpha fills a tile with water, fishes in it and sells the catch. Bravo watches."""
    rod, worm, fish, well, water = 2912, 2914, 3034, 2798, 822
    wet, splash = 0x04000000, 34
    purse(a, others)
    for item, name in {rod: "fishing rod", worm: "wiggly worm", well: "well"}.items():
        order(a, item, name)
    a.ask("/find mahi", "0 items", panel=True)
    me, own = int(a.ids["Alpha"]), a.stands["Alpha"]
    lake, spring = (own[0] + 1, own[1]), (own[0] - 1, own[1])
    for at in (lake, spring):
        require(a.layers[at] == (0, 0), "no free tile")

    def refused(item, why, at=lake):
        a.over.clear()
        held = a.bag.get(item, 0)
        time.sleep(0.3)
        a.use(item, *at)
        a.wait(lambda: any(why in s for s in a.over), f"{why!r} in {a.over}")
        require(a.bag.get(item, 0) == held, "something was used up")
    refused(worm, "no water")
    a.use(well, *spring)
    # Punches on a well that has nothing yet would break it.
    time.sleep(4.5)
    end = time.monotonic() + 15
    while not a.bag.get(water):
        require(time.monotonic() < end, "a dry well")
        a.use(FIST, *spring)
        a.drain()
        if a.at(*spring):
            a.gather(*spring)
            a.drain()
    held = a.bag[water]
    a.use(water, *lake)
    for p in (a, b):
        p.wait(lambda: p.decor.get(lake) == wet, "water")
    a.wait(lambda: a.bag.get(water, 0) == held - 1, "a bucket less")
    refused(worm, "fishing rod")
    a.ask("/wardrobe", "Fishing Rod", panel=True)
    a.press(f"wear.{rod}")
    a.wait(lambda: rod in a.worn.get(me, []), "a rod")

    def cast():
        """Casts and waits for a splash."""
        a.sparks.clear()
        time.sleep(0.3)
        a.use(worm, *lake)
        for p in (a, b):
            p.wait(lambda: p.lines_out.get(me) == lake, f"a line, not {p.lines_out}")

    def reel(text):
        at = len(a.lines)
        a.over.clear()
        time.sleep(0.05)
        a.use(FIST, *lake)
        a.wait(lambda: any(text in s for s in a.over + a.lines[at:]), f"{text!r} in {a.over + a.lines[at:]}")
        for p in (a, b):
            p.wait(lambda: p.lines_out.get(me) is None, "a line that is gone")
        return a.lines[at:]
    # Too early there is nothing on it. A visitor sees the line that is out.
    cast()
    reel("nothing on the line")
    cast()
    b.leave(), b.join("HARBOR")
    b.wait(lambda: b.lines_out.get(me) == lake, "a line for a visitor")
    a.wait(lambda: splash in a.sparks, "a bite", seconds=40)
    said = reel("You caught a")
    pounds = int(re.search(r"a (\d+) lb\. Mahi Mahi", " ".join(said))[1])
    a.wait(lambda: a.bag.get(fish) == pounds, f"{pounds} pounds, not {a.bag}")
    # Whoever moves has no line any more.
    cast()
    frame = bytearray(61)
    frame[0] = 4
    frame[28:44] = struct.pack("<ffff", own[0] * 32 + 26.0, own[1] * 32 + 2.0, 0.0, 0.0)
    a.over.clear()
    a.send(bytes(frame))
    a.wait(lambda: any("Sit still" in s for s in a.over), "a line that broke")
    b.wait(lambda: b.lines_out.get(me) is None, "no line")
    # The market pays by weight, and what is too light stays.
    if pounds < 15:
        a.ask("/fish", f"{pounds} lb. Mahi Mahi", panel=True)
        require("sell" not in re.findall(r"add_button\|(\w+)", a.panels[-1]), "gems for a small fish")
    else:
        gems = a.credits
        a.ask("/fish", f"Sell all for {pounds // 15} gems", panel=True)
        a.press("sell")
        a.wait(lambda: a.credits == gems + pounds // 15 and not a.bag.get(fish), f"{pounds // 15} gems, not {a.credits - gems}")
        a.sees("You sold your fish", "You have no fish")
    # Water can be taken out again.
    if a.bag.get(water):
        a.use(water, *lake)
        b.wait(lambda: not b.decor.get(lake), "a dry tile")
    print("Fishing: water, a rod, casting, too early, a bite, a catch, moving, a visitor and the market passed.")


class Unlucky(Exception):
    """Fights are fair, so all of them can be lost. Nothing is wrong then."""


def taming(a, b, c):
    """Alpha and Bravo make pets and fight a trainer, a gym and each other. Charlie watches."""
    cage, leash, trainer, whistle, medal, whale = 3548, 3552, 3554, 3676, 3672, 3674
    earth, air = (1552, 3216, 1742), (2762, 1540, 876)
    names = {1552: "pet bunny", 3216: "moose cap", 1742: "puppy leash", 2762: "pineapple kite", 1540: "mid-pacific owl",
             876: "chick leash", cage: "battle pet cage", leash: "battle leash", whistle: "trainer whistle"}
    a.ask("/find trainer medal", "0 items", panel=True)
    a.ask("/pets", "nobody on your leash", panel=True)
    with ThreadPoolExecutor() as both:
        list(both.map(lambda p: [order(p, item, name) for item, name in names.items()], (a, b)))
    x, y = a.stands["Alpha"]
    ids = {a: int(a.ids["Alpha"])}
    # Bravo has a world to keep a cage in as well.
    b.leave(), b.join("KENNELB")

    def tame(p, spot):
        """Both pets, from an empty cage to the leash."""
        def refused(item, why):
            p.over.clear()
            time.sleep(0.3)
            p.use(item, *spot)
            p.wait(lambda: any(why in s for s in p.over), f"{why!r} in {p.over}")
        require(p.layers[spot] == (0, 0), "no free tile")
        p.use(cage, *spot)
        p.wait(lambda: p.cases.get(spot) == ("cage", "", (0, 0, 0)), "an empty cage")
        for n, powers in enumerate((earth, air)):
            for k, item in enumerate(powers):
                gems = p.credits
                time.sleep(0.3)
                if k:
                    p.sees_new(lambda: p.use(item, *spot))
                else:
                    # The picker of clients sends no button.
                    p.sees_new(lambda: p.use(32, *spot))
                    page = p.sees("Battle Pet Cage", "critter")
                    token = re.search(r"end_dialog\|([^|]+)\|", page)[1]
                    p.sees_new(lambda: p.text(f"action|dialog_return\ndialog_name|{token}\ncritter|{item}\n"))
                p.sees("Make a battle pet", "and 100 gems" if k else "This costs")
                p.press("yes")
                shown = tuple((powers[:k + 1] + (0, 0, 0))[:3])
                p.wait(lambda: p.cases[spot][2] == shown, f"{shown} in {p.cases.get(spot)}")
                p.wait(lambda: not p.bag.get(item) and (not k or p.credits == gems - 100), "the price")
            refused(FIST, "There is a pet in it")
            time.sleep(0.3)
            p.sees_new(lambda: p.use(32, *spot))
            p.press("write", name=["Rex", "Tweety"][n])
            p.wait(lambda: p.cases[spot][1] == ["Rex", "Tweety"][n], "a name")
            p.sees_new(lambda: p.use(32, *spot))
            p.press("leash")
            p.wait(lambda: p.cases[spot] == ("cage", "", (0, 0, 0)), "a cage that is empty again")
    # In two worlds, so at the same time.
    with ThreadPoolExecutor() as both:
        list(both.map(tame, (a, b), ((x + 1, y), (b.stands["Bravo"][0] + 1, b.stands["Bravo"][1]))))
    b.leave(), b.join("HARBOR")
    # Without the leash nobody fights. With it everyone sees the pet.
    a.ask("/pets", "Rex", panel=True)
    a.sees("Tweety", "Wear your Battle Leash")
    a.wear(leash)
    for p in (a, b, c):
        p.wait(lambda: p.pets.get(ids[a]) == earth[0], f"a pet, not {p.pets}")
    a.ask("/pets", "It fights first", panel=True)
    a.press("first")
    c.wait(lambda: c.pets.get(ids[a]) == air[0], "the other pet")
    a.ask("/pets", "Rex", panel=True)
    a.press("first")
    c.wait(lambda: c.pets.get(ids[a]) == earth[0], "the first pet")
    c.leave(), c.join("HARBOR")
    c.wait(lambda: c.pets.get(ids[a]) == earth[0], "a pet for a visitor")
    # A visitor may look at the cage, and not more.
    spot = (x + 1, y)
    c.sees_new(lambda: c.use(32, *spot))
    c.sees("Battle Pet Cage", "Only the owner")
    require("critter" not in c.panels[-1], "a cage that a visitor may use")

    def choose(p):
        """Presses the power that hits hardest. If all of them rest, the other pet takes over.
        Every trainer loses at least half of the fights against this, and one of them nearly
        none against somebody who waits instead. False once it is over."""
        page = p.panels[-1]
        if not re.search(r"\|forfeit\|", page):
            return False
        best = [(int(n or 0), key) for key, n in re.findall(r"add_button\|(use\.\d)\|[^|]*?: (?:(\d+) damage)?", page)]
        p.sees_new(lambda: p.press(max(best)[1] if best else "swap" if "|swap|" in page else "wait"))
        return True

    # A trainer comes for a whistle and leaves a medal.
    stage = (x - 1, y)
    a.use(whistle, *stage)
    for p in (a, b):
        p.wait(lambda: (p.cases.get(stage) or "?")[0] == "trainer", "a trainer")
    a.wait(lambda: not a.bag.get(whistle), "a whistle that is gone")
    for tries in range(6):
        if tries:
            a.ask("/pets", "Bandages: ", panel=True)
            a.press("bandage")
            a.sees("feel great")
        time.sleep(0.3)
        a.sees_new(lambda: a.use(32, *stage))
        a.sees("Pet Trainer", "Battle me!")
        a.press("fight")
        a.sees("Round 1 of", "The battle begins")
        while choose(a):
            pass
        if "You won!" in a.panels[-1]:
            break
        require("You lost" in a.panels[-1] or "Nobody won" in a.panels[-1], a.panels[-1])
    else:
        raise Unlucky("six lost fights, and no bandage left")
    a.sees("You won!", "You got a Pet Trainer Medal")
    for p in (a, b):
        p.wait(lambda: p.layers[stage][0] == 0 and not p.cases.get(stage), "a trainer who left")
    a.wait(lambda: a.bag.get(medal) == 1, "a medal")
    # What was lost stays lost.
    a.ask("/pets", "Fights won: 1", panel=True)
    a.press("gyms")
    a.sees("Terraforge", "needs all badges")
    a.press("gym.6")
    a.sees("Claw McFang", "Only those with all six badges")
    b.wear(leash)
    b.wait(lambda: b.pets.get(int(b.ids["Bravo"])) == earth[0], "the pet of Bravo")
    b.ask("/pets", "Rex", panel=True)
    b.press("gyms")
    b.sees("Terraforge")
    b.press("gym.0")
    b.sees("Old Marl")
    b.press("fight")
    b.sees("Old Marl", "Round 1 of")
    for _ in range(3):
        choose(b)
    if re.search(r"\|forfeit\|", b.panels[-1]):
        b.press("forfeit")
    b.sees("You lost|You won")
    # The next trainer has something for a medal. Nothing is left of one that is sent away.
    order(a, whistle, "trainer whistle")
    a.use(whistle, *stage)
    a.wait(lambda: a.layers[stage][0] == trainer, "another trainer")
    a.sees_new(lambda: a.use(32, *stage))
    a.press("shop")
    a.sees("1 medals", f"buy.{whale}")
    a.press(f"buy.{whale}")
    a.wait(lambda: a.bag.get(whale) == 5 and not a.bag.get(medal), "five Whale Blocks")
    held = dict(a.bag)
    a.crack(*stage)
    a.crack(*stage)
    a.use(FIST, *stage)
    a.wait(lambda: a.layers[stage][0] == 0, "nobody there")
    a.drain()
    require(a.bag == held and not any(o[0] == trainer for o in a.objects.values()), "a trainer to hold")
    # Two players, who both choose.
    for p in (a, b):
        p.ask("/pets", "Rex", panel=True)
        if "|bandage|" in p.panels[-1]:
            p.press("bandage")
            p.sees("feel great")
    b.sees_new(lambda: a.ask("/petbattle bravo", "has a minute", panel=True))
    b.sees("Alpha wants a pet battle")
    a.sees_new(lambda: b.press("accept"))
    a.sees("Alpha against Bravo", "Round 1 of")
    b.sees("Bravo against Alpha", "Round 1 of")
    a.press("use.2")
    a.sees("Waiting for Bravo")
    a.sees_new(lambda: b.press("use.2"))
    for p in (a, b):
        p.sees("Round 2 of", "Rex uses Pounce", "Life 91 of 100")
    # Whoever leaves gives up.
    at = len(c.lines)
    b.sees_new(lambda: a.leave())
    b.sees("You won!", "Alpha gave up")
    c.hears("Bravo won a pet battle against Alpha", at)
    a.join("HARBOR")
    b.wait(lambda: b.pets.get(ids[a]) or int(b.ids["Alpha"]) in b.pets, "the pet of Alpha")
    a.ask("/pets", "Life 91 of 100", panel=True)
    # A pet goes back into its cage with what it lost, and is set free.
    a.sees_new(lambda: a.use(32, *spot))
    a.press("bring.0")
    a.wait(lambda: a.cases[spot] == ("cage", "Rex", earth), f"Rex, not {a.cases.get(spot)}")
    a.ask("/pets", "Tweety", panel=True)
    require("Rex" not in a.panels[-1], "a pet in two places")
    a.sees_new(lambda: a.use(32, *spot))
    a.press("free")
    a.sees("leaves for ever")
    a.press("yes")
    a.wait(lambda: a.cases[spot] == ("cage", "", (0, 0, 0)), "nobody in the cage")
    print("Battle pets: cages, powers, names, a leash, a trainer, a medal, a gym, a duel, giving up and setting free passed.")


def painting(a, b, *others):
    """Alpha paints, glues, turns and burns blocks, and sprays a tree. Bravo watches and may not."""
    brush, red, varnish, glue, spatula, lighter, spray = 3494, 3478, 3492, 1866, 2966, 3062, 228
    arrow, torch, well, water, seed = 482, 696, 2798, 822, 3
    crimson, glued, burning, left = 0x20000000, 0x08000000, 0x10000000, 0x00200000
    purse(a, others)
    order(b, glue, "glue")
    for item, name in {brush: "paintbrush", red: "bucket - red", varnish: "varnish", glue: "glue", spatula: "spatula",
                       lighter: "lighter", spray: "grow spray", arrow: "big arrow", torch: "torch", well: "well"}.items():
        order(a, item, name)
    door = a.map.index(6)
    x, y = door % a.width, door // a.width
    spot, spring = (x - 1, y), (x + 1, y)
    for at in (spot, spring):
        require(a.layers[at] == (0, 0), "no free tile")

    def use(item, at=None, extra=None):
        time.sleep(0.3)
        a.use(item, *(at or spot), extra)

    def shows(look, *players):
        for p in players or (a, b):
            p.wait(lambda: p.decor.get(spot, 0) == look, f"a look {look:x}, not {p.decor.get(spot, 0):x}")

    def refused(p, item, why):
        p.over.clear()
        time.sleep(0.3)
        p.use(item, *spot)
        p.wait(lambda: any(why in s for s in p.over), f"{why!r} in {p.over}")
    use(well, spring)
    # A block looks where the player looks, and a spatula turns it.
    use(arrow)
    a.wait(lambda: a.layers[spot][0] == arrow, "an arrow")
    shows(0)
    use(spatula)
    shows(left)
    # Without a brush in the hand paint is only paint.
    refused(a, red, "Paintbrush")
    a.ask("/wardrobe", "Paintbrush", panel=True)
    a.press(f"wear.{brush}")
    a.wait(lambda: brush in a.worn.get(int(a.ids["Alpha"]), []), "a brush")
    use(red)
    shows(left | crimson)
    refused(a, red, "already painted")
    require(a.bag[red] == 4, f"paint that was wasted, {a.bag}")
    use(glue)
    shows(left | crimson | glued)
    use(lighter)
    shows(left | crimson | glued | burning)
    # Everybody who comes later sees all of it, and a stranger may change nothing.
    b.leave(), b.join("HARBOR")
    shows(left | crimson | glued | burning, b)
    held = a.bag.get(water, 0)
    end = time.monotonic() + 15
    while a.bag.get(water, 0) == held:
        require(time.monotonic() < end, "a dry well")
        a.use(FIST, *spring)
        a.drain()
        if a.at(*spring):
            a.gather(*spring)
            a.drain()
    refused(b, glue, "may not")
    use(water)
    shows(left | crimson | glued)
    use(varnish)
    shows(left | glued)
    # The look is gone with the block.
    a.crack(*spot), a.crack(*spot)
    use(FIST)
    a.wait(lambda: a.layers[spot][0] == 0, "no arrow")
    shows(0)
    a.gather(*spot)
    use(arrow, extra={16: 0x10})
    a.wait(lambda: a.layers[spot][0] == arrow, "another arrow")
    shows(left)
    a.crack(*spot), a.crack(*spot)
    use(FIST)
    a.wait(lambda: a.layers[spot][0] == 0, "no arrow again")
    # A switch keeps its paint when it is turned.
    use(torch)
    a.wait(lambda: a.layers[spot][0] == torch, "a torch")
    use(red)
    shows(crimson)
    a.crack(*spot)
    a.wait(lambda: spot in a.on, "a torch that is on")
    shows(crimson)
    refused(a, spray, "growing tree")
    # The punch that turned it was the first of three, unless it healed.
    for _ in range(6):
        if a.layers[spot][0] == torch:
            use(FIST)
            a.read(0.3)
    require(a.layers[spot][0] == 0, "a torch that is still there")
    a.gather(*spot)
    # Higher up, where nobody stands.
    spot = x - 1, y - 2
    require(a.layers[spot] == (0, 0), "no free tile above")
    a.buy("dirt")
    # Dirt leaves a seed now and then. Its tree takes seconds, and the spray gives an hour.
    packs = 1
    while not a.bag.get(seed):
        # One pack in forty has none.
        if not a.bag.get(DIRT):
            require(packs < 5, "no seed in all the dirt")
            a.buy("dirt")
            packs += 1
        use(DIRT)
        a.wait(lambda: a.layers[spot][0] == DIRT, "dirt")
        a.crack(*spot), a.crack(*spot)
        use(FIST)
        a.wait(lambda: a.layers[spot][0] == 0, "no dirt")
        a.drain()
        if a.at(*spot):
            a.gather(*spot)
            a.drain()
    use(seed)
    a.wait(lambda: a.trees[spot], "a tree")
    at = len(a.lines)
    use(spray)
    a.hears("Dirt Tree grew to full size", at)
    b.wait(lambda: b.trees[spot] and b.trees[spot][0] == 4, f"a ripe tree, not {b.trees[spot]}")
    refused(a, spray, "already bloomed")
    print("Decoration: turning, a brush, paint, glue, fire, water, varnish, facing, a switch, visitors and strangers passed.")


def asking(a, b, c):
    """Alpha sets up a door with a password and a gateway. Bravo and Charlie are strangers."""
    door, gateway, wrench = 762, 1682, 32
    for item, name in ((door, "password door"), (gateway, "gateway")):
        a.ask(f"/find {name}", "1 items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 10, name)
    middle = a.map.index(6)
    y = middle // a.width
    first, second = (middle % a.width - 1, y), (middle % a.width + 1, y)
    require(a.layers[first] == a.layers[second] == (0, 0), "no free tiles")

    def put(x, y):
        return (x * 32 + 6.0, y * 32 + 2.0)

    def setup(spot, **fields):
        time.sleep(0.4)
        a.sees_new(lambda: a.use(wrench, *spot))
        # Clients send every field of a dialog.
        rest = {f"{kind}{n}": "" for kind in ("label", "way") for n in range(1, 6)} if "story" in fields else {}
        a.press("write", **rest | fields)

    def refused(p, act, text):
        p.drain()
        at = len(p.over)
        act()
        p.wait(lambda: any(text in s for s in p.over[at:]), f"{text!r} in {p.over[at:]}")

    def asked(p, spot, text):
        """Walks into a door, can move again at once, and reads the question."""
        p.drain()
        free, puts = p.thawed, len(p.puts)
        p.sees_new(lambda: p.enter(*spot))
        require(text in p.panels[-1] and len(p.puts) == puts, p.panels[-1])
        p.wait(lambda: p.thawed > free, "release")
    for item, spot in ((door, first), (gateway, second)):
        time.sleep(0.4)
        a.use(item, *spot)
        for p in (a, b, c):
            p.wait(lambda: p.doors.get(spot) == ("", False), "a new door")
    for p in (b, c):
        a.ask(f"/pull {p.name}", "You pulled")
    refused(b, lambda: b.enter(*first), "no password yet")
    refused(b, lambda: b.enter(*second), "leads nowhere yet")
    setup(second, name="Tower", id="tower", open="1", story="Where to?", label1="Vault", way1=":vault", label2="Far away", way2="nowhere99")
    a.wait(lambda: a.doors[second] == ("Tower", False), "a gateway with a name")
    refused(a, lambda: setup(first, name="Vault", to=":tower", id="vault", open="1", password="two words"), "password")
    setup(first, name="Vault", to=":tower", id="vault", open="1", password="Sesame")
    for p in (a, b, c):
        p.wait(lambda: p.doors[first] == ("Vault", False), "a door with a name")
    a.sees_new(lambda: a.use(wrench, *first))
    require("It has a password" in a.panels[-1] and "esame" not in a.panels[-1].lower().replace("password", ""), a.panels[-1])
    # Without a new password the old one stays.
    a.press("write", name="Vault", to=":tower", id="vault", open="1", password="")
    a.drain()
    asked(b, first, "The door requires a password")
    refused(b, lambda: b.press("enter", password="wrong"), "Wrong password")
    asked(b, first, "The door requires a password")
    at = len(b.puts)
    b.press("enter", password="SESAME")
    b.wait(lambda: put(*second) in b.puts[at:], "the way through the door")
    # The owner needs no password.
    a.drain()
    at = len(a.puts)
    a.enter(*first)
    a.wait(lambda: put(*second) in a.puts[at:], "the way of the owner")
    asked(b, second, "Where to?")
    require("Vault" in b.panels[-1] and "NOWHERE" not in b.panels[-1], b.panels[-1])
    at = len(b.puts)
    b.press("way.0")
    b.wait(lambda: put(*first) in b.puts[at:], "the first way")
    # The other door is two tiles away, which is too far. Alpha stands next to it.
    refused(b, lambda: b.enter(*second), "too far away")
    a.ask("/pull Bravo", "You pulled")
    asked(b, second, "Where to?")
    refused(b, lambda: b.press("way.1"), "no such world")
    # A way that was taken away meanwhile leads nowhere.
    asked(c, second, "Where to?")
    old = c.panels[-1]
    setup(second, name="Tower", id="tower", open="1", story="", label1="Vault", way1=":vault")
    a.drain()
    refused(c, lambda: c.press("way.1", old), "gateway changed")
    # Whoever guesses has to wait.
    for n in range(5):
        asked(c, first, "The door requires a password")
        refused(c, lambda: c.press("enter", password=f"guess{n}"), "Wrong password")
    asked(c, first, "The door requires a password")
    refused(c, lambda: c.press("enter", password="sesame"), "Too many wrong passwords")
    # A locked one does not even ask.
    setup(first, name="Vault", to=":tower", id="vault", open="0", password="")
    c.wait(lambda: c.doors[first] == ("Vault", True), "a lock")
    refused(c, lambda: c.enter(*first), "door is locked")
    for spot in (first, second):
        time.sleep(0.4)
        a.crack(*spot)
        a.crack(*spot)
        a.use(FIST, *spot)
        for p in (a, b, c):
            p.wait(lambda: p.doors.get(spot) is None, "a broken door")
    print("Passwords and gateways: questions, secrets, wrong guesses, ways, old pages, locks and breaking passed.")


def dressing(a, b, c):
    """Alpha dresses a mannequin and swaps clothes with it. Bravo watches, Charlie comes later."""
    stand, jeans, pickaxe, wall, wrench = 1420, 48, 98, 14, 32
    me = int(a.ids["Alpha"])
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    for item, name, count in ((stand, "mannequin", 10), (jeans, "jeans", 1), (pickaxe, "pickaxe", 1),
                              (wall, "cave background", 10)):
        a.ask(f"/find {name}", "1 items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == count, name)
    b.ask("/find jeans", "1 items", panel=True)
    b.press(f"buy.{jeans}")
    b.wait(lambda: b.bag.get(jeans) == 1, "jeans")

    def use(p, item):
        time.sleep(0.4)
        p.use(item, x, y)

    def shows(*players, text="", pants=0, hand=0):
        want = (text, 0, 0, pants, 0, 0, hand, 0, 0, 0)
        for p in players:
            p.wait(lambda: p.cases[x, y] == want, f"{want} for {p.name}, not {p.cases[x, y]}")

    def wears(*players, pants=0, hand=0):
        for p in players:
            p.wait(lambda: p.worn.get(me) == [0, 0, pants, 0, 0, hand, 0, 0, 0], f"clothes for {p.name}")

    def look(p):
        time.sleep(0.4)
        p.sees_new(lambda: p.use(wrench, x, y))
        return p.panels[-1]
    use(a, stand)
    shows(a, b, c)
    require("None!" in look(b) and "swap" not in b.panels[-1], b.panels[-1])
    b.over.clear()
    use(b, jeans)
    b.wait(lambda: any("Only the owner can place" in s for s in b.over), "a refusal")
    # A wall goes behind it, and clothes go on it.
    use(a, wall)
    a.wait(lambda: a.layers[x, y] == (stand, wall), "a wall behind it")
    use(a, jeans)
    shows(a, b, c, pants=jeans)
    a.wait(lambda: jeans not in a.bag, "jeans that left the bag")
    look(a)
    # Clients send every check of a page, chosen or not.
    a.press("write", text="Summer look", item_0=0)
    a.wait(lambda: a.cases[x, y][0].startswith("Summer"), "a sign")
    text = a.cases[x, y][0]
    shows(b, c, text=text, pants=jeans)
    c.leave()
    c.join("HARBOR")
    shows(c, text=text, pants=jeans)
    require("`2Jeans``" in look(c) and "Summer" in c.panels[-1], c.panels[-1])
    # Alpha holds a pickaxe and leaves with the jeans.
    a.ask("/wardrobe", "Wear Pickaxe", panel=True)
    a.press(f"wear.{pickaxe}")
    wears(a, b, hand=pickaxe)
    look(a)
    page = a.panels[-1]
    a.press("swap")
    shows(a, b, c, text=text, hand=pickaxe)
    wears(a, b, c, pants=jeans)
    a.wait(lambda: a.bag.get(jeans) == 1 and pickaxe not in a.bag, "swapped clothes")
    a.press("swap", page)
    a.drain()
    shows(a, text=text, hand=pickaxe)
    # A punch of the owner takes it off, and one of others does nothing.
    b.over.clear()
    use(b, FIST)
    b.wait(lambda: any("Empty the Mannequin" in s for s in b.over), "a refusal")
    use(a, FIST)
    shows(a, b, c, text=text)
    a.wait(lambda: a.bag.get(pickaxe) == 1, "a pickaxe that came back")
    time.sleep(0.4)
    for _ in range(2):
        a.crack(x, y)
    use(a, FIST)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y] == (0, wall) and p.cases[x, y] is None, "only the wall")
    print("Mannequins: dressing, sign, swapping, punches, rights, visitors and breaking passed.")


def purchase(player, tab, key, times=1):
    """Buys from the store of the original game."""
    for _ in range(times):
        pages = raw_packets(player)
        time.sleep(0.6)
        player.text(f"action|buy\nitem|{tab}_menu")
        player.wait(lambda: any(b"OnStoreRequest" in p for p in pages), "a store page")
        found = next(p for p in pages if b"OnStoreRequest" in p).decode("latin1")
        left = player.credits
        player.text("action|buy\nitem|" + re.search(rf"kelp_{key}_[0-9a-f]{{16}}", found)[0])
        player.wait(lambda: player.credits < left, f"a purchase of {key}")


def vending(a, b, c):
    """Alpha sells dirt in a machine for World Locks. Bravo buys, and Charlie finds it from
    another world."""
    machine, digivend, wrench, lock, diamond = 2978, 9268, 32, 242, 1796
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    for p in (a, b):
        p.ask("/find dirt", "Buy 10 for", panel=True)
        p.press("buy.2")
        p.wait(lambda: p.bag.get(DIRT, 0) >= 10, "dirt")
    a.ask("/find vending machine", "1 items", panel=True)
    a.press(f"buy.{machine}")
    a.wait(lambda: a.bag.get(machine) == 1, "a machine")
    have = a.bag[DIRT]
    purchase(b, "locks", "world_lock", 4)
    purchase(c, "locks", "world_lock", 2)
    b.wait(lambda: b.bag.get(lock) == 4, "World Locks")

    def use(p, item):
        time.sleep(0.4)
        p.use(item, x, y)

    def refused(p, text, act):
        p.over.clear()
        act()
        p.wait(lambda: any(text in s for s in p.over), f"{text!r} in {p.over}")

    def shows(*players, item=0, price=0):
        for p in players:
            p.wait(lambda: p.cases[x, y] == ("machine", item, price), f"{item} for {price}, not {p.cases[x, y]}")

    def look(p):
        time.sleep(0.4)
        p.sees_new(lambda: p.use(wrench, x, y))
        return p.panels[-1]

    def prices(number, per_item, per_lock):
        look(a)
        a.press("save", price=number, per_item=per_item, per_lock=per_lock)
    refused(b, "Tap yourself", lambda: use(b, lock))
    use(a, machine)
    shows(a, b, c)
    require("out of order" in look(b), b.panels[-1])
    refused(b, "Only the owner can place", lambda: use(b, DIRT))
    time.sleep(0.4)
    a.sees_new(lambda: a.use(DIRT, x, y))
    a.sees("Sell Dirt")
    a.press("stock", count=6)
    shows(a, b, c, item=DIRT)
    a.wait(lambda: a.bag.get(DIRT) == have - 6, "dirt that left the bag")
    require("Not currently for sale!" in look(a) and "a total of 6 Dirt" in a.panels[-1], a.panels[-1])
    require("out of order" in look(b), b.panels[-1])
    refused(a, "You don't have enough in there", lambda: prices(7, 0, 1))
    prices(2, 0, 1)
    shows(a, b, c, item=DIRT, price=-2)
    b.ask("/shops dirt", "No DigiVend", panel=True)

    def buys(p, packs, left):
        locks, dirt = p.bag.get(lock, 0), p.bag.get(DIRT, 0)
        require(f"{left} left" in look(p), p.panels[-1])
        at = len(a.lines)
        p.sees_new(lambda: p.press("buy", packs=packs))
        require("Purchase Confirmation" in p.panels[-1] and f"{packs} World Lock" in p.panels[-1], p.panels[-1])
        sure = p.panels[-1]
        p.press("pay")
        p.wait(lambda: (p.bag.get(lock, 0), p.bag.get(DIRT, 0)) == (locks - packs, dirt + 2 * packs), "bought dirt")
        a.hears(f"{p.name} bought {2 * packs} Dirt for {packs} World Locks? in HARBOR", at)
        # The same answer again buys nothing.
        p.press("pay", sure)
        p.drain()
        require(p.bag.get(lock, 0) == locks - packs, "paid twice")
    # An offer that changed meanwhile is not sold. A newly ticked box counts more than the old one.
    look(b)
    page = b.panels[-1]
    prices(3, 1, 1)
    shows(b, item=DIRT, price=3)
    b.sees_new(lambda: b.press("buy", page, packs=1))
    refused(b, "offer changed", lambda: b.press("pay"))
    prices(2, 1, 1)
    shows(a, b, c, item=DIRT, price=-2)
    buys(b, 1, 6)
    buys(c, 1, 4)
    require("Bravo: 2 for 1 World Lock" in look(a) and "4 sold for 2 World Locks" in a.panels[-1], a.panels[-1])
    require("collect" not in look(b), "a visitor can collect")
    gems = a.credits
    look(a)
    a.press("upgrade")
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == digivend, "a DigiVend")
    shows(a, b, c, item=DIRT, price=-2)
    a.wait(lambda: a.credits < gems, "gems of the upgrade")
    # Charlie finds it from another world and goes there.
    c.leave()
    c.join("REEF")
    c.ask("/shops rock", "No DigiVend", panel=True)
    c.ask("/shops dirt", "2 Dirt for 1 World Lock, 2 left, HARBOR", panel=True)
    c.map = None
    c.press("row.0")
    c.wait(lambda: c.map and c.cases.get((x, y)) == ("machine", DIRT, -2), "the way to the machine")
    b.ask("/shops", "you are here", panel=True)
    buys(b, 1, 2)
    shows(a, b, c)
    require("Sold out" in look(b), b.panels[-1])
    b.ask("/shops dirt", "No DigiVend", panel=True)
    # World Locks in it protect it like goods do. They are taken once.
    refused(a, "Empty the DigiVend", lambda: use(a, FIST))
    require("Collect 3 World Locks" in look(a), a.panels[-1])
    page = a.panels[-1]
    a.press("collect")
    a.wait(lambda: a.bag.get(lock) == 3, "World Locks from the machine")
    a.press("collect", page)
    a.drain()
    require(a.bag.get(lock) == 3, "collected twice")
    # It still knows what it sold.
    time.sleep(0.4)
    a.sees_new(lambda: a.use(DIRT, x, y))
    a.press("stock", count=2)
    shows(a, b, c, item=DIRT, price=-2)
    look(a)
    a.press("empty")
    shows(a, b, c)
    a.wait(lambda: a.bag.get(DIRT) == have - 6, "dirt that came back")
    time.sleep(0.4)
    for _ in range(2):
        a.crack(x, y)
    use(a, FIST)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == 0 and p.cases[x, y] is None, "nothing there")
    a.gather(x, y)
    a.wait(lambda: a.bag.get(digivend) == 1, "a machine that came back")
    print("Vending: stock, prices in World Locks, sales, old offers, upgrade, search, travel, collecting, selling out and breaking passed.")


def storing(a, b, c):
    """Alpha keeps goods in a box, Bravo becomes a co-owner, and Charlie stays a visitor."""
    small, big, wrench = 6286, 6288, 32
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    a.buy("dirt")
    offer = re.search(r"Offer (\d+)", a.ask("/offer sell dirt 1 60 2", "is listed"))[1]
    for p in (b, c):
        p.ask(f"/offer buy {offer} 1 1", "Bought 1")
    a.ask("/find level 1", "1 items", panel=True)
    a.press(f"buy.{small}")
    a.wait(lambda: a.bag.get(small) == 1, "a box")
    have = a.bag[DIRT]

    def use(p, item):
        time.sleep(0.4)
        p.use(item, x, y)

    def look(p):
        time.sleep(0.4)
        p.sees_new(lambda: p.use(wrench, x, y))
        return p.panels[-1]

    def refused(p, item, text):
        p.over.clear()
        use(p, item)
        p.wait(lambda: any(text in s for s in p.over), f"{text!r} in {p.over}")

    def moves(p, button, old=None, **fields):
        """The page comes back after every move."""
        p.sees_new(lambda: p.press(button, old, **fields))
        return p.panels[-1]
    use(a, small)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == small and p.cases[x, y] == ("box",), "a box in the world")
    require("0 of 20 places" in look(a), a.panels[-1])
    for p in (b, c):
        refused(p, wrench, "belongs to the owner")
        refused(p, DIRT, "belongs to the owner")
    time.sleep(0.4)
    a.sees_new(lambda: a.use(DIRT, x, y))
    a.sees("Store Dirt")
    question = a.panels[-1]
    page = moves(a, "move", count=4)
    require("1 of 20 places" in page and "4 Dirt" in page and "Alpha put in 4 Dirt" in page, page)
    a.wait(lambda: a.bag.get(DIRT) == have - 4, "dirt that left the bag")
    # The same answer again moves nothing.
    a.press("move", question, count=4)
    a.drain()
    require(a.bag[DIRT] == have - 4, "stored twice")
    refused(a, FIST, "Empty the Storage Box")
    # A co-owner may open it. Administrators and visitors may not.
    a.ask("/world role Bravo administrator", "administrator")
    refused(b, wrench, "belongs to the owner")
    a.ask("/world role Bravo co-owner", "co-owner")
    mine = b.bag.get(DIRT, 0)
    require("4 Dirt" in look(b), b.panels[-1])
    b.sees_new(lambda: b.press(f"take.{DIRT}"))
    page = moves(b, "move", count=3)
    require("1 Dirt" in page and "Bravo took 3 Dirt" in page, page)
    b.wait(lambda: b.bag.get(DIRT) == mine + 3, "dirt from the box")
    refused(c, wrench, "belongs to the owner")
    # Alpha still sees the old page. More than there is does not come out.
    a.sees_new(lambda: a.use(wrench, x, y))
    a.sees_new(lambda: a.press(f"take.{DIRT}"))
    old = a.panels[-1]
    look(b)
    page = moves(b, "empty")
    require("0 of 20 places" in page, page)
    b.wait(lambda: b.bag.get(DIRT) == mine + 4, "the last dirt")
    a.over.clear()
    a.press("move", old, count=1)
    a.wait(lambda: any("gone" in s for s in a.over), f"a refusal, not {a.over}")
    # Everything of a kind that is there already goes in at once.
    time.sleep(0.4)
    a.sees_new(lambda: a.use(DIRT, x, y))
    moves(a, "move", count=1)
    page = moves(a, "stash")
    require(f"{have - 4} Dirt" in page, page)
    a.wait(lambda: not a.bag.get(DIRT), "an empty bag")
    gems = a.credits
    page = moves(a, "upgrade")
    require("of 40 places" in page and f"{have - 4} Dirt" in page, page)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == big and p.cases[x, y] == ("box",), "the next level")
    a.wait(lambda: a.credits == gems - 100, "gems of the upgrade")
    # Somebody who comes later sees the same.
    c.leave()
    c.join("HARBOR")
    require(c.layers[x, y][0] == big, "the box after entering")
    require("Nothing in here" not in look(a), a.panels[-1])
    moves(a, "empty")
    a.wait(lambda: a.bag.get(DIRT) == have - 4, "dirt that came back")
    time.sleep(0.4)
    for _ in range(2):
        a.crack(x, y)
    use(a, FIST)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == 0, "nothing there")
    a.gather(x, y)
    a.wait(lambda: a.bag.get(big) == 1, "a box that came back")
    print("Storage: rights, moves, old pages, filling up, upgrade, entering and breaking passed.")


def keeping(a, b, c):
    """Alpha keeps a hen that lays every four seconds. Bravo and Charlie watch."""
    hen, egg, wrench = 872, 874, 32
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    a.ask("/find chicken", "1 items", panel=True)
    a.press(f"buy.{hen}")
    a.wait(lambda: a.bag.get(hen) == 1 and a.credits == 20, "a hen")
    # Nobody can buy what it gives.
    a.ask("/find egg", "0 items", panel=True)

    def use(p, item):
        time.sleep(0.4)
        p.use(item, x, y)

    def young(*players):
        for p in players:
            p.wait(lambda: p.layers[x, y][0] == hen and p.cases[x, y] == ("provider", 0), f"a young hen, not {p.cases.get((x, y))}")

    def collect(least, most):
        # Eggs that were just sold leave the bag with a packet of their own.
        a.drain()
        have = a.bag.get(egg, 0)
        for p in (a, b, c):
            p.cases[x, y] = None
        use(a, FIST)
        # One punch, and the hen stays.
        young(a, b, c)
        a.gather(x, y)
        a.wait(lambda: least <= a.bag.get(egg, 0) - have <= most, f"{least} to {most} eggs")
        a.drain()
        require(a.bag[egg] - have <= most, f"{a.bag[egg] - have} eggs")
    use(a, hen)
    young(a, b, c)
    a.sees_new(lambda: use(a, wrench))
    require("Ready in" in a.panels[-1], a.panels[-1])
    time.sleep(4.2)
    a.sees_new(lambda: use(a, wrench))
    require("Punch it to collect" in a.panels[-1], a.panels[-1])
    at = len(b.lines)
    b.use(FIST, x, y)
    b.hears("You may not do this in this world", at)
    c.leave()
    c.join("HARBOR")
    require(c.cases[x, y] == ("provider", 4), f"a visitor sees {c.cases[x, y]}")
    require(not a.bag.get(egg), "eggs without a punch")
    collect(1, 4)
    # Three harvests wait, and no more.
    time.sleep(17)
    collect(3, 6)
    # An egg is no block, but it can change hands.
    at = len(a.lines)
    use(a, egg)
    a.wait(lambda: any("used on a person" in s for s in a.over), "an egg for nobody")
    offer = re.search(r"Offer (\d+)", a.ask(f"/offer sell {egg} 1 5 1", "is listed"))[1]
    b.ask(f"/offer buy {offer} 1 1", "Bought 1")
    b.wait(lambda: b.bag.get(egg) == 1, "a bought egg")
    # A hen that has nothing ready breaks like any other block.
    time.sleep(4.2)
    collect(1, 4)
    a.crack(x, y)
    a.crack(x, y)
    a.use(FIST, x, y)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == 0 and p.cases[x, y] is None, "nothing there")
    a.wait(lambda: any(o[0] == hen for o in a.objects.values()), "a hen that came back")
    print("Providers: time, harvests, waiting ones, visitors, goods and breaking passed.")


def cooking(a, b, c):
    """Alpha keeps a hen, bakes gingerbread by the clock and eats it. Bravo and Charlie watch."""
    hen, egg, oven, wrench = 872, 874, 4618, 32
    dough, chocolate, sprinkles, honey, sugar, cookie = 5416, 4610, 5376, 3836, 4572, 5452
    door = a.map.index(6)
    x, y = door % a.width + 2, door // a.width - 1
    left = door % a.width - 2, y
    a.buy("dirt")
    offer = re.search(r"Offer (\d+)", a.ask("/offer sell dirt 1 90 2", "is listed"))[1]
    for p in (b, c):
        p.ask(f"/offer buy {offer} 1 1", "Bought 1")
    names = {hen: "chicken", oven: "home oven", dough: "gingerbread dough", chocolate: "baking chocolate",
             sprinkles: "sprinkles", honey: "honey", sugar: "sugar"}
    for item, name in names.items():
        a.ask(f"/find {name}", rf"buy\.{item}\|", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == (1 if item in (hen, oven) else 5), name)
    a.wait(lambda: a.credits == 13, f"13 gems, not {a.credits}")
    # A dish is not for sale.
    a.ask("/find cookie", "0 items", panel=True)

    def use(p, item, at=(x, y)):
        time.sleep(0.4)
        p.use(item, *at)

    def refused(p, item, text):
        p.over.clear()
        use(p, item)
        p.wait(lambda: any(text in s for s in p.over), f"{text!r} in {p.over}")

    def look(p):
        p.sees_new(lambda: use(p, wrench))
        return p.panels[-1]
    use(a, hen, left)
    for p in (a, b, c):
        p.wait(lambda: p.layers[left][0] == hen, "a hen")
    use(a, oven)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == oven and p.cases[x, y] == ("oven",), "an oven")
    a.wait(lambda: a.cases[left] is not None, "a hen that is drawn")
    time.sleep(3.5)
    use(a, FIST, left)
    a.gather(*left)
    a.wait(lambda: a.bag.get(egg), "an egg")
    # Everyone can read the recipe.
    require("Cookbook" in look(c) and "Gingerbread Cookie" in c.panels[-1], c.panels[-1])
    c.sees_new(lambda: c.press(re.search(r"\|(recipe\.\d+)\|", c.panels[-1])[1]))
    for text in ("Egg at 0:20 / 0:10 / 0:07", "Honey at any time", "2 Sugar", "0:27", "95 points"):
        require(text in c.panels[-1], f"{text} in {c.panels[-1]}")
    c.sees_new(lambda: c.press("back"))
    refused(a, sugar, "start a meal with a spice")

    def bake(spoons, wait):
        have = {n: a.bag.get(n, 0) for n in (dough, honey, sugar, egg, chocolate, sprinkles)}
        a.sees_new(lambda: use(a, dough))
        # At high heat everything takes a third of the time.
        a.press("heat.3")
        start = time.monotonic()
        a.wait(lambda: a.bag.get(dough) == have[dough] - 1, "dough in the oven")
        for item in [honey] + [sugar] * spoons:
            use(a, item)
        a.wait(lambda: a.bag.get(sugar, 0) == have[sugar] - spoons and a.bag[honey] == have[honey] - 1, "honey and sugar")
        require("High heat" in look(b) and "Gingerbread Cookie: Egg at 0:07" in b.panels[-1], b.panels[-1])
        refused(b, FIST, "isn't yours")
        for item, seconds in ((egg, 6.7), (chocolate, 10), (sprinkles, 21)):
            if not wait:
                continue
            time.sleep(max(0, start + seconds - time.monotonic()))
            a.use(item, x, y)
            a.wait(lambda: a.bag.get(item, 0) == have[item] - 1, names.get(item, "egg") + " in the oven")
        time.sleep(max(0, start + (26.7 if wait else 0) - time.monotonic()))
        at = len(a.lines)
        use(a, FIST) if not wait else a.use(FIST, x, y)
        return at
    # Four spoons are two too many, so that it is no man.
    at = bake(4, True)
    a.wait(lambda: a.bag.get(cookie) == 1, "a cookie")
    # The bag comes before the text.
    a.hears("You cooked Gingerbread Cookie", at)
    score = next(re.search(r"with a score of (\d+)", s) for s in a.lines[at:] if "You cooked" in s)
    require(80 <= int(score[1]) <= 90, f"score {score[1]}")
    require("cooking for" not in look(a), a.panels[-1])
    # A meal can be sold, or eaten anywhere. It does something for a while.
    at = len(a.lines)
    use(a, cookie, left)
    a.hears("You enjoy Gingerbread Cookie: every fourth tree gives one more for 30 minutes", at)
    a.wait(lambda: not a.bag.get(cookie), "a cookie that was eaten")
    a.ask("/profile", "Fed: every fourth tree", panel=True)
    # What makes no dish is lost.
    at = bake(0, False)
    a.hears("doesn't make any dish", at)
    a.drain()
    require(a.layers[x, y][0] == oven and a.bag[dough] == 3, "a broken oven or dough that came back")
    c.leave()
    c.join("HARBOR")
    # An empty oven breaks.
    time.sleep(0.4)
    a.crack(x, y)
    a.crack(x, y)
    use(a, FIST)
    for p in (a, b, c):
        p.wait(lambda: p.layers[x, y][0] == 0 and p.cases[x, y] is None, "nothing there")
    print("Kitchen: ingredients, cookbook, heat, timing, spices, meals, a failure, rights and breaking passed.")


@contextmanager
def played(transport, binary, *names, things={}, **more):
    """Players in a world of the first of them, on a server of their own."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file(more=things))
        env = {**os.environ, **ON, "KELP_QA_BLOCKS": "toolkit", "KELP_QA_ITEMS": str(catalog), "KELP_QA_WORM_DAY": str(WORM_DAY), **more}
        with listener(binary, root, host, env) as port:
            players = []
            for name in names:
                require(request(root, 1, password, name.encode()) == 1, "registration")
                token = request(root, 2, password, name.encode())
                players.append(Player(pipe, port, name, token, life=300))
                players[-1].punches = 3
                players[-1].join("HARBOR")
            yield players
            for p in players:
                p.quit()


def raw_packets(player):
    """All packets of a player from now on, as they come."""
    found, original = [], player.packet

    def watch(b):
        found.append(b)
        original(b)
    player.packet = watch
    return found


def original(transport, binary):
    """The store as in the original game: its tabs, pictures and prices, a pack of two things,
    a refusal, and no cheaper way around it. Then the button for friends and the seed diary."""
    with played(transport, binary, "Alpha", "Bravo", KELP_QA_STORE="", KELP_QA_ALLOWANCE="300") as (a, b):
        pages = raw_packets(a)

        def page(body, *parts):
            pages.clear()
            time.sleep(0.6)
            a.text(body)
            a.wait(lambda: any(b"OnStoreRequest" in p for p in pages), "a store page")
            found = next(p for p in pages if b"OnStoreRequest" in p).decode("latin1")
            for part in parts:
                require(part in found, f"{part}: {found}")
            return found

        def offer(found, key):
            return re.search(rf"kelp_{key}_[0-9a-f]{{16}}", found)[0]
        home = page("action|store\nlocation|world", "enable_tabs|1|", "main_menu|Home|interface/large/btn_shop2.rttex||1|0|",
                    "locks_menu|Locks And Stuff|", "itempack_menu|Item Packs|", "bigitems_menu|Awesome Items|", "weather_menu|Weather Machines|")
        require("gtps" not in home and "Dirt" not in home, home)
        locks = page("action|buy\nitem|locks_menu", "store_buttons/store_buttons.rttex|`2You Get:`` 1 Small Lock.", "|1|3|50|", "|8000|")
        # Too expensive, and nothing is taken.
        pages.clear()
        a.text("action|buy\nitem|" + offer(locks, "vending_machine"))
        a.wait(lambda: any(b"You can't afford `0Vending Machine``!  You're `$7700`` Gems short." in p for p in pages), "a refusal")
        locks = page("action|buy\nitem|locks")
        pages.clear()
        a.text("action|buy\nitem|" + offer(locks, "door_pack"))
        a.wait(lambda: a.bag.get(12) == 1 and a.bag.get(20) == 1, "a door and a sign")
        a.wait(lambda: any(b"You've purchased `0Door And Sign Hello Pack`` for `$15`` Gems." in p for p in pages), "a receipt")
        require(a.credits == 285, a.credits)
        # A page sells one pack.
        pages.clear()
        a.text("action|buy\nitem|" + offer(locks, "door_pack"))
        a.wait(lambda: any(b"Reopen the store" in p for p in pages), "a page used twice")
        require(a.credits == 285 and a.bag.get(12) == 1, "one page sold two packs")
        a.ask("/find vending machine", "Buy 1 for 8000 gems", panel=True)
        page("action|buy\nitem|weather_menu", "Weather Machine - Sunny", "|1000|")

        a.ask("/friend Bravo", "was asked")
        b.sees_new(lambda: b.text("action|friends"))
        b.sees("Social Portal", "Show Friends", "Community Hub", "Show Apprentices", "Create Guild", "Trade History", r"end_dialog\|[^|]+\|Back\|")
        b.sees_new(lambda: b.press("trades"))
        b.sees("Bravo's Trade History", "Nothing to show yet")
        b.press("back")
        b.sees("Social Portal")
        b.sees_new(lambda: b.press("friends"))
        b.sees("0 of 0 Friends Online", "Alpha wants to be your friend", "currently have no friends")
        b.ask("/friend Alpha", "your friend now")
        b.sees_new(lambda: b.text("action|friends"))
        b.sees_new(lambda: b.press("friends"))
        b.sees("1 of 1 Friends Online", "Alpha")
        b.sees_new(lambda: b.press("everyone"))
        b.sees("All Friends", r"Alpha \(online\)")
        # The panel looks as clients draw it by themselves.
        require("set_bg_color" not in b.panels[-1] and "set_default_color|`o" in b.panels[-1], b.panels[-1])

        pages.clear()
        a.text("action|get_seed_diary_data")
        a.wait(lambda: any(b"OnSendSeedDiaryData" in p for p in pages), "the seed diary")
        data = next(p for p in pages if b"OnSendSeedDiaryData" in p)
        require(data.endswith(struct.pack("<HHH", 2, 12, 20)) or struct.pack("<HH", 12, 20) in data, data)
        # The book opens without being filled again, or it would blink.
        for _ in range(2):
            a.ask("/profile", "Current world", panel=True)
            pages.clear()
            a.press("diary")
            a.wait(lambda: any(b"show_seed_diary_ui" in p for p in pages), "the book")
            a.drain()
            require(not any(b"OnSendSeedDiaryData" in p for p in pages), "the same book was sent again")
    print("Original store: tabs, prices, a pack, refusals, friends behind their button and the seed diary passed.")


def cove(transport, binary):
    """A new world of a server that knows all blocks of the cove: it is complete, nothing that was
    made with it pays, and the same block pays again once a player has put it there."""
    flower, wet = 22, 0x04000000
    with played(transport, binary, "Alpha", "Bravo", things=COVE) as (a, b):
        require(a.map == b.map, "two players see different worlds")
        missing = [name for n, (name, *_) in COVE.items() if n not in a.map]
        require(not missing, f"not in the world: {missing}")
        require([a.map.count(n) for n in (596, 1528, 1530)] == [1, 1, 1], "one chest, anchor and clam")
        door = a.map.index(6)
        require((door % a.width, door // a.width) == (64, 31), "the entrance has moved")
        require(all(a.map[y * a.width + x] == 8 for y in range(58, 64) for x in range(a.width)), "bedrock is not level")
        # The nearest flower. Here every block comes back when it is broken, except those of the world.
        flowers = [n for n, raw in enumerate(a.map) if raw == flower]
        x, y = min(((n % a.width, n // a.width) for n in flowers), key=lambda p: abs(p[0] - 64))
        here, side = 64, 1 if x > 64 else -1
        while here != x - side:
            here += side
            time.sleep(0.3)
            a.send(movement_frame(here * 32 + 6.0, 31 * 32 + 2.0))

        def breaks():
            a.crack(x, y)
            a.crack(x, y)
            a.use(FIST, x, y)
            for p in (a, b):
                p.wait(lambda: p.layers[x, y][0] == 0, "a broken flower")
            return a.loot(x, y)
        require(breaks() == {}, "a flower of the world left something")
        # The balance is told with the first change, and everybody starts with 100.
        require(a.credits in (None, 100), f"a flower of the world paid gems: {a.credits}")
        a.buy("daisy", "bigitems")
        a.use(flower, x, y)
        for p in (a, b):
            p.wait(lambda: p.layers[x, y][0] == flower, "a planted flower")
        require(breaks() == {flower: 1}, "a flower of a player is lost")
    print("Cove: all its blocks, one of each treasure, level bedrock, and nothing of the world pays passed.")


def garden(transport, binary):
    """The whole way: Alpha plants, sells to Bravo, and wears the title of the mission. The
    server is killed on the way. Charlie comes late."""
    names, reward = ("Alpha", "Bravo", "Charlie"), "audio/achievement.wav"
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password, machine, seed = secrets.token_urlsafe(24).encode(), 2978, 3
    title = "`6the Garden Keeper``"
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="10000", KELP_QA_QUICK_MISSIONS="1",
                   KELP_CODES=str(root.parent / "codes"), KELP_COMMUNITY_URL="https://example.org/kelp")
        code = secrets.token_hex(8).upper()
        (root.parent / "codes").write_text(f"{code} 7\n")
        (root.parent / "codes").chmod(0o600)

        def enter(port, *who):
            out = []
            for name in who:
                out.append(Player(pipe, port, name, request(root, 2, password, name.encode()), life=300))
                out[-1].punches = 3
                out[-1].join("HARBOR")
            return out
        with listener(binary, root, host, env, crash=True) as port:
            for name in names:
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b = enter(port, "Alpha", "Bravo")
            a.buy("dirt")
            door = a.map.index(6)
            x, y = door % a.width + 2, door // a.width - 1

            def grow():
                """Plants and harvests one tree."""
                a.use(seed, x, y)
                a.wait(lambda: a.layers[x, y][0] == seed, "a tree")
                time.sleep(4.3)
                a.use(FIST, x, y)
                a.wait(lambda: a.layers[x, y][0] == 0, "a harvest")
                a.loot(x, y)
            a.ask("/missions", "Finish First Furrow first", panel=True)
            # What to do is told at the entrance and while playing, without any page.
            a.hears("World `wHARBOR`` entered")
            a.hears("First Furrow:`` Break blocks, 0 of 1")
            b.leave()
            a.hears("Bravo`` left, `w1 `5others here")
            b.join("HARBOR")
            a.hears("Bravo`` entered, `w2 `5others here")
            b.hears("There are `w1`` other people here, `w2`` online")
            a.wait(lambda: a.door_sounds == [f"audio/door_{s}.wav" for s in ("open", "shut", "open")], f"doors {a.door_sounds}")
            for _ in range(60):
                if a.bag.get(seed, 0) >= 3:
                    break
                if a.bag.get(DIRT, 0) < 8:
                    a.buy("soil", "locks")
                a.edits(DIRT, x, y, True)
                a.edits(FIST, x, y, True)
            require(a.bag.get(seed, 0) >= 3, "three seeds")
            require(any("Break blocks, done!`` Next: Plant a seed, 0 of 1" in s for s in a.over), f"no progress in {a.over}")
            grow()
            a.hears("Mission done:`` First Furrow")
            # Others see, and their clients play, who planted and who harvested.
            me = int(b.ids["Alpha"])
            b.wait(lambda: any(m[0] == 12 for m in b.acts), "a harvest")
            broken = (3, me, FIST, x, y)
            require(broken in b.acts and b.acts[-2:] == [(3, me, seed, x, y), (12, me, seed, x, y)], f"acts {b.acts}")
            # Something that never breaks answers, and the air does not.
            at, said = len(a.bubbles), len(a.lines)
            time.sleep(0.4)
            a.use(FIST, door % a.width, door // a.width)
            a.wait(lambda: any("too strong" in s for s in a.bubbles[at:]), "a bubble at the door")
            a.wait(lambda: a.sounds.pop() == "audio/cant_place_tile.wav" if a.sounds else False, "its sound")
            time.sleep(0.4)
            a.use(FIST, x, y - 1)
            a.drain()
            require(not any("Cannot edit" in s for s in a.lines[said:]), f"the air answered {a.lines[said:]}")
            a.ask("/missions", "claim.first-furrow", panel=True)
            a.drain()
            gems = a.credits
            a.press("claim.first-furrow")
            a.wait(lambda: a.credits >= gems + 10, f"the first reward, have {a.credits} after {gems}")
            a.ask("/title gardener", "have not earned")
            a.ask("/mission start garden-keeper", "Mission started")
            grow(), grow()
            # Bravo looks at an offer that changes meanwhile.
            for _ in range(2):
                order(b, 242, "world lock")
            order(a, machine, "vending machine")
            a.edits(machine, x, y, True)
            time.sleep(0.5)
            a.sees_new(lambda: a.use(DIRT, x, y))
            a.press("stock", count=6)
            a.wait(lambda: a.cases[x, y][1] == DIRT, "goods in the machine")

            def look(p):
                time.sleep(0.5)
                p.sees_new(lambda: p.use(32, x, y))
            look(a), a.press("save", price=2, per_item=0, per_lock=1)
            b.wait(lambda: b.cases[x, y] == ("machine", DIRT, -2), "an offer")
            look(b), b.sees_new(lambda: b.press("buy", packs=1))
            b.sees("Purchase Confirmation", "1 World Lock")
            look(a), a.press("save", price=2, per_item=1, per_lock=0)
            b.wait(lambda: b.cases[x, y] == ("machine", DIRT, 2), "another offer")
            had, earned = b.credits, a.credits
            b.over.clear()
            b.sees_new(lambda: b.press("pay"))
            b.wait(lambda: any("offer changed" in s for s in b.over), "a refusal")
            b.sees("2 x World Lock", "1 x Dirt")
            require(b.bag.get(242) == 2, "World Locks for an old offer")
            require("done:`` Garden" not in " ".join(a.lines), "a sale that never happened")
            b.sees_new(lambda: b.press("buy", packs=1))
            sure = b.panels[-1]
            b.press("pay"), b.press("pay", sure)
            a.hears("Mission done:`` Garden Keeper")
            b.drain(), a.drain()
            require((b.credits, a.credits) == (had, earned) and 242 not in b.bag, f"gems {b.credits, a.credits} after {had, earned}, {b.bag}")
            require(not b.sounds and a.sounds == [reward], f"sounds {a.sounds}, {b.sounds}")
            # Twice at once, and from an old page as well.
            a.ask("/missions", "claim.garden-keeper", panel=True)
            page, gems = a.panels[-1], a.credits
            for _ in range(2):
                a.type("/mission claim garden-keeper")
            a.press("claim.garden-keeper", page)
            a.hears("You may wear the title")
            a.wait(lambda: a.credits == gems + 60, "the reward")
            a.drain(), b.drain()
            require(a.tills == b.tills == 1, f"{a.tills} and {b.tills} sounds of sales")
            require(a.credits == gems + 60 and a.sounds == [reward] * 2 and not b.sounds, f"{a.credits - gems} gems, {a.sounds}, {b.sounds}")
            # Others see the title once, and only after it is put on.
            a.ask("/title", "Wear: Garden Keeper", panel=True)
            require(not b.renames, "a title that nobody wears")
            a.press("gardener")
            me = int(b.ids["Alpha"])
            b.wait(lambda: b.renames, "a title")
            a.drain(), b.drain()
            require(b.renames == [(me, f"Alpha {title}")], f"names {b.renames}")
            (c,) = enter(port, "Charlie")
            require(f"Alpha {title}" in c.ids, f"a visitor sees {list(c.ids)}")
            require(not c.sounds and not c.renames, "an old sound for a visitor")
            # One code for one player, who sees the same after the crash.
            c.hears("Community: https://example.org/kelp")
            gems = a.credits
            a.type(f"/redeem {code.lower()}")
            a.hears("The code gave you 7 gems")
            a.wait(lambda: a.credits == gems + 7, "gems for a code")
            b.ask(f"/redeem {code}", "not valid, or it was used")
            b.ask("/redeem WRONGCODE12345", "not valid, or it was used")
            time.sleep(0.5)
            money, bags = [p.credits for p in (a, b)], [dict(p.bag) for p in (a, b)]
            for p in (a, b, c):
                p.quit()
        # The server was killed. Nothing is lost, paid again or played again. While this one
        # runs it makes a backup, and a second server that starts from it has all of it too.
        saved, copy = root.parent / "backups", root.parent / "restored"
        saved.mkdir(mode=0o700)

        def restore(*to):
            return subprocess.run([binary, "dev", "restore", "--from", file, *to], env=env, capture_output=True, text=True)
        with listener(binary, root, host, dict(env, KELP_BACKUP_DIR=str(saved))) as port:
            end = time.monotonic() + 30
            while not (done := list(saved.glob("kelp-*.json"))):
                require(time.monotonic() < end, "no backup by the server")
                time.sleep(0.05)
            file = done[0].with_suffix(".redb")
            made = restore("--root", copy)
            require(made.returncode == 0 and "Restored to" in made.stdout, f"restore: {made.stdout}{made.stderr}")
            again = restore("--root", copy)
            require(again.returncode != 0, "a restore over an existing directory")
            b, a = enter(port, "Bravo", "Alpha")
            for p in (a, b):
                # Stock clients get their gems with the menu of worlds, which this one skips.
                p.text("action|store")
                p.wait(lambda: p.credits is not None, "gems")
            a.drain(), b.drain()
            require([p.credits for p in (a, b)] == money, f"gems {[p.credits for p in (a, b)]}, not {money}")
            require([p.bag for p in (a, b)] == bags, "bags after a restart")
            require(b.cases[x, y] == ("machine", DIRT, 2), "the machine after a restart")
            require(f"Alpha {title}" in b.ids, f"the title after a restart {list(b.ids)}")
            a.ask(f"/redeem {code}", "used this code already")
            a.ask("/mission claim garden-keeper", "not done")
            a.ask("/missions", "Garden Keeper.*finished", panel=True)
            a.drain(), b.drain()
            require(a.credits == money[0] and not a.sounds and not b.sounds, "a reward for a restart")
            a.press("back")
            a.ask("/title gardener", "Wear: Garden Keeper", panel=True)
            b.wait(lambda: b.renames[-1:] == [(int(b.ids[f"Alpha {title}"]), "Alpha")], "a name without a title")
            for p in (a, b):
                p.quit()
        with listener(binary, copy, host, env) as port:
            root = copy
            b, a = enter(port, "Bravo", "Alpha")
            for p in (a, b):
                p.text("action|store")
                p.wait(lambda: p.credits is not None, "gems")
            require([p.credits for p in (a, b)] == money, f"restored gems {[p.credits for p in (a, b)]}, not {money}")
            require([p.bag for p in (a, b)] == bags, "bags from the backup")
            require(b.cases[x, y] == ("machine", DIRT, 2), "the machine from the backup")
            require(f"Alpha {title}" in b.ids, f"the title from the backup {list(b.ids)}")
            a.ask(f"/redeem {code}", "used this code already")
            a.ask("/mission claim garden-keeper", "not done")
            a.drain()
            require(a.credits == money[0], "a reward from the backup")
            for p in (a, b):
                p.quit()
    print("Garden: planting, an old offer, a sale, a mission, its title, one sound, a late visitor, a code, a killed server and a restored backup passed.")


def tutorial(transport, binary):
    """The branching tutorial: one branch is taken, the other stays closed, the step is stored,
    a killed server brings the player back to the same place, and no second starter pack.
    Charlie comes late and has both branches."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    dirt_seed = 3
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="300", KELP_QA_QUICK_MISSIONS="1")

        def enter(port, *who):
            out = []
            for name in who:
                out.append(Player(pipe, port, name, request(root, 2, password, name.encode()), life=300))
                out[-1].punches = 3
                out[-1].join("HARBOR")
            return out

        with listener(binary, root, host, env, crash=True) as port:
            for name in ("Alpha", "Bravo", "Charlie"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b = enter(port, "Alpha", "Bravo")
            door = a.map.index(6)
            x, y = door % a.width + 2, door // a.width - 1
            # Both ways open after the first mission.
            a.ask("/mission start tutorial-build", "cannot be started")
            for _ in range(60):
                if a.bag.get(dirt_seed, 0):
                    break
                if a.bag.get(DIRT, 0) < 8:
                    a.buy("soil", "locks")
                a.edits(DIRT, x, y, True)
                a.edits(FIST, x, y, True)
            a.use(dirt_seed, x, y)
            a.wait(lambda: a.layers[x, y][0] == dirt_seed, "a tree")
            time.sleep(4.3)
            a.use(FIST, x, y)
            a.wait(lambda: a.layers[x, y][0] == 0, "a harvest")
            a.loot(x, y)
            # The tree may have left gems as well. They have to be in the purse first.
            a.wait(lambda: not a.at(x, y), "an empty ground")
            a.credits = None
            a.text("action|store")
            a.wait(lambda: a.credits is not None, "gems")
            a.drain()
            gems = a.credits
            a.type("/mission claim first-furrow")
            a.wait(lambda: a.credits == gems + 10, "the first reward")
            # One branch only.
            a.ask("/mission start tutorial-build", "Mission started")
            a.ask("/mission start tutorial-grow", "chose the other start")
            a.ask("/missions", "stays closed", panel=True)
            a.ask("/missions", "under way", panel=True)
            # The step of the taken branch counts once it is stored.
            for _ in range(3):
                if a.bag.get(DIRT, 0) < 2:
                    a.buy("soil", "locks")
                a.edits(DIRT, x, y, True)
                a.edits(FIST, x, y, True)
            a.hears("Mission done:`` A Builder's Start")
            a.ask("/missions", "claim.tutorial-build", panel=True)
            gems = a.credits
            a.press("claim.tutorial-build")
            a.wait(lambda: a.credits == gems + 20, "the tutorial reward")
            # A late player has both branches and may take one.
            (c,) = enter(port, "Charlie")
            c.ask("/missions", "A Gardener's Start", panel=True)
            c.ask("/missions", "A Builder's Start", panel=True)
            c.ask("/missions", "Finish First Furrow first", panel=True)
            # The server is killed. Alpha comes back to the same branch, and nothing is paid again.
            money, bag = a.credits, dict(a.bag)
            for p in (a, b, c):
                p.quit()
        with listener(binary, root, host, env) as port:
            a, b = enter(port, "Alpha", "Bravo")
            for p in (a, b):
                p.text("action|store")
                p.wait(lambda: p.credits is not None, "gems")
            a.ask("/missions", "A Builder's Start.*finished", panel=True)
            a.ask("/mission start tutorial-grow", "chose the other start")
            a.ask("/mission start tutorial-build", "quest cannot be started")
            require([p.credits for p in (a, b)] == [money, 300], f"gems {[a.credits, b.credits]}, not {[money, 300]}")
            require(dict(a.bag) == bag, "the bag after a restart")
            # Bravo, who took nothing, still has both branches and gets one starter pack.
            b.ask("/missions", "A Gardener's Start", panel=True)
            b.ask("/missions", "A Builder's Start", panel=True)
            require(b.credits == 300, f"a second starter pack: {b.credits}")
            for p in (a, b):
                p.quit()
    print("Tutorial: one branch taken, the other closed, a stored step, a killed server, no second pack and a late player passed.")


def steams(transport, binary):
    """Alpha leads steam from a stomper to a lamp, a door and spikes. Bravo has no rights. The
    server is killed while a door is open."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    tubes, stomper, gate, lamp, spikes = 3260, 3270, 3286, 3770, 3772
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog), KELP_QA_ALLOWANCE="600")

        def enter(port, *who):
            out = []
            for name in who:
                out.append(Player(pipe, port, name, request(root, 2, password, name.encode()), life=300))
                out[-1].punches = 3
                out[-1].join("HARBOR")
            return out

        def step(p, x, y):
            frame = bytearray(61)
            frame[0] = 4
            frame[28:44] = struct.pack("<ffff", x * 32 + 6.0, y * 32 + 2.0, 0.0, 0.0)
            time.sleep(0.3)
            p.send(bytes(frame))

        with listener(binary, root, host, env, crash=True) as port:
            for name in ("Alpha", "Bravo"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
            (a,) = enter(port, "Alpha")
            for item, name in ((tubes, "steam tubes"), (stomper, "steam stomper"), (gate, "steam door"), (lamp, "steam lamp"), (spikes, "steam spikes")):
                a.ask(f"/find {name}", "1 items", panel=True)
                a.press(f"buy.{item}")
                a.wait(lambda: a.bag.get(item) == 10, name)
            a.leave()
            a.join("HARBOR")
            spot = re.search(r"posXY\|(\d+)\|(\d+)", a.own)
            x, y = (int(spot[1]) + 10) // 32, int(spot[2]) // 32
            near, far = (x + 1, y), (x + 2, y)
            (b,) = enter(port, "Bravo")
            both = (a, b)

            def place(item, at):
                a.use(item, *at)
                for p in both:
                    p.wait(lambda: p.layers[at][0] == item, f"{item} at {at}")

            def dig(at):
                for _ in range(2):
                    a.crack(*at)
                a.use(FIST, *at)
                for p in both:
                    p.wait(lambda: p.layers[at][0] == 0, f"nothing at {at}")

            def jump(p):
                """Lands on the stomper from above, and goes back."""
                step(p, x, y - 1)
                step(p, x + 1, y - 1)
                step(p, *near)
                step(p, x, y)

            def turned(on, at):
                for p in both:
                    p.wait(lambda: (at in p.on) == on, f"{'on' if on else 'off'} at {at} for {p.name}")
            # Steam goes down, to the side, and up again.
            for at in ((x + 1, y + 1), (x + 2, y + 1)):
                dig(at)
                place(tubes, at)
            place(stomper, near)
            place(lamp, far)
            # Whoever walks in from the side does not land on it.
            step(a, *near)
            step(a, x, y)
            time.sleep(0.5)
            b.drain(), a.drain()
            require(far not in a.on and far not in b.on, "steam without a jump")
            # Anybody may jump, and everybody sees the light, also those who come later.
            jump(b)
            turned(True, far)
            since = time.monotonic()
            b.leave()
            b.join("HARBOR")
            require(far in b.on, "a dark lamp for a visitor")
            a.sees_new(lambda: a.use(32, *far))
            a.sees("Block inspector", "It is on")
            # It goes out by itself.
            time.sleep(max(0, 9.5 - (time.monotonic() - since)))
            turned(False, far)
            require(time.monotonic() - since > 7, "a lamp that goes out too soon")
            dig(far)
            # Spikes come up, and put back whoever touches them.
            place(spikes, far)
            a.puts = []
            step(a, *near)
            step(a, *far)
            step(a, x, y)
            a.drain()
            require(not a.puts, "spikes that hurt while they are down")
            jump(a)
            turned(True, far)
            step(a, *near)
            step(a, *far)
            a.wait(lambda: a.puts, "spikes")
            dig(far)
            # Steam opens a door for a stranger, whose punch does not.
            place(gate, far)
            at = len(b.lines)
            b.use(FIST, *far)
            b.hears("You may not do this in this world", at)
            time.sleep(0.4)
            jump(b)
            turned(True, far)
            jump(b)
            turned(False, far)
            # Without the tube nothing arrives, and nothing comes later either.
            dig((x + 2, y + 1))
            jump(b)
            time.sleep(1)
            place(tubes, (x + 2, y + 1))
            a.drain(), b.drain()
            require(far not in a.on and far not in b.on, "steam through a broken tube")
            jump(b)
            turned(True, far)
            time.sleep(0.5)
            for p in both:
                p.quit()
        with listener(binary, root, host, env) as port:
            (b,) = enter(port, "Bravo")
            require(far in b.on, "a door that closed when the server was killed")
            jump(b)
            b.wait(lambda: far not in b.on, "steam after a crash")
            b.quit()
    print("Steam: a jump, a lamp, spikes, a door, a stranger, a broken tube, later visitors and a killed server passed.")


def diary(transport, binary):
    """Splice discovery journal: valid and invalid mixes, rights, multi-word search, a late visitor
    and a killed server."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    dirt_seed, rock_seed, cave_seed, grass_seed = 3, 11, 15, 17
    # A second recipe, for a name of two words.
    raw = item_file({grass_seed: (dirt_seed, dirt_seed), cave_seed: (dirt_seed, rock_seed)})
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(raw)
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="600")

        def enter(port, *who):
            out = []
            for name in who:
                out.append(Player(pipe, port, name, request(root, 2, password, name.encode()), life=300))
                out[-1].punches = 3
                out[-1].join("HARBOR")
            return out

        with listener(binary, root, host, env, crash=True) as port:
            for name in ("Alpha", "Bravo", "Charlie"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b = enter(port, "Alpha", "Bravo")
            door = a.map.index(6)
            x, y = door % a.width + 2, door // a.width - 1
            x2 = x + 1
            for place in ((x, y), (x2, y)):
                require(a.layers[place][0] == 0, f"occupied {place}")
            # Farm enough Dirt Seed and Rock Seed for Alpha, and sell one Dirt Seed to Bravo.
            for pack in ("soil", "rock"):
                while a.bag.get(dirt_seed if pack == "soil" else rock_seed, 0) < 5:
                    if a.bag.get(DIRT if pack == "soil" else ROCK, 0) < 5:
                        time.sleep(0.6)
                        a.buy(pack, "locks")
                    a.edits(DIRT if pack == "soil" else ROCK, x, y, True)
                    a.edits(FIST, x, y, True)
            offer = re.search(r"Offer (\d+)", a.ask(f"/offer sell {dirt_seed} 1 1 1", "is listed"))[1]
            b.ask(f"/offer buy {offer} 1 1", "Bought 1")
            b.wait(lambda: b.bag.get(dirt_seed) == 1, "dirt seed for Bravo")
            a.ask("/pull Bravo", "You pulled Bravo")

            a.ask("/diary", "Discovered 0 of 2 splice recipes", panel=True)
            # Plant Rock Seed; Bravo has a seed that fits but no rights, and Rock + Rock does not mix.
            a.use(rock_seed, x, y)
            a.wait(lambda: a.layers[x, y][0] == rock_seed, "rock tree")
            b_seeds = b.bag[dirt_seed]
            at = len(b.lines)
            b.use(dirt_seed, x, y)
            b.hears("You may not do this in this world", at)
            b.drain()
            require(b.bag[dirt_seed] == b_seeds, "stranger lost a seed")

            a.drain()
            a_rock, at = a.bag[rock_seed], len(a.lines)
            a.use(rock_seed, x, y)
            a.wait(lambda: any("do not mix" in s for s in a.bubbles), "a refusal above the head")
            a.drain()
            require(a.bag[rock_seed] == a_rock, "invalid splice spent a seed")
            a.ask("/diary", "Discovered 0 of 2 splice recipes", panel=True)

            # Valid splice (Rock Seed + Dirt Seed -> Cave Background Seed).
            a_dirt, at = a.bag[dirt_seed], len(a.lines)
            a.use(dirt_seed, x, y)
            for p in (a, b):
                p.wait(lambda: p.layers[x, y][0] == cave_seed, "spliced cave background tree")
            a.hears("New splice discovered:.*Cave Background", at)
            a.wait(lambda: a.bag.get(dirt_seed, 0) == a_dirt - 1, "spent dirt seed")
            a.sees_new(lambda: a.use(32, x, y))
            a.sees("Block inspector", "Spliced from Dirt Seed and Rock Seed")

            # A late visitor sees the growing spliced tree, and has an empty diary of their own.
            (c,) = enter(port, "Charlie")
            require(c.layers[x, y][0] == cave_seed and c.trees[x, y] is not None, "visitor sees spliced tree")
            c.ask("/diary", "Discovered 0 of 2 splice recipes", panel=True)
            b.ask("/diary", "Discovered 0 of 2 splice recipes", panel=True)

            # Profile Seed Diary tile and multi-word search ("Cave Background").
            a.sees_new(lambda: a.type("/profile"))
            # Something new reaches the book within two seconds.
            time.sleep(2.5)
            a.drain()
            book = raw_packets(a)
            a.press("diary")
            a.wait(lambda: any(b"show_seed_diary_ui" in p for p in book), "the diary of the client")
            # It was filled before, or else it would blink. Clients can ask for it again.
            a.drain()
            require(not any(b"OnSendSeedDiaryData" in p for p in book), "a book that was filled twice")
            a.text("action|get_seed_diary_data")
            a.wait(lambda: any(b"OnSendSeedDiaryData" in p for p in book), "what the diary holds")
            filled = next(p for p in book if b"OnSendSeedDiaryData" in p)
            # Cave Background was mixed, so it has the highest bit.
            require(struct.pack("<H", 14 | 0x8000) in filled, filled)
            a.sees_new(lambda: a.type("/diary"))
            a.sees("Discovered 1 of 2 splice recipes", "Cave Background", "Dirt Seed \\+ Rock Seed")
            a.sees_new(lambda: a.press("search", find="Cave Background"))
            a.sees("1 entries with \"Cave Background\"", "Cave Background")

            # Repeating the same recipe in reverse order (Dirt Seed + Rock Seed) does not duplicate it.
            a.use(dirt_seed, x2, y)
            a.wait(lambda: a.layers[x2, y][0] == dirt_seed, "dirt tree")
            at = len(a.lines)
            a.use(rock_seed, x2, y)
            a.wait(lambda: a.layers[x2, y][0] == cave_seed, "second cave tree")
            a.drain()
            require(not any("New splice discovered" in s for s in a.lines[at:]), "duplicate discovery line")
            a.ask("/diary", "Discovered 1 of 2 splice recipes", panel=True)

            # Harvest the first tree once ripe, splice Grass (Dirt + Dirt), then kill the server with SIGKILL.
            time.sleep(4.3)
            a.use(FIST, x, y)
            a.wait(lambda: a.layers[x, y][0] == 0, "harvested cave tree")
            a.loot(x, y)
            a.use(dirt_seed, x, y)
            a.wait(lambda: a.layers[x, y][0] == dirt_seed, "dirt tree for grass")
            a.use(dirt_seed, x, y)
            a.wait(lambda: a.layers[x, y][0] == grass_seed, "grass tree")
            a.hears("New splice discovered:.*Grass")
            for p in (a, b, c):
                p.quit()

        with listener(binary, root, host, env) as port:
            a, b = enter(port, "Alpha", "Bravo")
            require(a.layers[x, y][0] == grass_seed, "spliced grass tree after SIGKILL")
            a.ask("/diary", "Discovered 2 of 2 splice recipes", panel=True)
            a.sees("Grass", "Cave Background")
            a.ask("/diary Cave Background", "1 entries with \"Cave Background\"", panel=True)
            require("Grass" not in a.panels[-1], "unfiltered row in multi-word search")
            b.ask("/diary", "Discovered 0 of 2 splice recipes", panel=True)
            for p in (a, b):
                p.quit()
    print("Diary: valid and invalid splices, rights, multi-word search, visitor and SIGKILL passed.")


def letters(transport, binary):
    """Alpha and Bravo are friends and send each other goods, Charlie is a stranger, and Delta
    is away. The server is killed on the way."""
    names = ("Alpha", "Bravo", "Charlie", "Delta")
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_ITEMS=str(catalog))

        def enter(port, *who):
            out = [Player(pipe, port, n, request(root, 2, password, n.encode())) for n in who]
            for p in out:
                p.join("HARBOR")
            return out
        with listener(binary, root, host, env, crash=True) as port:
            for name in names:
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b, c = enter(port, "Alpha", "Bravo", "Charlie")
            a.buy("dirt")
            a.ask("/mail", "Nobody has written", panel=True)
            a.ask("/mail to Nobody", "no player with this name")
            a.ask("/mail to delta", "Letter to Delta", panel=True)
            a.press("send", text="Meet me at the pier")
            a.hears("Your letter to Delta was sent")
            a.ask("/mail write Bravo again", "Wait a few seconds")
            # Goods are for friends.
            c.ask("/mail write Alpha hello there", "Your letter to Alpha was sent")
            a.hears("Charlie`` wrote you a letter")
            time.sleep(5.2)
            a.ask("/mail send Bravo dirt 5 0 a gift", "friends only")
            a.ask("/friend Bravo", "was asked"), b.ask("/friend Alpha", "your friend now")
            dirt = a.bag[DIRT]
            a.ask("/mail pack Bravo", "Goods for Bravo", panel=True)
            a.sees_new(lambda: a.press(f"item.{DIRT}"))
            a.sees("Dirt for Bravo", "You cannot take back")
            sure = a.panels[-1]
            a.sees("Gems to send too")
            purse = a.credits
            a.press("send", count=7, gems=4, text="For your garden")
            a.hears("7 Dirt and 4 gems are on the way to Bravo")
            a.wait(lambda: a.credits == purse - 4, f"4 gems out of {purse}")
            a.press("send", sure, count=7, gems=4, text="For your garden")
            a.wait(lambda: a.bag[DIRT] == dirt - 7, "dirt that was sent")
            a.drain()
            require(a.bag[DIRT] == dirt - 7, f"sent twice, {a.bag[DIRT]} of {dirt}")
            require(a.credits == purse - 4, f"paid twice, {a.credits} of {purse}")
            b.hears("Alpha`` sent you 7 Dirt and 4 gems")
            b.wait(lambda: b.credits is not None, "the purse of Bravo")
            b.ask("/mail", "NEW: Alpha, with 7 Dirt and 4 gems", panel=True)
            had = b.credits
            b.sees_new(lambda: b.press("row.0"))
            page = b.sees("Letter from Alpha", "For your garden", "Take 7 Dirt and 4 gems")
            require("|delete|" not in page, "goods that can be thrown away")
            for _ in range(2):
                b.press("take", page)
            b.hears("You took 7 Dirt and 4 gems")
            b.wait(lambda: b.bag.get(DIRT) == 7, "dirt from a letter")
            b.wait(lambda: b.credits == had + 4, f"4 gems on top of {had}")
            b.drain()
            require(b.bag[DIRT] == 7, f"taken twice, {b.bag}")
            require(b.credits == had + 4, f"gems twice, {b.credits} of {had}")
            b.ask("/mail", "1 of|row.0", panel=True)
            require("NEW" not in b.panels[-1] and "with" not in b.panels[-1].split("Write to")[0].split("row.0")[1], b.panels[-1])
            # Ignored players hear the same as everyone, and nothing arrives.
            b.ask("/ignore Charlie", "no longer read")
            c.ask("/mail write Bravo buy my stuff", "Your letter to Bravo was sent")
            b.drain()
            b.ask("/mail", "Letter|row.0", panel=True)
            require("Charlie" not in b.panels[-1], "a letter of somebody who is ignored")
            # The last parcel is only stored. Nobody reads it before the server dies.
            time.sleep(5.2)
            a.buy("dirt")
            # It is the same as the first one, whose place is free again, and its gems wait as well.
            a.ask("/mail send Bravo dirt 7 4 another one", "7 Dirt and 4 gems are on the way")
            held = b.credits
            for p in (a, b, c):
                p.quit()
        with listener(binary, root, host, env) as port:
            token = request(root, 2, password, b"Bravo")
            b, d = Player(pipe, port, "Bravo", token), Player(pipe, port, "Delta", request(root, 2, password, b"Delta"))
            for p in (b, d):
                p.hears("New letters: 1")
                p.join("HARBOR")
            d.ask("/mail", "NEW: Alpha", panel=True)
            d.sees_new(lambda: d.press("row.0"))
            d.sees("Meet me at the pier")
            d.press("delete")
            d.hears("The letter is gone")
            d.ask("/mail", "Nobody has written", panel=True)
            b.ask("/mail", "NEW: Alpha, with 7 Dirt and 4 gems", panel=True)
            b.sees_new(lambda: b.press("row.0"))
            require(b.credits == held, f"{b.credits} gems before they are taken, not {held}")
            b.press("take")
            b.wait(lambda: b.bag.get(DIRT) == 14, "dirt after a restart")
            b.wait(lambda: b.credits == held + 4, f"4 gems on top of {held}")
            for p in (b, d):
                p.quit()
    print("Mail: letters, goods for friends, taking once, ignoring, players who were away and a killed server passed.")


def lettergems(transport, binary):
    """Gems go with a letter and on their own. The server is killed between the two writings."""
    names = ("Alpha", "Bravo")
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_ITEMS=str(catalog))

        def enter(port, *who):
            out = [Player(pipe, port, n, request(root, 2, password, n.encode())) for n in who]
            for p in out:
                p.join("HARBOR")
            return out
        with listener(binary, root, host, env, crash=True) as port:
            for name in names:
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b = enter(port, "Alpha", "Bravo")
            a.buy("dirt")
            a.ask("/friend Bravo", "was asked"), b.ask("/friend Alpha", "your friend now")
            a.ask("/mail pack Bravo", "Goods for Bravo", panel=True)
            a.sees_new(lambda: a.press("gems"))
            a.sees("Gems for Bravo", "Gems leave your purse for good")
            sure = a.panels[-1]
            had = a.credits
            a.press("send", sure, gems=12, text="For your garden")
            a.wait(lambda: a.credits == had - 12, f"12 gems out of {had}")
            a.drain()
            require(a.credits == had - 12, f"paid twice, {a.credits} of {had}")
            b.hears("Alpha`` sent you 12 gems")
            for p in (a, b):
                p.quit()
        with listener(binary, root, host, env) as port:
            token = request(root, 2, password, b"Bravo")
            b = Player(pipe, port, "Bravo", token)
            b.hears("New letters: 1")
            b.join("HARBOR")
            b.ask("/mail", "NEW: Alpha, with 12 gems", panel=True)
            b.drain()
            # Alpha is back, so the notice of what arrived reaches them.
            a2 = Player(pipe, port, "Alpha", request(root, 2, password, b"Alpha"))
            a2.join("HARBOR")
            a2.wait(lambda: a2.credits is not None, "the purse of Alpha")
            had = a2.credits
            require(had == 90 - 12, f"{had} gems of Alpha, not 78")
            b.ask("/mail gems Alpha 5 more", "5 gems are on the way")
            b.ask("/mail gems Alpha 0", "expected a number from 1 to 1000000")
            a2.hears("Bravo`` sent you 5 gems")
            a2.wait(lambda: a2.credits == had + 5, f"5 gems on top of {had}")
            a2.drain()
            require(a2.credits == had + 5, f"paid twice, {a2.credits} of {had}")
            for p in (a2, b):
                p.quit()
    print("Letter gems: a gift of gems alone, paid once, and a purse that cannot pay passed.")


def announce(transport, binary):
    """A paid line for everyone, taken back in time and too late, an ignored sender, a muted one,
    and a server that is killed while a line waits."""
    names = ("Alpha", "Bravo", "Charlie")
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="200", KELP_QA_OPERATORS="Alpha")

        def enter(port, *who):
            out = [Player(pipe, port, n, request(root, 2, password, n.encode())) for n in who]
            for p in out:
                p.join("HARBOR")
            return out

        plain = {k: v for k, v in env.items() if k != "KELP_QA_OPERATORS"}
        with listener(binary, root, host, plain) as port:
            for name in names:
                require(request(root, 1, password, name.encode()) == 1, "registration")
        with listener(binary, root, host, env, crash=True) as port:
            a, b, c = enter(port, "Alpha", "Bravo", "Charlie")
            a.wait(lambda: a.credits is not None, "the purse of Alpha")
            purse = a.credits
            # The page costs nothing. It counts who would read it.
            c.ask("/ignore Alpha", "no longer read")
            a.ask("/announce hello there", "hello there(.|\\n)*25 gems(.|\\n)*read it now: 1", panel=True)
            a.drain()
            require(a.credits == purse, f"a page cost {purse - a.credits} gems")
            page = a.panels[-1]
            a.press("send", page), a.press("send", page)
            a.hears("goes out in 10 seconds")
            a.wait(lambda: a.credits == purse - 25, f"25 gems out of {purse}")
            # Taken back in time. Nobody hears it, and the gems come back once.
            a.ask("/announce-cancel", "You have your gems back")
            a.wait(lambda: a.credits == purse, f"the price back, not {a.credits}")
            a.ask("/announce-cancel", "No announcement of yours waits")
            a.ask("/announce-send come to my world", "goes out in 10 seconds")
            a.ask("/announce-send twice", "still waits")
            time.sleep(10)
            for p in (a, b):
                p.hears(r"\[Announcement\]`` `wAlpha`` in `wHARBOR``: `2come to my world")
            c.drain()
            require(not any("come to my world" in s for s in c.lines), "a line of somebody who is ignored")
            require(not any("hello there" in s for s in b.lines), "a line that was taken back")
            # Everybody has read it, so it stays paid, and the next one has to wait.
            a.ask("/announce-cancel", "cannot be taken back")
            a.ask("/announce-send again", r"Wait \d+ seconds before")
            a.drain()
            require(a.credits == purse - 25, f"{a.credits} gems after a line that was sent")
            # Muted players announce nothing, also if they paid before.
            b.wait(lambda: b.credits is not None, "the purse of Bravo")
            had = b.credits
            b.ask("/announce-send buy my stuff", "goes out in 10 seconds")
            a.ask("/sanction mute Bravo 1h spam", "Bravo is restricted")
            time.sleep(10)
            b.hears("your announcement was not sent")
            b.wait(lambda: b.credits == had, f"{had} gems again, not {b.credits}")
            b.ask("/announce-send buy my stuff", "may not write")
            a.ask("/pardon mute Bravo enough", "no longer restricted")
            # Killed while a line waits.
            b.ask("/announce-send before the kill", "goes out in 10 seconds")
            b.wait(lambda: b.credits == had - 25, "the price of the last line")
            for p in (a, b, c):
                p.process.kill()
                p.process.wait()
        # The one that never went out is paid back once, and the one that did is not.
        for _ in range(2):
            with listener(binary, root, host, env) as port:
                a, b = enter(port, "Alpha", "Bravo")
                a.wait(lambda: a.credits == purse - 25, f"{purse - 25} gems of Alpha, not {a.credits}")
                b.wait(lambda: b.credits == had, f"{had} gems of Bravo, not {b.credits}")
                for p in (a, b):
                    p.quit()
    print("Announcements: page, price, taken back, too late, ignored, muted, a killed server and two restarts passed.")


def pages(transport, binary):
    """The menus, at the same time as everything else."""
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as (a, b, c):
        a.buy("dirt")
        a.ask("/friend Bravo", "was asked")
        b.ask("/friend Alpha", "your friend now")
        menus(a, b, c)


def goods(transport, binary):
    """Everything that is bought, built, planted, dropped and worn.
    A harvest gives gems by luck, so the first ones have to be enough for everything."""
    with played(transport, binary, "Alpha", "Bravo", "Charlie", KELP_QA_ALLOWANCE="300") as (a, b, c):
        a.buy("dirt")
        for part in (blocks, farming, drops, signs, clothing):
            part(a, b, c)


def posts(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        boards(*players)


def cases(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        showing(*players)


def stands(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        dressing(*players)


def shops(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie", KELP_QA_STORE="", KELP_QA_ALLOWANCE="10000") as players:
        vending(*players)


def boxes(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        storing(*players)


def barns(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        keeping(*players)


def kitchens(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        cooking(*players)


def skies(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        clouding(*players)


def rains(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie", "Delta") as players:
        raining(*players)


def fences(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie", KELP_QA_LOCK_HOUR="4") as players:
        fencing(*players)


def tailors(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie", "Delta") as players:
        sewing(*players)


def silks(transport, binary):
    with played(transport, binary, *CREW) as players:
        worming(*players)


def potions(transport, binary):
    with played(transport, binary, *CREW) as players:
        enchanting(*players)


def colors(transport, binary):
    with played(transport, binary, *CREW) as players:
        painting(*players)


def dyes(transport, binary):
    with played(transport, binary, *CREW) as players:
        dyeing(*players)


def lakes(transport, binary):
    with played(transport, binary, *CREW) as players:
        angling(*players)


def kennels(transport, binary):
    for left in (2, 1, 0):
        try:
            with played(transport, binary, "Alpha", "Bravo", "Charlie", KELP_QA_ALLOWANCE="3000") as players:
                return taming(*players)
        except Unlucky as why:
            require(left, f"three rounds of {why}")
            print(f"Battle pets: {why}. Again with a new server.")


def graves(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        mourning(*players)


CREW = ("Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot")


def labs(transport, binary):
    with played(transport, binary, *CREW[:3]) as players:
        brewing(*players)


def synths(transport, binary):
    with played(transport, binary, *CREW) as players:
        synthesizing(*players)


def forges(transport, binary):
    with played(transport, binary, *CREW) as players:
        forging(*players)


def gates(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        asking(*players)


def games(transport, binary):
    with played(transport, binary, "Alpha", "Bravo", "Charlie") as players:
        dicing(*players)


def acting(a, b):
    """Switches, gates, checkpoints and spikes. Alpha owns the world, Bravo watches."""
    torch, gate, spikes, checkpoint = 696, 598, 162, 410
    for item, name in ((torch, "torch"), (gate, "dragon gate"), (spikes, "death spikes"), (checkpoint, "checkpoint")):
        a.ask(f"/find {name}", "1 items", panel=True)
        a.press(f"buy.{item}")
        a.wait(lambda: a.bag.get(item) == 10, name)
    # Alone at first, so that Alpha stands at the entrance and nobody is in the way.
    b.leave(), a.leave()
    a.join("HARBOR"), b.join("HARBOR")
    spot = re.search(r"posXY\|(\d+)\|(\d+)", a.own)
    x, y = (int(spot[1]) + 10) // 32, int(spot[2]) // 32
    near, far = (x + 1, y), (x + 2, y)
    for place in (near, far, (x + 1, y - 1), (x + 2, y - 1)):
        require(a.layers[place][0] == 0, f"no free tile at {place}, {a.layers[place]}")

    def put(x, y):
        return (x * 32 + 6.0, y * 32 + 2.0)

    def step(*to):
        frame = bytearray(61)
        frame[0] = 4
        frame[28:44] = struct.pack("<ffff", *put(*to), 0.0, 0.0)
        time.sleep(0.3)
        a.send(bytes(frame))

    def place(item, spot):
        a.use(item, *spot)
        for p in (a, b):
            p.wait(lambda: p.layers[spot][0] == item, f"{item} at {spot}")
            require(spot not in p.on, "a new switch that is on")

    def turned(on, spot):
        a.crack(*spot)
        for p in (a, b):
            p.wait(lambda: (spot in p.on) == on, f"{'on' if on else 'off'} at {spot}")

    def dig(spot):
        a.use(FIST, *spot)
        for p in (a, b):
            p.wait(lambda: p.layers[spot][0] == 0, f"nothing at {spot}")
            require(spot not in p.on, "a switch that is gone and on")
        a.gather(*spot)
    place(torch, near)
    turned(True, near)
    # Visitors cannot, and somebody who comes later sees it.
    at = len(b.lines)
    b.use(FIST, *near)
    b.hears("You may not do this in this world", at)
    b.leave()
    b.join("HARBOR")
    require(near in b.on, "a switch that is off for a visitor")
    a.sees_new(lambda: a.use(32, *near))
    a.sees("Block inspector", "It is on")
    turned(False, near)
    dig(near)
    # A closed gate stops players, an open one does not, and it never closes on anybody.
    place(gate, near)
    a.puts, b.moves = [], []
    step(*near)
    a.wait(lambda: a.puts, "a closed gate")
    turned(True, near)
    b.drain()
    b.moves, a.puts = [], []
    step(*near)
    b.wait(lambda: b.moves, "a way through the gate")
    a.crack(*near)
    a.drain()
    require(near in a.on and not a.puts, "a gate that closed on a player")
    step(x, y)
    time.sleep(8.5)
    turned(False, near)
    a.puts = []
    step(*near)
    a.wait(lambda: a.puts, "a gate that closed again")
    turned(True, near)
    dig(near)
    # Whoever dies comes back to the checkpoint, until they leave the world.
    place(checkpoint, near)
    a.enter(*near)
    a.wait(lambda: a.home == near[0] + near[1] * a.width, "a checkpoint")
    place(spikes, far)
    a.puts = []
    step(x, y - 1)
    step(x + 1, y - 1)
    a.drain()
    require(not a.puts, f"put to {a.puts} too early")
    step(x + 2, y - 1)
    a.wait(lambda: a.puts, "spikes")
    require(a.puts[-1] == put(*near), f"put to {a.puts[-1]}, not {put(*near)}")
    # Clients say so when somebody touches spikes from the side.
    time.sleep(2.2)
    a.puts = []
    a.text("action|respawn_spike")
    a.wait(lambda: a.puts == [put(*near)], "the checkpoint after spikes")
    a.leave()
    a.join("HARBOR")
    a.puts = []
    time.sleep(2.2)
    a.text("action|respawn")
    a.wait(lambda: a.puts, "the entrance")
    require(a.puts[-1] != put(*near), "a checkpoint of an earlier visit")
    print("Blocks that act: switches, gates, checkpoints, spikes, rights and later visitors passed.")


def ways(transport, binary):
    with played(transport, binary, "Alpha", "Bravo") as players:
        doors(*players)
        acting(*players)


def run(transport, binary):
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    names = ["Alpha", "Bravo", "Charlie"]
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(secrets.token_bytes(4096))
        terrain = os.environ.get("KELP_QA_TERRAIN", "toolkit")
        env = dict(os.environ, **{**ON, "KELP_QA_TERRAIN": terrain}, KELP_QA_ITEMS=str(catalog))

        def connect(port, who):
            return Player(pipe, port, who, request(root, 2, password, who.encode()))

        with listener(binary, root, host, env, crash=True) as port:
            for name in names:
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b, c = players = [connect(port, n) for n in names]
            spot = rights(a, b, c)
            print("Rights: roles, denials, revocation, limits, log and shared worlds passed.")
            chat(a, b, c)
            print("Chat: world, private, global, ignore, friends and help passed.")
            auction = market(a, b, c)
            print("Market: auctions, refunds, offers, trades and expiry passed.")
            about(a, b)
            a.ask("/world role Bravo co-owner", "co-owner")
            a.ask("/world hide", "saved")
            balances = [p.credits for p in players]
            for p in players:
                p.quit()
        # Killed without saving. Everything confirmed must still be there.
        staff = dict(env, KELP_QA_OPERATORS="Alpha")
        with listener(binary, root, host, staff, crash=True) as port:
            a, b, c = players = [connect(port, n) for n in names]
            for p in players:
                p.join("HARBOR")
            remembered(a, b)
            print("Oneself: status, favorites, titles and notes, also after a crash, passed.")
            bulk(a, b)
            operators(a, b, c)
            print("Operators: reports, sanctions, pardons and bulk edits passed.")
            c = players[2] = bans(a, c, lambda n: connect(port, n),
                                  lambda n: request(root, 2, password, n.encode()))
            print("Bans: closed session, refused login and unban passed.")
            b.edits(FIST, *spot, True)
            b.edits(DIRT, *spot, True)
            c.edits(FIST, *spot, False)
            c.ask("/auction list", rf"{auction}: 5 Dirt.*you lead", panel=True)
            c.ask("/friends", "currently have no friends", panel=True)
            a.ask("/friends", "Bravo", panel=True)
            at = len(c.lines)
            b.type("after the restart")
            a.hears("Bravo: after the restart")
            c.read(0.3)
            require(not any("after the restart" in s for s in c.lines[at:]), "ignore list was lost")
            number = re.search(r"Auction (\d+)", a.ask("/auction sell dirt 1 5 1h", "started")).group(1)
            before = b.credits
            b.ask(f"/auction bid {number} 5", "You lead")
            b.wait(lambda: b.credits == before - 5, "credits in escrow")
            a.ask(f"/void-auction {number}", "everything was returned")
            b.hears("An operator ended")
            b.wait(lambda: b.credits == before, "returned bid")
            # Ownership changes only with the consent of the new owner.
            a.ask("/world transfer Charlie", "a minute to accept")
            c.edits(FIST, *spot, False)
            c.ask("/world accept", "You own HARBOR now")
            c.edits(FIST, *spot, True)
            c.edits(DIRT, *spot, True)
            a.edits(FIST, *spot, False)
            a.ask("/world role Alpha builder", "insufficient access|higher")
            a.drain()
            a.sees_new(lambda: a.text(f"action|drop\n|itemID|{DIRT}"))
            lying = len(a.objects)
            a.press("part", count=1)
            a.wait(lambda: len(a.objects) == lying + 1, "something on the ground")
            lying = sorted(a.objects.values())
            # Killed right after the answer, so the ban must already be stored.
            a.ask("/ban Bravo selling accounts", "banned for good")
            b.wait(lambda: b.closed, "closed connection")
            for p in (a, c):
                p.quit()
        with listener(binary, root, host, env) as port:
            require(request(root, 2, password, b"Bravo") == 0, "ban lost in a restart")
            a, c = connect(port, "Alpha"), connect(port, "Charlie")
            a.join("HARBOR")
            c.join("HARBOR")
            require(sorted(c.objects.values()) == lying, f"{c.objects} after a crash, not {lying}")
            a.edits(FIST, *spot, False)
            c.ask("/world info", "belongs to Charlie", panel=True)
            c.type("after the second restart")
            c.hears("you are muted")
            a.ask("/reports", "unknown command")
            c.ask("/offer list", "Nothing", panel=True)
            known = standing(a)
            require(known > 0, "no experience for all the digging")
            a.quit()
            c.quit()
        report = subprocess.check_output(
            [binary, "dev", "ledger-inspect", "--in", root / "database/kelp.redb"], text=True)
        require("reconciled" in report and "Transfer" in report, report)
        require(f"auction {auction}" in report, "running auction in the ledger")
        # Without any switch owned worlds are protected all the same, and commands for
        # them work. Chat does not, so other lines are ignored.
        plain = {k: v for k, v in env.items() if k not in ON}
        with listener(binary, root, host, plain) as port:
            require(request(root, 2, password, b"Bravo") == 0, "ban lost without flags")
            a = connect(port, "Alpha")
            a.join("HARBOR")
            a.edits(FIST, *spot, False)
            a.ask("/world info", "belongs to Charlie", panel=True)
            require(standing(a) == known, "experience was lost in a restart")
            lines = len(a.lines)
            a.type("hello")
            a.read(0.5)
            require(len(a.lines) == lines, "chat without a flag")
            a.quit()
        # Protection cannot be switched off, not even by mistake.
        broken = dict(env, KELP_QA_PERMISSIONS="off")
        refused = subprocess.run([binary, "loopback", root, host], env=broken, timeout=10,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        require(refused.returncode != 0 and b"KELP_QA_PERMISSIONS" in refused.stderr, "bad flags accepted")
        unknown = subprocess.run([binary, "loopback", root, host], timeout=10,
                                 env=dict(env, KELP_QA_OPERATORS="Nobody"),
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        require(unknown.returncode != 0, "operator without an account accepted")
        print(f"Restarts: rights, log, auction, friends, the ground and balances {balances} kept.")
        print("Without switches: owned worlds stay protected.")


def guilds(transport, binary):
    """Guild membership, rights, vault, stale-page guard, late visitor, SIGKILL restart,
    and leader leave succession."""
    names = ("Alpha", "Bravo", "Charlie", "Delta")
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_ITEMS=str(catalog))

        def enter(port, *who):
            out = [Player(pipe, port, n, request(root, 2, password, n.encode())) for n in who]
            for p in out:
                p.join("HARBOR")
            return out

        with listener(binary, root, host, env, crash=True) as port:
            for name in names:
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b, c = enter(port, "Alpha", "Bravo", "Charlie")
            a.ask("/guild", "not in a guild", panel=True)
            a.ask("/guild create Coral Reef", "Coral Reef \\(coral-reef\\) created")
            b.ask("/guild invite Charlie", "not in a guild")
            a.ask("/guild invite Bravo", "Invited Bravo")
            b.hears("Alpha invited you to guild Coral Reef")
            b.ask("/guild invites", "Coral Reef \\(coral-reef\\)", panel=True)
            b.press("accept.0")
            b.hears("You joined Coral Reef")
            a.hears("Bravo joined Coral Reef")
            # Member Bravo cannot invite or kick.
            b.ask("/guild invite Charlie", "only officers")
            a.ask("/guild rank Bravo officer", "Bravo is now officer")
            b.hears("Your rank in Coral Reef is now officer")
            b.ask("/guild invite Charlie", "Invited Charlie")
            c.ask("/guild accept coral-reef", "You joined Coral Reef")
            # Both leader Alpha and officer Bravo hear Charlie join.
            a.hears("Charlie joined Coral Reef")
            b.hears("Charlie joined Coral Reef")
            # Revoked officer cannot kick Charlie.
            a.ask("/guild rank Bravo member", "Bravo is now member")
            b.ask("/guild kick Charlie", "cannot remove")
            # Vault rights, revocation, policy changes, and receipts.
            b.buy("dirt")
            b.ask("/guild vault put dirt 4", "Deposited 4 Dirt.*receipt #")
            b.ask("/guild vault take dirt 1", "only officer or higher")
            a.ask("/guild rank Bravo officer", "Bravo is now officer")
            b.ask("/guild vault take dirt 2", "Withdrew 2 Dirt.*receipt #")
            a.ask("/guild rank Bravo member", "Bravo is now member")
            b.ask("/guild vault take dirt 1", "only officer or higher")
            b.ask("/guild vault policy member", "only the leader")
            a.ask("/guild vault policy member", "require member or higher")
            b.ask("/guild vault take dirt 1", "Withdrew 1 Dirt.*receipt #")
            a.ask("/guild vault policy leader", "require leader or higher")
            b.ask("/guild vault take dirt 1", "only leader or higher")
            a.ask("/guild vault", "Withdraw rank: leader(.|\\n)*Dirt \\(id 2\\): 1", panel=True)
            a.ask("/guild vault log", "Bravo withdrew 2 Dirt(.|\\n)*Bravo deposited 4 Dirt", panel=True)
            # Cycle contributions, milestones, and late-visitor refusal (R07.03).
            a.buy("dirt")
            b.ask("/guild contribute dirt 6", "Contributed 6 Dirt \\(\\+60 pts.*Guild total: 60 pts")
            a.ask("/guild contribute dirt 4", "Guild total: 100 pts.*Milestone reached: 100")
            b.hears("Coral Reef reached the 100 contribution milestone")
            a.ask("/guild contributions", "Cycle #1 - Coral Reef.*Total: 100 pts", panel=True)
            # Leadership transfer and guild chat.
            a.ask("/guild transfer Bravo", "Bravo is now the leader")
            b.hears("You are now the leader of Coral Reef")
            b.ask("/guild chat hello crew", r"\[guild\] Bravo: hello crew")
            a.hears(r"\[guild\] Bravo: hello crew")
            c.hears(r"\[guild\] Bravo: hello crew")
            # Late visitor sees the guild in directory and cannot use guild chat, vault, or contributions.
            (d,) = enter(port, "Delta")
            d.ask("/guild list", "Coral Reef \\(coral-reef\\) - 3 members", panel=True)
            d.ask("/guild chat intruder", "not in a guild")
            d.ask("/guild vault", "not in a guild")
            d.ask("/guild vault put dirt 1", "not in a guild")
            d.ask("/guild contributions", "not in a guild")
            d.ask("/guild contribute dirt 1", "not in a guild")
            for p in (a, b, c, d):
                p.quit()
        # Server killed with SIGKILL. Membership, leader, ranks, vault items, policy, receipts, and contributions must survive.
        with listener(binary, root, host, env) as port:
            a, b, c = enter(port, "Alpha", "Bravo", "Charlie")
            b.ask("/guild", "Coral Reef(.|\\n)*Your rank: leader", panel=True)
            b.ask("/guild members", "Bravo: leader(.|\\n)*Alpha: officer", panel=True)
            b.ask("/guild vault", "Withdraw rank: leader(.|\\n)*Dirt \\(id 2\\): 1", panel=True)
            b.ask("/guild vault log", "Bravo deposited 4 Dirt", panel=True)
            b.ask("/guild contributions", "Total: 100 pts(.|\\n)*Milestones: 1 / 4", panel=True)
            # Leader Bravo leaves -> Officer Alpha becomes Leader; Charlie also notified.
            b.ask("/guild leave", "You left Coral Reef")
            a.hears("Bravo left Coral Reef. You are now the leader")
            c.hears("Bravo left Coral Reef")
            # Alpha leaves -> Member Charlie becomes Leader.
            a.ask("/guild leave", "You left Coral Reef")
            c.hears("Alpha left Coral Reef. You are now the leader")
            # Last member cannot dissolve while vault still holds items.
            c.ask("/guild leave", "empty the guild vault")
            c.ask("/guild vault take dirt 1", "Withdrew 1 Dirt")
            # Now Charlie leaves -> guild dissolved.
            c.ask("/guild leave", "dissolved")
            c.ask("/guild list", "No guilds exist yet", panel=True)
            # Recreated guild with same name does not inherit old vault log or contributions.
            c.ask("/guild create Coral Reef", "Coral Reef \\(coral-reef\\) created")
            c.ask("/guild vault log", "No vault transactions yet", panel=True)
            c.ask("/guild contributions", "Total: 0 pts", panel=True)
            c.ask("/guild leave", "dissolved")
            # Stale dialog page from an old guild is refused after switching guilds,
            # and frozen contributor Bravo cannot contribute to a different guild in the same cycle.
            a.ask("/guild create Reef One", "Reef One \\(reef-one\\) created")
            b.ask("/guild create Reef Two", "Reef Two \\(reef-two\\) created")
            b.ask("/guild contribute dirt 1", "locked to another guild")
            b.ask("/guild contributions", "frozen to guild Coral Reef", panel=True)
            a.ask("/guild invite Charlie", "Invited Charlie")
            b.ask("/guild invite Charlie", "Invited Charlie")
            c.ask("/guild accept reef-one", "You joined Reef One")
            c.ask("/guild", "Reef One", panel=True)
            c.sees_new(lambda: c.press("leave"))
            old_leave = c.panels[-1]
            c.ask("/guild leave", "You left Reef One")
            c.ask("/guild accept reef-two", "You joined Reef Two")
            at = len(c.lines)
            c.press("leave", old_leave)
            c.hears("no longer in that guild", at)
            c.ask("/guild", "Reef Two", panel=True)
            for p in (a, b, c):
                p.quit()
        # An operator ends the cycle, which frees Bravo for the new guild. The next one is worth
        # gems, and the server is killed right after it ended.
        staff = dict(env, KELP_QA_OPERATORS="Alpha")
        with listener(binary, root, host, staff, crash=True) as port:
            a, b, c = enter(port, "Alpha", "Bravo", "Charlie")
            b.ask("/guild settle", "unknown command")
            a.ask("/guild settle 1", "Settled Cycle #1: 1 guilds ranked. #1 Coral Reef \\(100 pts, 0 gems")
            a.ask("/guild settle 1", "already settled.*No changes made")
            b.ask("/guild claim 1", "not eligible")
            while b.bag.get(DIRT, 0) < 90:
                # The store opens twice a second.
                time.sleep(0.6)
                b.buy("dirt")
            c.buy("dirt")
            c.ask("/guild contribute dirt 10", "\\+100 pts.*Milestone reached: 100")
            b.ask("/guild contribute dirt 90", "\\+900 pts.*Guild total: 1000 pts.*Milestone reached: 1000")
            c.hears("Reef Two reached the 1000 contribution milestone")
            a.ask("/guild leaderboard", "#1 Reef Two - 1000 pts - 500 gems", panel=True)
            a.ask("/guild settle 2", "#1 Reef Two \\(1000 pts, 500 gems/member\\)")
            b.hears("Guild Cycle #2 settled! Reef Two placed #1")
            for p in (a, b, c):
                p.process.kill()
                p.process.wait()
        with listener(binary, root, host, staff, crash=True) as port:
            a, b = enter(port, "Alpha", "Bravo")
            b.ask("/guild leaderboard 2", "Settled Cycle #2(.|\\n)*#1 Reef Two - 1000 pts", panel=True)
            a.ask("/guild claim 2", "not eligible")
            b.ask("/guild claim 2", "Claimed 500 gems for Cycle #2")
            b.wait(lambda: b.credits is not None and b.credits >= 500, "500 gems")
            purse = b.credits
            for p in (a, b):
                p.process.kill()
                p.process.wait()
        with listener(binary, root, host, staff) as port:
            (b,) = enter(port, "Bravo")
            b.ask("/guild claim 2", "already")
            b.buy("dirt")
            b.wait(lambda: b.credits == purse - 10, f"one reward and 10 gems spent of {purse}")
            b.quit()
    print("Guilds: membership, rights, vault, contributions, cycles, rewards once, stale pages, transfer, chat, late visitor, crash and succession passed.")


def anticheat(transport, binary):
    """Item 3 of KELP-04 from the outside. A player edits where it cannot reach, walks faster
    than a player walks, and answers a page that is no longer open. A late visitor and a player
    without rights are in the same world, and the honest ones are never refused."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="300")
        errors = root.parent / "server.err"
        kept = open(errors, "wb")
        with listener(binary, root, host, env, errors=kept) as port:
            for name in ("Alpha", "Bravo", "Charlie"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b, c = [Player(pipe, port, name, request(root, 2, password, name.encode()),
                              life=300) for name in ("Alpha", "Bravo", "Charlie")]
            for p in (a, b):
                p.punches = 3
                p.join("HARBOR")
            # An honest edit next door works, and the same tool ten tiles away does not.
            x, y = ground(a)
            a.edits(FIST, x, y, True)
            here = int(a.ids[a.name])
            require(here in a.looks, "no avatar")
            far = (x + 10, y)
            a.drain()
            before, told = len(a.tiles), len(a.lines)
            a.use(FIST, *far)
            a.read(0.6)
            require(len(a.tiles) == before, f"a tile ten tiles away changed: {a.tiles[before:]}")
            require(any("Out of reach" in s for s in a.lines[told:]),
                    f"no refusal of the far tile, only {a.lines[told:]}")
            # HARBOR belongs to Alpha, so a player who comes later may not build
            # there. A world without an owner is open to all, and there the late
            # visitor does build.
            c.punches = 3
            c.join("HARBOR")
            b.edits(FIST, x, y, False)
            c.leave()
            c.join("REEF")
            c.buy("dirt")
            spot = ground(c)
            c.edits(FIST, *spot, True)
            c.edits(DIRT, *spot, True)
            # Walking faster than a player walks is answered with the true place.
            me = re.search(r"posXY\|(\d+)\|(\d+)", a.own)
            tx, ty = float(me[1]), float(me[2])
            step = lambda to: a.send(movement_frame(to, ty))
            a.drain()
            a.puts = []
            for _ in range(6):
                step(tx + 640)
                time.sleep(0.15)
            a.wait(lambda: a.puts, "correction of a teleport")
            require(a.puts[-1] == (tx, ty), f"put to {a.puts[-1]}, not {(tx, ty)}")
            a.puts = []
            step(tx + 32)
            b.wait(lambda: b.moves and struct.unpack_from("<f", b.moves[-1][1], 28)[0] == tx + 32,
                   "an honest step still shows")
            # An answer to a page that is gone is refused, and changes nothing.
            a.drain()
            shown = len(a.panels)
            a.text("action|dialog_return\ndialog_name|kd_no_such_page\nbuttonClicked|take\n")
            a.read(0.6)
            require(len(a.panels) == shown, "a page from nothing was drawn")
            # A cheat who keeps tapping far tiles is written to stderr; the honest
            # players who built and punched next door are not.
            watched = lambda: [s for s in errors.read_text().splitlines() if s.startswith("qa watch ")]
            require(not watched(), f"a watch line before the cheat: {watched()}")
            for _ in range(25):
                a.use(FIST, *far)
            a.read(0.6)
            for p in (a, b, c):
                p.quit()
        kept.close()
        watch = [json.loads(s[9:]) for s in errors.read_text().splitlines()
                 if s.startswith("qa watch ")]
        # Only the account that kept tapping far tiles has a watch line; the two
        # honest players have none.
        require(len({w["account"] for w in watch}) == 1 and watch[0]["score"] > 60
                and watch[0]["rule"] == "Reach", f"the watch lines are wrong: {watch}")
    print("Reach: far tiles, a late visitor, a visitor without rights, a teleport and a stale page passed.")


def movement_frame(x, y):
    """A movement frame of the stock client, as far as one tile per step."""
    frame = bytearray(61)
    frame[0] = 4
    frame[16:20] = struct.pack("<I", 0x20)
    frame[28:44] = struct.pack("<ffff", x, y, 250.0, 0.0)
    return bytes(frame)


def fairs(transport, binary):
    """An event with weather over a world with a machine of its own. The server is killed in it,
    the event ends while it is off, and rewards are paid once. Charlie comes late."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password, machine = secrets.token_urlsafe(24).encode(), 934
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog, packs = root.parent / "synthetic.bin", root.parent / "packs"
        catalog.write_bytes(item_file())
        packs.mkdir()
        # In every version two blocks. The second one asks for a harvest as well.
        for version, more in ((1, {}), (2, {"harvest": 1})):
            (packs / f"{version}.json").write_text(json.dumps({
                "id": "ditch-day", "version": version, "name": "Ditch Day", "about": "Dig ditches.",
                "goals": {"break": 2, **more}, "gems": 40, "places": [20], "weather": 932}))
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="1000", KELP_QA_OPERATORS="Alpha", KELP_EVENT_PACKS=str(packs))

        def enter(port, *who):
            out = []
            for name in who:
                out.append(Player(pipe, port, name, request(root, 2, password, name.encode()), life=300))
                out[-1].punches = 3
                out[-1].join("HARBOR")
            return out

        def sky(number, *players):
            for p in players:
                p.wait(lambda: p.sky == number, f"weather {number}, not {p.sky}")
        plain = {k: v for k, v in env.items() if k != "KELP_QA_OPERATORS"}
        with listener(binary, root, host, plain) as port:
            for name in ("Alpha", "Bravo", "Charlie"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
        with listener(binary, root, host, env, crash=True) as port:
            a, b = enter(port, "Alpha", "Bravo")
            a.ask("/find weather machine", "items", panel=True)
            a.press(f"buy.{machine}")
            a.wait(lambda: a.bag.get(machine), "a machine")
            a.buy("dirt")
            b.buy("dirt")
            middle = a.map.index(6)
            x, y = middle % a.width - 1, middle // a.width
            a.use(machine, x, y)
            a.wait(lambda: a.layers[x, y][0] == machine, "a new machine")
            a.crack(x, y)
            sky(2, a, b)
            b.ask("/event plan ditch-day 1 5", "unknown command")
            a.ask("/event plan nothing 1 5", "no such event pack")
            a.ask("/events", "Nothing is planned", panel=True)
            a.ask("/event zone +07:00", "UTC\\+07:00")
            # An hour that is over in 45 to 105 seconds.
            local = time.time() + 7 * 3600
            end = (int(local + 45) // 60 + 1) * 60
            began = time.strftime("%Y-%m-%d %H:%M", time.gmtime(end - 3600))
            at = len(b.lines)
            a.ask(f"/event plan ditch-day 1 5 {began}", "Event #1 runs from")
            b.hears("Ditch Day`` ends in", at)
            sky(4, a, b)
            # Turning the machine changes nothing to see while the event decides.
            b.ask("/event show 1", "Break blocks: 0 of 2(.|\\n)*40 gems for everyone", panel=True)
            b.ask("/event claim 1", "when the event is over")
            a.ask("/event use ditch-day 2", "uses version 2")
            b.ask("/event show 1", "Harvest ripe trees: 0 of 1", panel=True)
            a.ask("/event back ditch-day", "back at version 1")
            a.ask("/world role Bravo builder", "Bravo is now builder")
            spot = middle % a.width + 1, y
            for p, tile in ((b, (spot[0] + 1, y)), (a, spot)):
                for _ in range(2):
                    p.edits(DIRT, *tile, True)
                    p.edits(FIST, *tile, True)
                p.hears("All goals reached:`` Ditch Day")
            # Counts are written every five seconds.
            time.sleep(6)
            for p in (a, b):
                p.process.kill()
                p.process.wait()
        rest = end - (time.time() + 7 * 3600)
        require(rest > 0, "too slow, the event is over already")
        time.sleep(rest + 1)
        with listener(binary, root, host, env, crash=True) as port:
            a, b, c = enter(port, "Alpha", "Bravo", "Charlie")
            # The machine was never turned off, so its weather is back.
            sky(2, a, b, c)
            c.ask("/event show 1", "2 took part, 2 reached all goals(.|\\n)*no reward for you", panel=True)
            c.ask("/event claim 1", "no reward for you")
            b.ask("/event claim 1", "Ditch Day:`` you got 60 gems")
            # 1000 at first, 10 for dirt, and what lay on the ground.
            b.wait(lambda: b.credits and b.credits >= 1050, f"60 gems more, not {b.credits}")
            purse = b.credits
            for p in (a, b, c):
                p.process.kill()
                p.process.wait()
        with listener(binary, root, host, env) as port:
            a, b = enter(port, "Alpha", "Bravo")
            b.ask("/event claim 1", "already")
            b.buy("dirt")
            b.wait(lambda: b.credits == purse - 10, f"one reward and 10 gems spent of {purse}")
            a.ask("/event show 1", "claim", panel=True)
            at = len(a.lines)
            a.press("claim")
            a.hears("Ditch Day:`` you got 40 gems", at)
            for p in (a, b):
                p.quit()
    print("Events: zone, plan, weather before a machine, versions, counts, a killed server, an end while it was off, one reward and a late visitor passed.")


def achievements(transport, binary):
    """Counts that grow, rewards that come once, a collection that forgets nothing, somebody
    who has done nothing, and a server that is killed."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password, seed = secrets.token_urlsafe(24).encode(), 3
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="1000")

        def enter(port, *who):
            out = []
            for name in who:
                out.append(Player(pipe, port, name, request(root, 2, password, name.encode()), life=300))
                out[-1].punches = 3
                out[-1].join("HARBOR")
            return out

        with listener(binary, root, host, env, crash=True) as port:
            for name in ("Alpha", "Bravo", "Charlie"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b = enter(port, "Alpha", "Bravo")
            door = a.map.index(6)
            x, y = door % a.width + 2, door // a.width - 1
            a.ask("/achievements", r"Bricklayer: 0 of 50 \(5 gems\)", panel=True)
            b.ask("/collection", "0 different things", panel=True)
            while not any("Achievement:`` Bricklayer" in s for s in a.lines):
                if a.bag.get(DIRT, 0) < 8:
                    a.buy("dirt")
                require(a.credits > 50, "no Bricklayer for all the gems")
                a.edits(DIRT, x, y, True)
                a.edits(FIST, x, y, True)
                a.loot(x, y)
            a.hears("Achievement:`` Rubble Maker. You got 5 gems")
            require(any("Bricklayer" in s for s in a.over), "nothing on the screen")
            require("audio/achievement.wav" in a.sounds and not b.sounds, f"{a.sounds}, {b.sounds}")
            a.ask("/achievements", r"Town Planner: 5\d of 1000(.|\n)*Earned: (.|\n)*Bricklayer", panel=True)
            a.sees_new(lambda: a.press("collection"))
            a.sees("Your collection", "Dirt Seed", "Dirt")
            # The first splice of a life.
            require(a.bag.get(seed, 0) >= 2, f"two seeds in {a.bag}")
            a.drain()
            had = a.credits
            a.use(seed, x, y)
            a.wait(lambda: a.layers[x, y][0] == seed, "a tree")
            a.use(seed, x, y)
            a.hears("Achievement:`` First Graft")
            a.wait(lambda: a.credits == had + 5, f"5 gems on top of {had}, not {a.credits}")
            # A thing that was bought and is used up stays in the collection.
            b.buy("dirt")
            b.ask("/collection", "1 different things(.|\\n)*Dirt", panel=True)
            a.drain()
            money = a.credits
            time.sleep(6)
            for p in (a, b):
                p.process.kill()
                p.process.wait()
        with listener(binary, root, host, env) as port:
            a, c = enter(port, "Alpha", "Charlie")
            a.wait(lambda: a.credits == money, f"{money} gems after a restart, not {a.credits}")
            a.ask("/achievements", r"Town Planner: 5\d of 1000(.|\n)*Seed Scholar: 1 of 50", panel=True)
            c.ask("/achievements", "You have 0 of 19", panel=True)
            a.drain()
            require(a.credits == money and not any("Achievement:" in s for s in a.lines), "paid again")
            for p in (a, c):
                p.quit()
    print("Achievements: counts, rewards, the screen, a sound, a collection, a beginner and a killed server passed.")


def titles(transport, binary):
    """A title from an achievement is put on by choice, seen once by a player who is there,
    seen by one who comes late, and still there after a killed server. Bravo has none."""
    host, pipe = transport / "enet_host", transport / "enet_pipe"
    password, seed = secrets.token_urlsafe(24).encode(), 3
    word = "`6the Green Fingers``"
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(item_file())
        env = dict(os.environ, **ON, KELP_QA_BLOCKS="toolkit", KELP_QA_ITEMS=str(catalog),
                   KELP_QA_ALLOWANCE="1000", KELP_QA_QUICK_MISSIONS="1")

        def enter(port, *who):
            out = []
            for name in who:
                out.append(Player(pipe, port, name, request(root, 2, password, name.encode()), life=900))
                out[-1].punches = 3
                out[-1].join("HARBOR")
            return out

        with listener(binary, root, host, env, crash=True) as port:
            for name in ("Alpha", "Bravo", "Charlie"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
            a, b = enter(port, "Alpha", "Bravo")
            door = a.map.index(6)
            x, y = door % a.width + 2, door // a.width - 1
            # Without the achievement it cannot be worn, and the page says what it takes.
            a.ask("/title green", "have not earned")
            a.ask("/title", "Green Fingers: for harvest ripe trees: 10", panel=True)
            b.ask("/title", "Green Fingers: for harvest ripe trees: 10", panel=True)
            while not any("Achievement:`` Green Fingers" in s for s in a.lines):
                if a.bag.get(seed, 0) < 1:
                    if a.bag.get(DIRT, 0) < 8:
                        a.buy("dirt")
                    a.edits(DIRT, x, y, True)
                    a.edits(FIST, x, y, True)
                    continue
                require(a.credits > 5, "no Green Fingers for all the gems")
                a.use(seed, x, y)
                a.wait(lambda: a.layers[x, y][0] == seed, "a tree")
                time.sleep(4.3)
                a.use(FIST, x, y)
                a.wait(lambda: a.layers[x, y][0] == 0, "a harvest")
                a.loot(x, y)
            a.hears("Achievement:`` Green Fingers. You got 5 gems")
            a.ask("/title", "Wear: Green Fingers", panel=True)
            require(not b.renames, "a title that nobody wears")
            a.press("green")
            me = int(b.ids["Alpha"])
            b.wait(lambda: b.renames, "a title")
            a.drain(), b.drain()
            require(b.renames == [(me, f"Alpha {word}")], f"names {b.renames}")
            # One who comes late sees the same name and no old sound.
            (c,) = enter(port, "Charlie")
            require(f"Alpha {word}" in c.ids, f"a visitor sees {list(c.ids)}")
            require(not c.sounds and not c.renames, "an old sound for a visitor")
            b.ask("/title", "Green Fingers: for harvest ripe trees: 10", panel=True)
            b.drain()
            require(not b.sounds, f"a sound for another title: {b.sounds}")
            # The server keeps the record now and then, so it is killed after a while.
            time.sleep(6)
            for p in (a, b, c):
                p.process.kill()
                p.process.wait()
        # The server was killed. The title is worn again without being chosen again.
        with listener(binary, root, host, env, crash=True) as port:
            a, c = enter(port, "Alpha", "Charlie")
            require(f"Alpha {word}" in c.ids, f"after a restart a visitor sees {list(c.ids)}")
            a.ask("/title", "Take off: Green Fingers", panel=True)
            for p in (a, c):
                p.quit()
    print("Titles: earned, worn, seen once, a late visitor and a killed server passed.")


if __name__ == "__main__":
    target = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"]))["target_directory"]
    where = (Path(sys.argv[1] if len(sys.argv) > 1 else "target/transport").resolve(),
             Path(target) / "debug/kelp-server")
    # All at the same time, or only those that are named.
    parts = [
        run,
        anticheat,
        pages,
        goods,
        posts,
        games,
        cases,
        stands,
        shops,
        boxes,
        barns,
        kitchens,
        cove,
        gates,
        skies,
        rains,
        fences,
        tailors,
        labs,
        synths,
        forges,
        silks,
        graves,
        potions,
        colors,
        dyes,
        lakes,
        kennels,
        ways,
        garden,
        tutorial,
        letters,
        lettergems,
        announce,
        diary,
        original,
        steams,
        guilds,
        fairs,
        achievements,
        titles,
    ]
    parts = [part for part in parts if part.__name__ in sys.argv[2:] or not sys.argv[2:]]
    require(parts, "unknown part")
    # More at once make a machine stand still that somebody works on, and then everything is late.
    with ThreadPoolExecutor(int(os.environ.get("KELP_QA_PARTS", "10"))) as pool:
        for part in [pool.submit(part, *where) for part in parts]:
            part.result()
