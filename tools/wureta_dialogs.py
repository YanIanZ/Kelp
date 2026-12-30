"""Inventory of the dialogs in the legacy source, for docs/ui.

Usage: wureta_dialogs.py LEGACY_SRC REVISION [--write]

Reads Rust as text: string literals with their escapes, functions, tests and calls. A
screen is one identifier built in one function. Callers are found by name, so "caller
found" can be wrong for common names, and "none found" only means that no other function
names this one. Nothing is executed.
"""
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}
CONTROL = re.compile(r"(?:^|\n)((?:add|set|start|end|text|reset|embed|enable|disable)_[a-z_]+)\|([^\n]*)")
BUTTONS = {"add_button", "add_small_font_button", "add_button_with_icon", "add_custom_button",
           "add_image_button", "add_tab_button", "add_label_with_icon_button", "add_checkicon",
           "add_inner_image_label_button", "add_friend_image_label_button"}
INPUTS = {"add_text_input", "add_text_input_password", "add_text_box_input", "add_checkbox",
          "add_item_picker", "add_player_picker"}
STAFF = re.compile(r"\b(\w*(?:is_staff|is_mod|is_admin|is_dev|is_owner_role|staff_level|role_level|"
                   r"admin_level|has_staff|staff_rank|can_moderate|require_role|Role::(?:Mod|Admin|Dev|Owner))\w*)")
# First match wins. Letters are the phases of the assignment.
FAMILIES = [
    ("K", "Staff and administration", r"^admin/|anticheat|dialog_theme|console|edititem|editstore|^cfg_|apply_config|proxys|server_stat|^ban_|punish|^mute|staff"),
    ("B", "Trade", r"trade"),
    ("G", "Social and guild", r"guild|friend|social|mentor|marriage|pair|mail|clash"),
    ("C", "Shop", r"shop|store|growpass|featured|backpack|bundle|supporter|gacha|salesman|qris|piggy|freegems"),
    ("E", "Economy and marketplace", r"market|auction|vend|buyingmachine|exchange|bank|donation|econ_|casino|csn|askall|pay"),
    ("F", "World and ownership", r"lock|world|door|portal|sign|bulletin|vip|access|weather|entrance|spawn"),
    ("H", "Progression and events", r"quest|achiev|epic_goal|biweek|event|festival|valentine|winter|calendar|leaderboard|ranking|monthly|personalreward|role|title|halloween|valhowla"),
    ("I", "Activities and interactive items", r"activity_|pet|surg|machine|recipe|fish|dungeon|steam|gadget|crime|pvp|wizard|altar|auto|farm|harvest|consum|display|mannequin|ultimate|combin|split|spray|seed|lab|^blocks/|voice|npc"),
    ("J", "Account and system", r"login|regis|security|news|help|report|rename|birth|notebook|guest|setting|sidebar|official_ui|password"),
    ("A", "Player profile", r"wrench|profile|self|wardrobe|clothing|player|popup"),
    ("D", "Inventory and items", r"drop|trash|item|inventory|info"),
]


