"""Measures the legacy source for docs/migration/WURETA_FEATURE_MATRIX.md.

Usage: wureta_inventory.py LEGACY_SRC            prints the table
       wureta_inventory.py LEGACY_SRC --write    replaces it in the document

Files, lines, tests and use are counted. Decision, target and dependencies are judgements,
kept in FEATURES below. A module counts as used if another file names one of its public
functions, which says nothing about whether the feature works.
"""
from collections import Counter
from pathlib import Path
import re
import sys

DOCUMENT = Path(__file__).resolve().parent.parent / "docs/migration/WURETA_FEATURE_MATRIX.md"
BEGIN, END = "<!-- table: begin -->\n", "<!-- table: end -->\n"
# ID, name, path patterns, decision, Kelp today, needs, target
FEATURES = [
    ("W01", "Transport, framing, relay", r"net/|proxy|relay", "REPLACE", "`native/enet_host.c`, `protocol`", "", "Done"),
    ("W02", "Login, guest, rename, passwords", r"game/login|growid_rename|db/password|systems/guest|core/", "REPLACE", "Login and sessions. No guests, no rename", "", "0.9.7"),
    ("W03", "Account storage", r"db/", "REPLACE", "`listener::ledger`, `accounts`", "", "Done"),
    ("W04", "Item definitions and catalog files", r"^items/|data/catalog|mined_catalog|data/hash|items/item_info", "REWRITE", "Blocks, seeds and clothes from the item file, behind `KELP_QA_BLOCKS`", "Catalog release from Nemo", "0.9.4"),
    ("W05", "World state, snapshots, loops", r"^world/world|^server\.rs|loops_extra|random_range|world/(mod|official|silkworm)", "ALREADY_PRESENT", "`worlds`, `listener::arrivals`", "", "Done"),
    ("W06", "World generation", r"game_generator|carnival_gen", "ALREADY_PRESENT", "`worlds::generation`", "", "Done"),
    ("W07", "Break and place", r"blocks/(edit_tile|break_special|blocks|mod)|player/lava", "REWRITE", "573 blocks, punches and healing from the item file, behind `KELP_QA_BLOCKS`", "W04", "0.9.4"),
    ("W08", "Seeds, trees, yields", r"tile_yield|seed_diary", "REWRITE", "Seeds of 573 blocks, growth, mixing and harvest, behind `KELP_QA_BLOCKS`", "W04, W07", "0.9.4"),
    ("W09", "Drop and pickup", r"dropedit|leftovers", "REWRITE", "`entities`, not connected", "W04", "0.9.4"),
    ("W10", "Doors, signs, portals", r"block_doors_ports|block_small", "ADAPT", "EXIT door only", "W04, W07", "0.9.3"),
    ("W11", "Locks, access, VIP", r"blocks/(locks|vip)", "ADAPT", "Rights for a whole world", "W04. Areas inside a world", "0.9.5"),
    ("W12", "Vending", r"block_vending", "REWRITE", "Vending machines for gems, `/shops`, behind `KELP_QA_MARKET`. Storage boxes, behind `KELP_QA_BLOCKS`", "W04, W11", "0.9.5"),
    ("W13", "Machines and recipes", r"block_machines|block_recipes|lua_recipes|world_machines|chemsynth", "DEFER", "Ovens with 16 dishes, behind `KELP_QA_BLOCKS`", "W04, W07", "After 1.0"),
    ("W14", "Trades", r"economy/trade", "ALREADY_PRESENT", "The client's own window, behind `KELP_QA_MARKET`. No world keys, no price check", "", "0.9.5"),
    ("W15", "Auctions and marketplace", r"auction|dlg_marketplace", "ALREADY_PRESENT", "`/auction`, `/offer`, behind a flag", "", "0.9.5"),
    ("W16", "Locks as currency, bank, gems", r"lock_bank|econ_bank|gem_gift|econ_state|dlg_login_exchange", "REWRITE", "Test credits", "W04. Decision about currencies", "0.9.5"),
    ("W17", "Store and daily deals", r"econ_shop|econ_daily|featured_shop|official_store|shop_actions|news_shop|gacha|game/shop", "ADAPT", "Kelp Supply", "W04", "0.9.5"),
    ("W18", "Real payments, supporter", r"qris|supporter|donation", "DEFER", "None", "Legal and owner decision", "After 1.0"),
    ("W19", "Casino and number games", r"econ_csn|econ_games", "REMOVE_WITH_OWNER_APPROVAL", "None", "Owner decision", "Not planned"),
    ("W20", "Clothing, wardrobe, equipment", r"clothing|wardrobe|setconsum|ultimate", "REWRITE", "491 clothes to buy and wear. No effects, skins or colors", "W04. Authorized looks", "0.9.4"),
    ("W21", "Consumables, effects", r"consum|playmod", "DEFER", "Meals with four effects, behind `KELP_QA_BLOCKS`", "W04, W09", "After 1.0"),
    ("W22", "Chat, friends, messages, blocking", r"player/social|dlg_social|admin/broadcast", "ALREADY_PRESENT", "`KELP_QA_SOCIAL`", "", "0.9.6"),
    ("W23", "Guilds", r"guild", "DEFER", "`social` groups, not connected", "W22", "After 1.0"),
    ("W24", "Mail, mentoring, marriage", r"mailbox|mentorship|player/pair|birth_cert", "DEFER", "`social` mail, not connected", "W22", "After 1.0"),
    ("W25", "Profile, presence, self wrench", r"player/(self|wrench|presence|player_cmds)|blocks/wrench|game/player|game/playerinfo", "ADAPT", "Name and wrench on tiles", "", "0.9.6"),
    ("W26", "Moderation", r"admin/(punish|admin_mod|roles)", "ALREADY_PRESENT", "Bans, sanctions, reports", "", "0.9.6"),
    ("W27", "Staff commands, console, panel", r"admin/|panel_control|console", "REWRITE", "`/fill`, `/void-auction`", "Each command reviewed alone", "0.9.6"),
    ("W28", "Anticheat, flood limits", r"anticheat|shield|login_monitor|udp_guard", "REPLACE", "Limits in `motion`, `listener::door`", "Comfort", "0.9.7"),
    ("W29", "Dialog layout, themes, sidebar", r"game/dialog|dialog_theme|sidebar|dialog_layout|official_ui|dialogs/(mod|dlg_[123])|game/base_server|util/text|data/text", "REPLACE", "`dialogs`", "", "Done"),
    ("W30", "World menu and notices", r"world_menu|world_notices|dlg_blast|dlg_world_swap", "ADAPT", "Menu with four lists", "", "0.9.6"),
    ("W31", "Quests, achievements, goals", r"quest|achievement|epic_goals|biweekly", "DEFER", "`gameplay`, not connected", "W04, W09", "After 1.0"),
    ("W32", "Events, seasons, rankings", r"activity_(events|festival|valentine|halloween|monthly|rankings|valhowla|wolf|boss|balloon)|systems/events|growpass|winter|dlg_wizard", "DEFER", "`events` schedule", "W31", "After 1.0"),
    ("W33", "Carnival, minigames, mines, Startopia", r"activity_(carnival|minigames|mines|startopia|geiger)|steam|crime_battle|pvp_card", "DEFER", "None", "W31", "After 1.0"),
    ("W34", "Fishing", r"activity_fish", "DEFER", "None", "W04, W09", "After 1.0"),
    ("W35", "Surgery, hospital", r"surgery|hospital", "DEFER", "None", "W04", "After 1.0"),
    ("W36", "Pets and pet battles", r"petbattle|systems/ai|dlg_pet", "DEFER", "None", "W04", "After 1.0"),
    ("W37", "Dungeons", r"dungeon", "DEFER", "Generated rooms only", "W21", "After 1.0"),
    ("W38", "NPCs, salesman", r"salesman|npc|buyingmachine", "DEFER", "`entities`, not connected", "W17", "After 1.0"),
    ("W39", "Lua scripts and hosts", r"lua|scripting", "DEFER", "None", "Sandbox and limits", "After 1.0"),
    ("W40", "Gadgets, voice", r"gadgets|voice", "DEFER", "None", "", "After 1.0"),
    ("W41", "Client updates, content delivery", r"client_update|growmoji|gtcache", "REPLACE", "Nemo", "", "Nemo"),
    ("W42", "Configuration, logs, diagnostics", r"^config|^main|^lib|util/|^bin/|^game/mod|core/util|crash|firewall|^data/|^capture", "REPLACE", "`base`, Comfort", "", "Done"),
]


