import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
FRAME = ROOT / "patches" / "0007-mindy-workspace-frame.patch"
MAIL = ROOT / "patches" / "0008-mindy-mail-workspace.patch"


def changed_lines(patch):
    return sum(
        line.startswith(("+", "-")) and not line.startswith(("+++", "---"))
        for line in patch.splitlines()
    )


def changed_files(patch):
    return [
        line.removeprefix("+++ b/")
        for line in patch.splitlines()
        if line.startswith("+++ b/")
    ]


def added_css(patch):
    css = []
    in_css = False
    for line in patch.splitlines():
        if line.startswith("diff --git "):
            in_css = line.endswith(".css")
        elif in_css and line.startswith("+") and not line.startswith("+++"):
            css.append(line[1:])
    return "\n".join(css)


class WorkspaceShellContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.frame = FRAME.read_text(encoding="utf-8")
        cls.mail = MAIL.read_text(encoding="utf-8")

    def test_series_registers_bounded_slices_after_identity_work(self):
        series = [
            line.split("#", 1)[0].strip()
            for line in (ROOT / "patches" / "series").read_text().splitlines()
            if line.split("#", 1)[0].strip()
        ]
        frame_index = series.index(FRAME.name)
        self.assertEqual([FRAME.name, MAIL.name], series[frame_index:frame_index + 2])
        self.assertLessEqual(changed_lines(self.frame), 400)
        self.assertLessEqual(changed_lines(self.mail), 400)

    def test_frame_slice_owns_only_outer_shell_seams(self):
        self.assertEqual(
            [
                "comm/mail/base/content/messenger.xhtml",
                "comm/mail/components/unifiedtoolbar/test/browser/browser.toml",
                "comm/mail/components/unifiedtoolbar/test/browser/browser_mindyWorkspaceFrame.js",
                "comm/mail/themes/shared/jar.inc.mn",
                "comm/mail/themes/shared/mail/mindyWorkspace.css",
            ],
            changed_files(self.frame),
        )
        for contract in (
            'data-mindy-workspace="true"',
            "--mindy-rail-width: 72px",
            '#unifiedToolbarContent > li[item-id="search-bar"]',
            ":not([hidden])",
            "global-search-bar",
            "Mindy styling does not defeat toolbar customization",
            "@media (forced-colors)",
        ):
            self.assertIn(contract, self.frame)

    def test_mail_slice_covers_both_list_modes_and_adaptation(self):
        self.assertEqual(
            [
                "comm/mail/base/content/about3Pane.xhtml",
                "comm/mail/test/browser/folder-display/browser.toml",
                "comm/mail/test/browser/folder-display/browser_mindyMailWorkspace.js",
                "comm/mail/themes/shared/jar.inc.mn",
                "comm/mail/themes/shared/mail/mindyMailWorkspace.css",
            ],
            changed_files(self.mail),
        )
        for contract in (
            '#threadTree[rows="thread-card"]',
            ".table-layout",
            '[data-properties~="unread"]',
            ".selected",
            ":focus-visible",
            "@media (max-width: 700px)",
            "@media (forced-colors)",
        ):
            self.assertIn(contract, self.mail)

    def test_added_css_is_scoped_and_does_not_hide_inherited_ui(self):
        added = "\n".join(added_css(patch) for patch in (self.frame, self.mail))
        self.assertNotRegex(added, r"(?m)^\s*(?:\*|html|body)\s*\{")
        self.assertNotIn("display: none", added)
        self.assertNotIn("!important", added)
        self.assertNotRegex(added, re.compile(r"Draft with Mindy|assistant|local.?AI", re.I))


if __name__ == "__main__":
    unittest.main()
