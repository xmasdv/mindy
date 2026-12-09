import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PATCH = ROOT / "patches" / "0006-mindy-windows-installer-identity.patch"
INSTALLER_WIRING_CHANGES = 8  # One series line plus all shared Windows verifier wiring.


class WindowsInstallerIdentityContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.patch = PATCH.read_text(encoding="utf-8")
        lines = cls.patch.splitlines()
        cls.added = "\n".join(line[1:] for line in lines if line.startswith("+") and not line.startswith("+++"))
        cls.removed = "\n".join(line[1:] for line in lines if line.startswith("-") and not line.startswith("---"))

    def assertContains(self, text, *values):
        for value in values:
            with self.subTest(value=value):
                self.assertIn(value, text)

    def assertOmits(self, text, *values):
        for value in values:
            with self.subTest(value=value):
                self.assertNotIn(value, text)

    def test_slice_is_limited_to_nsis_system_integration(self):
        changed = [line.removeprefix("+++ b/") for line in self.patch.splitlines() if line.startswith("+++ b/")]
        self.assertEqual([
            "comm/mail/installer/windows/nsis/defines.nsi.in",
            "comm/mail/installer/windows/nsis/installer.nsi",
            "comm/mail/installer/windows/nsis/shared.nsh",
            "comm/mail/installer/windows/nsis/uninstaller.nsi",
        ], changed)

    def test_installer_names_install_and_registry_surfaces_for_mindy(self):
        self.assertContains(self.added,
            '!define AppName               "Mindy"', '!define WindowClass           "MindyMessageWindow"',
            '!define AppRegNameMail        "Mindy"', '!define AppRegNameNews        "Mindy (News)"',
            '!define AppRegNameCalendar    "Mindy (Calendar)"', '!define ClientsRegName        "Mindy"',
            '!define BrandProductName      "Mindy"')
        branding = (ROOT / "overlay/comm/mail/branding/mindy/branding.nsi").read_text()
        self.assertContains(branding, '!define BrandFullNameInternal "Mindy"', '!define BrandFullName         "Mindy"')
        self.assertIn('!define InstDirName           "${BrandFullName}"', self.patch)

    def test_file_and_url_progids_are_mindy_owned(self):
        self.assertContains(self.added, "MindyEML", "MindyICS", "Mindy.Url.mailto", "Mindy.Url.mid",
                            "Mindy.Url.news", "Mindy.Url.webcal")
        self.assertOmits(self.added, "ThunderbirdEML", "ThunderbirdICS", "Thunderbird.Url")

    def test_toast_identity_derives_from_the_mindy_app_name(self):
        self.assertIn('!define ToastAumidPrefix      "@MOZ_TOAST_APP_NAME@Toast-"', self.patch)
        self.assertIn('imply_option("MOZ_APP_NAME", "mindy")', (ROOT / "patches/0003-mindy-identity-namespace.patch").read_text())
        moz_build = ROOT / "vendor/gecko/comm/mail/installer/windows/moz.build"
        self.assertIn('CONFIG["MOZ_APP_NAME"].title()', moz_build.read_text())

    def test_signing_publisher_and_external_url_claims_are_removed(self):
        inherited = ("CERTIFICATE_NAME", "CERTIFICATE_ISSUER", '"Publisher" "Mozilla"',
                     '"URLInfoAbout"', '"URLUpdateInfo"', "live.thunderbird.net")
        self.assertContains(self.removed, *inherited)
        self.assertOmits(self.added, *inherited, "http://", "https://")

    def test_uninstall_cleanup_targets_only_mindy_handler_state(self):
        self.assertContains(self.added, '${un.RegCleanAppHandler} "Mindy.Url.mailto"',
                            '${un.RegCleanAppHandler} "MindyEML"')
        self.assertContains(self.removed, 'DeleteRegKey HKLM "$0\\Mozilla Thunderbird.Url.mailto"',
            'DeleteRegValue HKLM "Software\\RegisteredApplications" "Mozilla Thunderbird"')
        self.assertNotIn("Thunderbird", self.added)

    def test_default_handler_behavior_and_application_guid_are_unchanged(self):
        self.assertOmits(self.patch, "AppAssocReg::SetAppAsDefaultAll", "3550f703-e582-4d05-9a08-453d09bdfdc6",
                         "AppxManifest", "MozillaMapi", "MozillaMAPI")
        self.assertNotIn("SetAsDefaultApp", self.added)
        self.assertNotIn("msix", self.patch.lower())

    def test_mozilla_mapi_is_an_unchanged_com_compatibility_boundary(self):
        mail = ROOT / "vendor/gecko/comm"
        shared = (mail / "mail/installer/windows/nsis/shared.nsh").read_text()
        implementation = (mail / "mailnews/mapi/mapihook/src/msgMapiSupport.cpp").read_text()
        self.assertIn('L"MozillaMapi"', implementation)
        self.assertIn('"MozillaMapi.1"', shared)
        self.assertNotIn("Mozilla", self.added)

    def test_complete_slice_stays_within_review_budget(self):
        patch_changes = sum(line.startswith(("+", "-")) and not line.startswith(("+++", "---"))
                            for line in self.patch.splitlines())
        test_lines = len(Path(__file__).read_text().splitlines())
        self.assertLessEqual(patch_changes + test_lines + INSTALLER_WIRING_CHANGES, 400)


if __name__ == "__main__":
    unittest.main()
