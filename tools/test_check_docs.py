import tempfile
import unittest
from pathlib import Path

from check_docs import anchors, broken, versions


class CheckDocs(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.root = Path(self.dir.name)

    def test_anchors_follow_github(self):
        text = "# One `two`, three\n## Same\n## Same\n```sh\n# comment\n```\n"
        self.assertEqual(anchors(text), {"one-two-three", "same", "same-1"})

    def test_broken_links_are_found(self):
        (self.root / "a.md").write_text(
            "# Top\n[ok](b.md#here) [ok](#top) [web](https://example.com)\n"
            "[no](c.md) [no](b.md#gone) [no](../outside.md)\n"
        )
        (self.root / "b.md").write_text("# Here\n")
        self.assertEqual(len(list(broken(self.root, ["a.md", "b.md"]))), 3)

    def test_every_place_must_show_the_version(self):
        (self.root / "Cargo.toml").write_text('version = "1.2.0-dev"\n')
        (self.root / "README.md").write_text("version-1.2.0--dev-blue `1.2.0-dev`")
        (self.root / "ROADMAP.md").write_text("Current version: **1.2.0-dev**")
        (self.root / "CHANGELOG.md").write_text("# Changelog\n\n## 1.2.0-dev (unreleased)")
        self.assertEqual(list(versions(self.root)), [])
        (self.root / "ROADMAP.md").write_text("Current version: **1.1.0**")
        self.assertEqual(len(list(versions(self.root))), 1)


if __name__ == "__main__":
    unittest.main()
