import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PATCH = ROOT / "patches" / "0005-mindy-windows-app-identity.patch"


class WindowsAppIdentityContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.patch = PATCH.read_text(encoding="utf-8")
        cls.added = "\n".join(
            line[1:]
            for line in cls.patch.splitlines()
            if line.startswith("+") and not line.startswith("+++")
        )

    def test_slice_is_ordered_and_limited_to_app_resources(self):
        series = [
            line.split("#", 1)[0].strip()
            for line in (ROOT / "patches" / "series").read_text().splitlines()
            if line.split("#", 1)[0].strip()
        ]
        app_index = series.index(PATCH.name)
        self.assertEqual(
            "0006-mindy-windows-installer-identity.patch", series[app_index + 1]
        )
        changed = [
            line.removeprefix("+++ b/")
            for line in self.patch.splitlines()
            if line.startswith("+++ b/")
        ]
        self.assertEqual(
            [
                "comm/mail/app/module.ver",
                "comm/mail/app/thunderbird.exe.manifest",
            ],
            changed,
        )

    def test_pe_metadata_is_mindy_owned_without_legal_publisher_claims(self):
        expected = (
            "WIN32_MODULE_COMPANYNAME=Mindy Project",
            "WIN32_MODULE_TRADEMARKS=",
            "WIN32_MODULE_COMMENT=Mindy Mail and Calendar Client",
            "WIN32_MODULE_COPYRIGHT=Mindy contributors, licensed under the Mozilla Public License 2.0.",
        )
        for value in expected:
            with self.subTest(value=value):
                self.assertIn(value, self.added)
        self.assertNotIn("Corporation", self.added)
        self.assertNotIn("Publisher", self.added)
        self.assertNotIn("Trademark of", self.added)

    def test_manifest_runtime_identity_is_mindy_owned(self):
        self.assertIn('name="Mindy.Application"', self.added)
        self.assertIn("<description>Mindy</description>", self.added)
        self.assertNotIn("Mozilla.Thunderbird", self.added)
        self.assertNotIn("Mozilla Thunderbird", self.added)

    def test_internal_manifest_filename_is_retained_only_for_build_wiring(self):
        app = ROOT / "vendor" / "gecko" / "comm" / "mail" / "app"
        self.assertIn('1 24 "thunderbird.exe.manifest"', (app / "splash.rc").read_text())
        self.assertIn('RCINCLUDE = "splash.rc"', (app / "moz.build").read_text())
        self.assertNotIn("splash.rc", self.patch)
        self.assertNotIn("thunderbird.exe.manifest =>", self.patch)

    def test_slice_does_not_assign_an_application_guid(self):
        self.assertNotIn("3550f703-e582-4d05-9a08-453d09bdfdc6", self.patch)
        self.assertNotRegex(self.added, r"\{[0-9A-Fa-f-]{36}\}")

    def test_slice_stays_within_review_budget(self):
        changed = sum(
            line.startswith(("+", "-")) and not line.startswith(("+++", "---"))
            for line in self.patch.splitlines()
        )
        self.assertLessEqual(changed, 400)


if __name__ == "__main__":
    unittest.main()
