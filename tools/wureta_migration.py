"""Counts what the legacy server has and what Kelp covers, for docs/migration.

Usage: wureta_migration.py LEGACY_SRC [ITEMS_FILE] [--write]

Commands come from the legacy table of commands, kinds of blocks from its mapping of item
categories, screens from the inventory of wureta_dialogs.py and systems from
wureta_inventory.py. What Kelp covers is a judgement and kept in the tables below. A fact
that nobody has read yet is null in the JSON, never guessed. Nothing is executed.

Lists that describe the private repository are written next to the public documents, but
.gitignore keeps them out of Git.
"""
from collections import Counter
import json
from pathlib import Path
import re
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import wureta_inventory

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs/migration"
BEGIN, END = "<!-- counts: begin -->\n", "<!-- counts: end -->\n"
VERIFIED, PARTIAL, OPEN = "AUTOMATED_VERIFIED", "PARTIAL", "DISCOVERED"
OWNER, OUTSIDE, PRESENT = "DEFERRED_OWNER_DECISION", "OUT_OF_SCOPE", "ALREADY_PRESENT"
DONE = {VERIFIED, "CLIENT_VERIFIED", "COMPLETE", PRESENT}
NOT_ELIGIBLE = {OWNER, OUTSIDE, "DEFERRED_CUSTOM_ITEM", "DEFERRED_COMFORT_1_7"}

# Legacy command: command of Kelp that does the same. Each of these is typed by a real
# client in world_qa.py.
COMMANDS = {
    "/help": "/help", "/who": "/who", "/ignore": "/ignore", "/kick": "/kick",
    "/pull": "/pull", "/ban": "/world ban", "/home": "/home", "/sethome": "/sethome",
    "/respawn": "/respawn", "/stats": "/stats", "/msg": "/msg", "/r": "/r", "/me": "/me",
    "/trade": "/trade", "/warp": "/warp", "/time": "/time",
    "/unaccess": "/world remove", "/report": "/report", "/sb": "/all", "/find": "/find", "/title": "/title", "/wardrobe": "/wardrobe",
}
# Systems whose place in the inventory differs from the decision of the feature matrix.
SYSTEMS = {
    "W01": VERIFIED, "W02": PARTIAL, "W03": VERIFIED, "W04": PARTIAL, "W05": VERIFIED,
    "W06": VERIFIED, "W07": PARTIAL, "W08": PARTIAL, "W09": PARTIAL, "W10": PARTIAL, "W11": PARTIAL, "W14": PARTIAL,
    "W15": VERIFIED, "W16": PARTIAL, "W17": PARTIAL, "W18": OWNER, "W19": OWNER,
    "W20": PARTIAL, "W22": VERIFIED, "W25": PARTIAL, "W26": PARTIAL, "W27": PARTIAL, "W28": PARTIAL,
    "W29": PARTIAL, "W30": PARTIAL, "W41": OUTSIDE, "W42": VERIFIED,
}
KINDS = {
    "Foreground_Block": PARTIAL, "Background_Block": PARTIAL, "Back": PARTIAL,
    "Platform": PARTIAL, "Bedrock": VERIFIED, "Main_Door": VERIFIED, "Fist": VERIFIED,
    "Wrench": PARTIAL, "Seed": PARTIAL, "Sign": PARTIAL, "Door": PARTIAL, "Portal": PARTIAL, "Clothing": PARTIAL,
    "Checkpoint": VERIFIED, "Deadly_Block": VERIFIED, "Toggleable_Foreground": VERIFIED, "Switch_Block": VERIFIED,
    "Pain_Block": PARTIAL, "Bouncy": PARTIAL, "Trampoline_Block": PARTIAL, "SFX_Foreground": PARTIAL,
    "Animated_Foreground_Block": PARTIAL, "Chest": PARTIAL, "Mailbox": VERIFIED, "Bulletin_Board": VERIFIED, "Random_Block": VERIFIED,
    "Display": VERIFIED, "Display_Shelf": VERIFIED, "Donation_Box": VERIFIED, "Mannequin": VERIFIED, "Vending": VERIFIED,
    "Safe_Vault": VERIFIED, "Untrade_A_Box": PARTIAL, "Provider": VERIFIED, "Oven": VERIFIED, "Weather_Machine": VERIFIED, "Lock": PARTIAL, "Sewing_Machine": VERIFIED,
    "Chemical_Combiner": VERIFIED, "Chemsynth": VERIFIED, "Chemsynth_Tank": VERIFIED, "Forge": VERIFIED, "Silkworm": VERIFIED,
}
# Screens of the first families that were built again, counted in the redesign tracker, and the
# questions for dropping, for trashing, for a sign and for a door, the page of a board and its question, the page of a dice, the page of a block with goods, the question for a gift, the page of a mannequin, both pages of a vending machine with their two questions, the page of a storage box and its question, the pages of an oven, of a recipe and of the heat, both questions of a password door and of a gateway, the pages of the weather machines with settings (one function for four of them, another for infinity), the page of a lock, the question for a stitch, the page of a Chemsynth, and status, titles and notebook.
SCREENS_DONE = 37
AUDIT = ("required_items", "dependencies", "persistent_state", "legacy_behavior", "known_defects",
         "improvements", "strategy", "performance_status", "blockers")