def measure(root):
    files = {}
    for path in sorted(root.rglob("*.rs")):
        text = path.read_text(errors="replace")
        names = set(re.findall(r"pub(?:\([a-z :]+\))? (?:async )?fn (\w{4,})", text))
        files[path.relative_to(root).as_posix()] = (
            text.count("\n"), len(re.findall(r"#\[(?:tokio::)?test\]", text)), names, text)
    words = Counter()
    for _, _, _, text in files.values():
        words.update(set(re.findall(r"\w{4,}", text)))
    owner = {}
    for name in files:
        hits = [f[0] for f in FEATURES if re.search(f[2], name)]
        owner[name] = hits[0] if hits else None
    return files, words, owner


def table(root):
    files, words, owner = measure(root)
    rows = ["| ID | Feature | Files | Lines | Tests | Used | Decision | In Kelp today | Needs | Target |",
            "|---|---|--:|--:|--:|--:|---|---|---|---|"]
    for key, name, _, decision, kelp, needs, target in FEATURES:
        mine = [files[f] for f in files if owner[f] == key]
        used = sum(any(words[n] > 1 for n in names) for _, _, names, _ in mine)
        rows.append(f"| {key} | {name} | {len(mine)} | {sum(m[0] for m in mine):,} | "
                    f"{sum(m[1] for m in mine)} | {used} | {decision} | {kelp} | {needs or '-'} | {target} |")
    count = Counter(f[3] for f in FEATURES)
    missing = [f for f in files if owner[f] is None]
    total = sum(f[0] for f in files.values())
    rows += ["", f"{len(FEATURES)} features, {len(files)} files, {total:,} lines. "
             + ", ".join(f"{k} {v}" for k, v in sorted(count.items())) + ".",
             f"Files without a feature: {len(missing)}"
             + (" (" + ", ".join(f"`{m}`" for m in missing) + ")" if missing else "") + "."]
    return "\n".join(rows) + "\n"


if __name__ == "__main__":
    made = table(Path(sys.argv[1]))
    if sys.argv[2:] == ["--write"]:
        text = DOCUMENT.read_text()
        before, rest = text.split(BEGIN)
        DOCUMENT.write_text(before + BEGIN + made + END + rest.split(END)[1])
    else:
        print(made)
