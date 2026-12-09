import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PATCH = ROOT / "patches" / "0011-mindy-vendor-service-isolation.patch"
IDENTITY_PATCH = ROOT / "patches" / "0003-mindy-identity-namespace.patch"
BRAND = ROOT / "overlay" / "comm" / "mail" / "branding" / "mindy"


class VendorServiceIsolationContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.patch = PATCH.read_text(encoding="utf-8")
        cls.added = "\n".join(
            line[1:]
            for line in cls.patch.splitlines()
            if line.startswith("+") and not line.startswith("+++")
        )

    def test_isolation_patch_follows_compose_and_has_one_source_default(self):
        series = [
            line.split("#", 1)[0].strip()
            for line in (ROOT / "patches" / "series").read_text().splitlines()
            if line.split("#", 1)[0].strip()
        ]
        isolation_index = series.index(PATCH.name)
        self.assertEqual("0010-mindy-compose-window.patch", series[isolation_index - 1])
        self.assertEqual(1, self.patch.count("+++ b/"))
        self.assertIn("+++ b/modules/libpref/init/all.js", self.patch)

    def test_proven_region_endpoint_is_inert(self):
        self.assertIn('pref("browser.region.network.url", "");', self.added)
        self.assertNotIn("location.services.mozilla.com", self.added)
        self.assertNotIn("MOZILLA_API_KEY", self.added)

    def test_user_networking_and_security_are_not_globally_disabled(self):
        forbidden = (
            "MOZ_DISABLE_NONLOCAL_CONNECTIONS",
            'pref("network.offline", true)',
            'pref("offline.autoDetect", false)',
            "geo.provider.network.url",
            "mailnews.auto_config_url",
            "oauth",
            "services.settings.server",
            "extensions.blocklist",
            "extensions.getAddons",
        )
        for value in forbidden:
            with self.subTest(value=value):
                self.assertNotIn(value, self.added)

    def test_updater_stays_disabled_without_a_service_url(self):
        identity = IDENTITY_PATCH.read_text(encoding="utf-8")
        self.assertIn('imply_option("--enable-updater", False)', identity)
        self.assertIn('-set_config("MOZ_APPUPDATE_HOST", "aus.thunderbird.net")', identity)
        self.assertNotIn("MOZ_APPUPDATE_HOST", self.added)

    def test_mindy_owned_resources_have_no_daily_updater_wording(self):
        text_resources = [
            path
            for path in BRAND.rglob("*")
            if path.is_file() and path.suffix in {".js", ".ini", ".properties", ".ftl", ".dtd", ".nsi"}
        ]
        combined = "\n".join(path.read_text(encoding="utf-8") for path in text_resources)
        self.assertNotIn("Thunderbird Daily Update", combined)
        self.assertNotIn("Thunderbird Daily is installing", combined)


if __name__ == "__main__":
    unittest.main()