def entry(key, name, category, source, status, **more):
    row = {"id": key, "name": name, "category": category, "source": source, "status": status,
           "entry_point": None, "commands": None, "dialogs": None, "permission": None,
           "kelp_equivalent": None, "test_status": "world_qa.py" if status == VERIFIED else None,
           "client_status": "not seen", **dict.fromkeys(AUDIT)}
    return {**row, **more}


def places(root):
    """Where each method of the legacy server is defined."""
    found = {}
    for path in sorted(root.rglob("*.rs")):
        for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
            if m := re.search(r"\bfn (\w+)", line):
                found.setdefault(m[1], f"{path.relative_to(root).as_posix()}:{number}")
    return found


def commands(root, where):
    text = (root / "server/admin/commands.rs").read_text()
    rows = re.findall(r'Command \{\s*name: "([^"]+)",\s*level: ([\w:]+),\s*run: Server::(\w+)', text)
    # A table that is read only in part would make every percentage wrong.
    if len(rows) != len(re.findall(r"^        run: ", text, re.M)):
        raise SystemExit("some legacy commands were not read")
    typed = (ROOT / "tools/world_qa.py").read_text()
    if missing := [k for k in COMMANDS.values() if f'"{k}' not in typed]:
        raise SystemExit(f"no test types {missing}")
    return [entry(f"C{n:03}", name, "Command", where.get(run), VERIFIED if name in COMMANDS else OPEN,
                  entry_point=run, permission=level.split("::")[-1], commands=[name],
                  kelp_equivalent=COMMANDS.get(name))
            for n, (name, level, run) in enumerate(rows, 1)]


def categories(path):
    """Number of items for each action type of an item file. Reads, never writes."""
    data = path.read_bytes()
    version, count = struct.unpack_from("<hi", data)
    if version != 27:
        raise SystemExit(f"item file has version {version}, not 27")
    at, found = 6, Counter()

    def text(at):
        return at + 2 + struct.unpack_from("<H", data, at)[0]
    for number in range(count):
        if struct.unpack_from("<i", data, at)[0] != number:
            raise SystemExit(f"item {number} is not where it should be")
        found[data[at + 6]] += 1
        at = text(text(at + 8)) + 23
        at = text(at) + 8
        for _ in range(4):
            at = text(at)
        at += 24
        for _ in range(3):
            at = text(at)
        at = text(text(text(at + 80) + 46)) + 19
        at = text(text(text(at) + 5) + 5)
    if at != len(data):
        raise SystemExit("bytes left after the last item")
    return found


