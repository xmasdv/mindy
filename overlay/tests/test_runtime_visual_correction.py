import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
FIRST_RUN = ROOT / "patches" / "0012-mindy-first-run-and-about.patch"
WORKSPACE = ROOT / "patches" / "0013-mindy-empty-workspace.patch"


def changed_lines(patch):
    return sum(
        line.startswith(("+", "-")) and not line.startswith(("+++", "---"))
        for line in patch.splitlines()
    )


class RuntimeVisualCorrectionContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.first_run = FIRST_RUN.read_text(encoding="utf-8")
        cls.workspace = WORKSPACE.read_text(encoding="utf-8")

    def test_series_registers_two_bounded_runtime_slices(self):
        series = [
            line.split("#", 1)[0].strip()
            for line in (ROOT / "patches" / "series").read_text().splitlines()
            if line.split("#", 1)[0].strip()
        ]
        self.assertEqual(
            [FIRST_RUN.name, WORKSPACE.name], series[-2:]
        )
        self.assertLessEqual(changed_lines(self.first_run), 400)
        self.assertLessEqual(changed_lines(self.workspace), 400)

    def test_first_run_owns_brand_privacy_and_about_corrections(self):
        for contract in (
            'data-mindy-first-run="true"',
            "mindyFirstRun.css",
            "chrome://branding/content/about-logo.svg",
            'data-mindy-about="true"',
            'pref("datareporting.policy.dataSubmissionEnabled", false)',
            'pref("breakpad.reportURL", "")',
            "about:license",
            "about:rights",
        ):
            self.assertIn(contract, self.first_run)
        self.assertNotIn("octopus-setup.svg\n+", self.first_run)
        self.assertNotIn("eclipse-logo.webp\n+", self.first_run)
        self.assertNotRegex(
            "\n".join(
                line[1:]
                for line in self.first_run.splitlines()
                if line.startswith("+") and not line.startswith("+++")
            ),
            re.compile(r"mozilla\.org/privacy|thunderbird\.net/donate", re.I),
        )

    def test_account_free_workspace_uses_real_commands_without_fake_data(self):
        for contract in (
            "MailServices.accounts.accounts.length",
            "msgAccountCentral.xhtml",
            'data-mindy-account-central="true"',
            'getElementById("setupEmail")',
            "mindy-account-central-intro",
            "#spacesToolbar::before",
        ):
            self.assertIn(contract, self.workspace)
        self.assertNotRegex(
            self.workspace,
            re.compile(r"sample message|dummy account|Draft with Mindy|local.?AI", re.I),
        )


if __name__ == "__main__":
    unittest.main()
