"""Links between documents, and the version they show. Uses no network."""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FENCE = re.compile(r"^```.*?^```", re.S | re.M)
LINK = re.compile(r"\]\(([^)\s]+)\)")


def slug(heading):
    """The anchor GitHub gives a heading."""
    text = re.sub(r"\[([^]]*)\]\([^)]*\)", r"\1", heading).strip().lower()
    return re.sub(r"[^\w\- ]", "", text).replace(" ", "-")


def anchors(text):
    seen, found = {}, set()
    for heading in re.findall(r"^#+ (.*)$", FENCE.sub("", text), re.M):
        name = slug(heading)
        count = seen.get(name, 0)
        seen[name] = count + 1
        found.add(f"{name}-{count}" if count else name)
    return found


def broken(root, files):
    root = root.resolve()
    for file in files:
        text = (root / file).read_text()
        for link in LINK.findall(FENCE.sub("", text)):
            if re.match(r"[a-z]+:", link):
                continue
            path, _, anchor = link.partition("#")
            target = ((root / file).parent / path).resolve() if path else root / file
            if not target.is_relative_to(root) or not target.exists():
                yield f"{file}: {link} does not exist"
            elif anchor and target.suffix == ".md" and anchor not in anchors(target.read_text()):
                yield f"{file}: {link} has no such heading"


def versions(root):
    version = re.search(r'^version = "(.+)"', (root / "Cargo.toml").read_text(), re.M)[1]
    badge = "version-" + version.replace("-", "--") + "-"
    for file, text in [
        ("README.md", badge),
        ("README.md", f"`{version}`"),
        ("ROADMAP.md", f"Current version: **{version}**"),
        ("CHANGELOG.md", f"\n## {version}"),
    ]:
        if text not in (root / file).read_text():
            yield f"{file}: does not contain {text.strip()!r}, the version is {version}"


if __name__ == "__main__":
    names = subprocess.check_output(["git", "ls-files", "*.md"], cwd=ROOT, text=True).split()
    problems = [*broken(ROOT, names), *versions(ROOT)]
    print("\n".join(problems) or f"{len(names)} documents are consistent")
    sys.exit(bool(problems))