def blocks(root, items):
    text = (root / "items/kind.rs").read_text()
    types = {name: int(number) for number, name in re.findall(r'(\d+) => "(\w+)"', text)}
    mapped = re.findall(r'^        "(\w+)" => BlockType::(\w+),', text, re.M)
    sources = {p: p.read_text(errors="replace") for p in sorted((root / "server").rglob("*.rs"))}
    counts, rows = categories(items) if items else {}, []
    for n, (name, kind) in enumerate(mapped, 1):
        used = [p.relative_to(root).as_posix() for p, t in sources.items() if f"BlockType::{kind}" in t]
        rows.append(entry(f"B{n:02}", name, "Kind of block", "items/kind.rs", KINDS.get(name, OPEN),
                          entry_point=used or None,
                          required_items=counts.get(types.get(name), 0) if items else None))
    return rows


def dialogs():
    path = ROOT / "docs/ui/WURETA_DIALOG_INVENTORY.json"
    if not path.exists():
        raise SystemExit("run wureta_dialogs.py first")
    return [entry(d["id"], d["dialog"], d["family"], f"{d['file']}:{d['line']}", OPEN,
                  entry_point=d["function"], dialogs=[d["dialog"]], permission=d["staff_checks"] or None)
            for d in json.loads(path.read_text())["dialogs"]]


def systems(root):
    files, _, owner = wureta_inventory.measure(root)
    return [entry(f[0], f[1], "System", [n for n in files if owner[n] == f[0]],
                  SYSTEMS.get(f[0], "REWRITE_REQUIRED" if f[3] == "REWRITE" else OPEN),
                  kelp_equivalent=f[4], dependencies=f[5] or None, strategy=f[3])
            for f in wureta_inventory.FEATURES]


def counts(groups):
    rows = ["| | Found | Eligible | Verified by programs | Partial | Not started | Share verified |",
            "|---|--:|--:|--:|--:|--:|--:|"]
    for name, group in groups.items():
        by = Counter(e["status"] for e in group)
        eligible = len(group) - sum(by[s] for s in NOT_ELIGIBLE)
        done, partial = sum(by[s] for s in DONE), by[PARTIAL]
        if name == "Screens":
            done = SCREENS_DONE
        rows.append(f"| {name} | {len(group)} | {eligible} | {done} | {partial} | "
                    f"{eligible - done - partial} | {100 * done / eligible:.1f} % |")
    return "\n".join(rows) + "\n"


def listing(title, group, columns):
    def cell(value):
        value = ", ".join(map(str, value)) if isinstance(value, list) else value
        return "-" if value in (None, "") else str(value).replace("|", "\\|")
    head = f"# {title}\n\nMade by `tools/wureta_migration.py`. Do not edit by hand.\n\n"
    rows = ["| " + " | ".join(columns) + " |", "|" + "---|" * len(columns)]
    rows += ["| " + " | ".join(cell(e[c]) for c in columns) + " |" for e in group]
    return head + "\n".join(rows) + "\n"


if __name__ == "__main__":
    arguments = [a for a in sys.argv[1:] if a != "--write"]
    source = Path(arguments[0])
    groups = {"Systems": systems(source), "Commands": commands(source, places(source)),
              "Screens": dialogs(),
              "Kinds of blocks": blocks(source, Path(arguments[1]) if len(arguments) > 1 else None)}
    made = counts(groups)
    print(made)
    if "--write" in sys.argv:
        every = [e for group in groups.values() for e in group]
        (OUT / "WURETA_COMPLETE_INVENTORY.json").write_text(json.dumps(every, indent=1) + "\n")
        basic = ["id", "name", "status", "source"]
        for name, title, group, columns in (
                ("WURETA_COMPLETE_INVENTORY", "Everything found", every, ["id", "category", *basic[1:]]),
                ("COMMAND_INVENTORY", "Commands", groups["Commands"], [*basic, "permission", "kelp_equivalent"]),
                ("DIALOG_INVENTORY", "Screens", groups["Screens"], [*basic, "category", "entry_point"]),
                ("BLOCK_INTERACTION_INVENTORY", "Kinds of blocks", groups["Kinds of blocks"],
                 ["id", "name", "status", "required_items", "entry_point"])):
            (OUT / f"{name}.md").write_text(listing(title, group, columns))
        progress = OUT / "CURRENT_PROGRESS.md"
        before, rest = progress.read_text().split(BEGIN)
        progress.write_text(before + BEGIN + made + END + rest.split(END)[1])
