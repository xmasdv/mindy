import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
READER = ROOT / "patches" / "0009-mindy-message-reader.patch"
COMPOSE = ROOT / "patches" / "0010-mindy-compose-window.patch"
UPSTREAM = ROOT / "vendor" / "gecko" / "comm" / "mail"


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
    lines = []
    in_css = False
    for line in patch.splitlines():
        if line.startswith("diff --git "):
            in_css = line.endswith(".css")
        elif in_css and line.startswith("+") and not line.startswith("+++"):
            lines.append(line[1:])
    return "\n".join(lines)


class ReaderComposeContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.reader = READER.read_text(encoding="utf-8")
        cls.compose = COMPOSE.read_text(encoding="utf-8")

    def test_series_and_review_budgets(self):
        series = [
            line.split("#", 1)[0].strip()
            for line in (ROOT / "patches" / "series").read_text().splitlines()
            if line.split("#", 1)[0].strip()
        ]
        reader_index = series.index(READER.name)
        self.assertEqual(
            [READER.name, COMPOSE.name], series[reader_index:reader_index + 2]
        )
        contract_share = len(Path(__file__).read_text().splitlines()) // 2
        self.assertLessEqual(changed_lines(self.reader) + contract_share + 2, 400)
        self.assertLessEqual(changed_lines(self.compose) + contract_share + 2, 400)

    def test_reader_slice_isolated_and_state_preserving(self):
        self.assertEqual(
            [
                "comm/mail/base/content/aboutMessage.xhtml",
                "comm/mail/test/browser/message-header/browser.toml",
                "comm/mail/test/browser/message-header/browser_mindyMessageReader.js",
                "comm/mail/themes/shared/jar.inc.mn",
                "comm/mail/themes/shared/mail/mindyMessageReader.css",
            ],
            changed_files(self.reader),
        )
        for value in (
            'data-mindy-reader="true"', "#expandedsubjectBox", "cryptoBox",
            "mail-notification-top", "#attachmentList", "(forced-colors)", 'getAttribute("name")',
        ):
            self.assertIn(value, self.reader)

    def test_compose_slice_isolated_and_state_preserving(self):
        self.assertEqual(
            [
                "comm/mail/components/compose/content/messengercompose.xhtml",
                "comm/mail/test/browser/composition/browser.toml",
                "comm/mail/test/browser/composition/browser_mindyCompose.js",
                "comm/mail/themes/shared/jar.inc.mn",
                "comm/mail/themes/shared/mail/mindyCompose.css",
            ],
            changed_files(self.compose),
        )
        for value in (
            'data-mindy-compose="true"', "#button-send", ".address-pill",
            "button-encryption", "later_label", "#attachmentArea", "(forced-colors)", 'getAttribute("name")',
        ):
            self.assertIn(value, self.compose)

    def test_css_is_balanced_scoped_and_has_no_concept_controls(self):
        for patch, scope in (
            (self.reader, ':root[data-mindy-reader="true"]'),
            (self.compose, ':root[data-mindy-compose="true"]'),
        ):
            css = added_css(patch)
            self.assertEqual(css.count("{"), css.count("}"))
            self.assertIn(scope, css)
            self.assertNotIn("!important", css)
            self.assertNotRegex(patch, re.compile(r"Draft with Mindy|assistant|local.?AI|ollama", re.I))

    def test_inherited_compose_commands_remain(self):
        source = (UPSTREAM / "components/compose/content/messengercompose.xhtml").read_text()
        for value in (
            'id="msgIdentity"', 'id="recipientsContainer"', 'id="FormatToolbar"',
            'command="cmd_sendButton"', 'later_label="&sendLaterCmd.label;"',
            'id="compose-notification-bottom"', 'role="status"',
        ):
            self.assertIn(value, source)


if __name__ == "__main__":
    unittest.main()