def scan(text):
    """Literals as (offset, value), and the code with literals and comments blanked."""
    code, literals, i, n = list(text), [], 0, len(text)

    def blank(a, b):
        for k in range(a, b):
            if code[k] != "\n":
                code[k] = " "
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            blank(i, j)
            i = j
        elif text.startswith("/*", i):
            depth, j = 1, i + 2
            while depth and j < n:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif (m := re.compile(r'b?r(#*)"').match(text, i)) and not (i and (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = text.find('"' + m[1], m.end())
            literals.append((i, text[m.end():j]))
            blank(i, j + 1 + len(m[1]))
            i = j + 1 + len(m[1])
        elif c == '"':
            out, j = [], i + 1
            while j < n and text[j] != '"':
                if text[j] == "\\":
                    e = text[j + 1]
                    if e == "\n":
                        j += 2
                        while text[j].isspace():
                            j += 1
                        continue
                    if e in "xu":
                        m = re.compile(r"\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\})").match(text, j)
                        out.append("?")
                        j = m.end()
                        continue
                    out.append(ESCAPES.get(e, e))
                    j += 2
                else:
                    out.append(text[j])
                    j += 1
            literals.append((i, "".join(out)))
            blank(i, j + 1)
            i = j + 1
        elif c == "'" and (m := re.compile(r"'(?:\\.[^']*|[^'\\])'").match(text, i)):
            blank(i, m.end())
            i = m.end()
        else:
            i += 1
    return literals, "".join(code)


def block(code, start):
    """End of the item that starts here: its closing brace, or a semicolon."""
    depth, i = 0, start
    while i < len(code):
        c = code[i]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth <= 0:
                return i + 1
        elif c == ";" and depth == 0:
            return i + 1
        i += 1
    return len(code)


class File:
    def __init__(self, path, root):
        self.name = path.relative_to(root).as_posix()
        self.text = path.read_text(errors="replace")
        self.literals, self.code = scan(self.text)
        self.starts = [0] + [m.end() for m in re.finditer("\n", self.text)]
        self.tests = [(m.start(), block(self.code, m.end())) for m in
                      re.finditer(r"#\[(?:cfg\(test\)|(?:tokio::)?test[^\]]*)\]", self.code)]
        self.functions = []
        for m in re.finditer(r"\bfn\s+(\w+)", self.code):
            end = block(self.code, m.end())
            self.functions.append((m.start(), end, m[1]))

    def line(self, at):
        low, high = 0, len(self.starts)
        while high - low > 1:
            mid = (low + high) // 2
            low, high = (mid, high) if self.starts[mid] <= at else (low, mid)
        return low + 1

    def tested(self, at):
        return any(a <= at < b for a, b in self.tests)

    def function(self, at):
        inside = [f for f in self.functions if f[0] <= at < f[1]]
        return max(inside, default=(0, len(self.text), "(file)"))


def family(name, file):
    short = file.removeprefix("server/")
    if re.search(FAMILIES[0][2], short):
        return FAMILIES[0][:2]
    for source in (name.lower(), short.lower()):
        for key, title, pattern in FAMILIES:
            if re.search(pattern, source):
                return key, title
    return "D", "Inventory and items"


def inventory(root):
    files = [File(p, root) for p in sorted(root.rglob("*.rs"))]
    constants, callers = {}, defaultdict(set)
    for f in files:
        for at, value in f.literals:
            if m := re.search(r"const (\w+): &(?:'static )?str\s*=\s*$", f.code[max(0, at - 80):at]):
                constants.setdefault(m[1], value)
        for m in re.finditer(r"(?<!fn )\b(\w+)\s*\(", f.code):
            if not f.tested(m.start()):
                outer = f.function(m.start())[2]
                if outer != m[1]:
                    callers[m[1]].add(outer)
    screens, only_tests = {}, set()
    for f in files:
        for at, value in f.literals:
            found = [m[1] if m[2] else m[1] + "{...}" for m in
                     re.finditer(r"(?:^|\n)end_dialog\|([^|\n]*)(\|)?", value)]
            if re.search(r"\.finish\(\s*$", f.code[max(0, at - 40):at]):
                found.append(value)
            for name in found:
                known = re.fullmatch(r"\{(\w+)\}", name)
                name = constants.get(known[1], name) if known else name
                if f.tested(at):
                    only_tests.add(name)
                    continue
                start, end, function = f.function(at)
                s = screens.setdefault((name, f.name, function), {
                    "line": f.line(at), "variants": 0, "span": (start, end), "file": f})
                s["variants"] += 1
    handlers = defaultdict(list)
    names = {k[0] for k in screens}
    for f in files:
        for at, value in f.literals:
            # Logs and checks name dialogs too, without handling them.
            if value not in names or not value or f.tested(at) or f.name.startswith("net/") or "anticheat/actions" in f.name:
                continue
            end = at + len(f.text[at:]) - len(f.text[at:].lstrip())
            tail = f.code[at:at + len(value) + 200].lstrip()
            head = f.code[max(0, at - 60):at].rstrip()
            arm = re.match(r"(?:\|\s*)*(?:if [^=]*)?=>", tail)
            if not (arm or tail.startswith("|") or re.search(r"(?:==|!=|matches!\([^)]*,|name\(\)[^;]{0,20})$", head)):
                continue
            body = f.code[at:block(f.code, at) if "{" in tail[:40] else at + 400]
            call = re.search(r"=>[^,;]*?self\s*\.\s*(\w+)\(", body, re.S)
            handlers[value].append((f.name, f.line(at), call[1] if call else f.function(at)[2]))
            del end
    rows = []
    for n, ((name, file, function), s) in enumerate(sorted(screens.items(), key=lambda x: (x[0][0].lower(), x[0][1:])), 1):
        f, (start, end) = s["file"], s["span"]
        controls, buttons, inputs, embeds = Counter(), [], [], []
        for at, value in f.literals:
            if start <= at < end:
                for m in CONTROL.finditer(value):
                    controls[m[1]] += 1
                    first = m[2].split("|")[0]
                    if m[1] in BUTTONS and first and "END_" not in m[2]:
                        buttons.append(first)
                    elif m[1] in INPUTS and first:
                        inputs.append(first)
                    elif m[1] == "embed_data" and first:
                        embeds.append(first)
        found = sorted(set(handlers.get(name, [])))
        used = sorted(callers.get(function, ()))
        key, title = family(name, file)
        checks = {m[1] for m in STAFF.finditer(f.code[start:end])}
        for _, _, h in found:
            for g in files:
                for a, b, fn in g.functions:
                    if fn == h:
                        checks |= {m[1] for m in STAFF.finditer(g.code[a:b])}
        dynamic = "{" in name or not name
        rows.append({
            "id": f"D{n:04}", "dialog": name or "(empty)", "dynamic": dynamic, "phase": key,
            "family": title, "file": file, "line": s["line"], "function": function,
            "variants": s["variants"], "called_by": used[:8],
            "caller": "found" if used else "none found",
            "handlers": [{"file": a, "line": b, "function": c} for a, b, c in found],
            "controls": dict(controls.most_common()), "buttons": sorted(set(buttons)),
            "inputs": sorted(set(inputs)), "embedded": sorted(set(embeds)),
            "staff_checks": sorted(checks), "stage": "DISCOVERED"})
    return rows, sorted(only_tests - names)


def summary(rows, only_tests):
    fixed = {r["dialog"] for r in rows if not r["dynamic"]}
    handled = {r["dialog"] for r in rows if r["handlers"]}
    return {
        "identifiers": len(fixed),
        "dynamic_families": len({(r["dialog"], r["file"]) for r in rows if r["dynamic"]}),
        "screens": len(rows),
        "places_that_build_one": sum(r["variants"] for r in rows),
        "screens_with_a_caller": sum(r["caller"] == "found" for r in rows),
        "identifiers_with_a_handler": len(handled & fixed),
        "screens_with_staff_checks_or_in_phase_K": sum(bool(r["staff_checks"]) or r["phase"] == "K" for r in rows),
        "identifiers_only_in_tests": len(only_tests),
    }


def document(rows, only_tests, revision):
    total = summary(rows, only_tests)
    out = ["# Dialogs of Wureta", "",
           f"Revision `{revision}`, made by `tools/wureta_dialogs.py`. Do not edit by hand. All fields",
           "are in [the data file](WURETA_DIALOG_INVENTORY.json).", "",
           "Source text only, nothing was run. Whether a dialog is disabled, deprecated or experimental",
           "cannot be seen this way and is **unknown** for every row. Staff checks are found by name.", "",
           "| Count | |", "|---|--:|"]
    out += [f"| {k.replace('_', ' ').capitalize()} | {v} |" for k, v in total.items()]
    out += ["", "| Phase | Family | Identifiers | Screens | With handler | Without caller |", "|---|---|--:|--:|--:|--:|"]
    for key, title, _ in sorted(FAMILIES):
        mine = [r for r in rows if r["phase"] == key]
        out.append(f"| {key} | {title} | {len({r['dialog'] for r in mine})} | {len(mine)} | "
                   f"{sum(bool(r['handlers']) for r in mine)} | {sum(r['caller'] != 'found' for r in mine)} |")
    for key, title, _ in sorted(FAMILIES):
        out += ["", f"## {key}. {title}", "", "| ID | Dialog | Built in | Variants | Buttons | Inputs | Handler | Staff check |",
                "|---|---|---|--:|--:|--:|---|---|"]
        for r in (r for r in rows if r["phase"] == key):
            handler = r["handlers"][0]["function"] if r["handlers"] else "none found"
            out.append(f"| {r['id']} | `{r['dialog']}` | `{r['file']}:{r['line']}` {r['function']} | {r['variants']} | "
                       f"{len(r['buttons'])} | {len(r['inputs'])} | {handler} | {'yes' if r['staff_checks'] else '-'} |")
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    rows, only_tests = inventory(Path(sys.argv[1]))
    if "--write" in sys.argv:
        folder = ROOT / "docs/ui"
        folder.mkdir(exist_ok=True)
        data = {"revision": sys.argv[2], "summary": summary(rows, only_tests), "dialogs": rows}
        (folder / "WURETA_DIALOG_INVENTORY.json").write_text(json.dumps(data, indent=1) + "\n")
        (folder / "WURETA_DIALOG_INVENTORY.md").write_text(document(rows, only_tests, sys.argv[2]))
    print(json.dumps(summary(rows, only_tests), indent=1))
    print("only in tests:", ", ".join(only_tests)[:600])
