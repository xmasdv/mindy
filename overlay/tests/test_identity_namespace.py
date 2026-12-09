import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PATCH = ROOT / "patches" / "0003-mindy-identity-namespace.patch"
THUNDERBIRD_APP_ID = "{3550f703-e582-4d05-9a08-453d09bdfdc6}"


class IdentityNamespaceContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.patch = PATCH.read_text(encoding="utf-8")
        cls.added = "\n".join(
            line[1:]
            for line in cls.patch.splitlines()
            if line.startswith("+") and not line.startswith("+++")
        )

    def test_identity_patch_precedes_downstream_brand_and_windows_slices(self):
        series = [
            line.split("#", 1)[0].strip()
            for line in (ROOT / "patches" / "series").read_text().splitlines()
        ]
        self.assertEqual(
            [
                "0002-mindy-mail-shell.patch",
                PATCH.name,
                "0004-mindy-branding-package.patch",
                "0005-mindy-windows-app-identity.patch",
                "0006-mindy-windows-installer-identity.patch",
            ],
            [line for line in series if line][:5],
        )

    def test_patch_is_limited_to_native_identity_configuration(self):
        changed = [
            line.removeprefix("+++ b/")
            for line in self.patch.splitlines()
            if line.startswith("+++ b/")
        ]
        self.assertEqual(
            ["comm/mail/moz.configure"],
            changed,
        )

    def test_native_identity_values_are_namespaced(self):
        expected = (
            'imply_option("MOZ_APP_NAME", "mindy")',
            'imply_option("MOZ_APP_PROFILE", "Mindy")',
            'imply_option("MOZ_APP_BASENAME", "Mindy")',
            'imply_option("MOZ_APP_REMOTINGNAME", "mindy")',
            'imply_option("MOZ_APP_VENDOR", "Mindy Project")',
        )
        for value in expected:
            with self.subTest(value=value):
                self.assertIn(value, self.added)

    def test_dev_channel_is_local_and_updater_fails_safe(self):
        self.assertIn(
            'imply_option("--enable-update-channel", "mindy-dev")', self.added
        )
        self.assertIn('imply_option("--enable-updater", False)', self.added)
        self.assertNotIn("http://", self.added)
        self.assertNotIn("https://", self.added)
        self.assertIn('-set_config("MOZ_APPUPDATE_HOST", "aus.thunderbird.net")', self.patch)

    def test_thunderbird_guid_is_the_only_documented_compatibility_exception(self):
        app_id_setting = f'imply_option("MOZ_APP_ID", "{THUNDERBIRD_APP_ID}")'
        self.assertEqual(1, self.patch.count(app_id_setting))
        self.assertIn("Thunderbird add-ons target this application ID", self.added)
        self.assertNotIn("Mindy add-ons target", self.added)


if __name__ == "__main__":
    unittest.main()
