import hashlib
import json
import struct
import subprocess
import sys
import unittest
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
BRAND = ROOT / "overlay" / "comm" / "mail" / "branding" / "mindy"
PATCH = ROOT / "patches" / "0004-mindy-branding-package.patch"
GENERATOR = ROOT / "assets" / "brand-production" / "generate_brand_assets.py"


def open_png(path):
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"not PNG: {path}")
    width, height, depth, color_type = struct.unpack(">IIBB", data[16:26])
    offset, compressed = 8, b""
    while offset < len(data):
        length = struct.unpack(">I", data[offset:offset + 4])[0]
        name = data[offset + 4:offset + 8]
        payload = data[offset + 8:offset + 8 + length]
        if name == b"IDAT":
            compressed += payload
        offset += length + 12
    rows = zlib.decompress(compressed)
    stride = width * 4 + 1
    if len(rows) != stride * height or any(rows[row * stride] for row in range(height)):
        raise ValueError(f"unsupported PNG encoding: {path}")
    pixels = b"".join(rows[row * stride + 1:(row + 1) * stride] for row in range(height))
    return width, height, depth, color_type, pixels


class BrandingPackageContractTests(unittest.TestCase):
    def test_branding_patch_precedes_windows_identity_and_only_selects_the_package(self):
        series = [
            line.split("#", 1)[0].strip()
            for line in (ROOT / "patches" / "series").read_text().splitlines()
            if line.split("#", 1)[0].strip()
        ]
        branding_index = series.index(PATCH.name)
        self.assertEqual(
            [
                PATCH.name,
                "0005-mindy-windows-app-identity.patch",
                "0006-mindy-windows-installer-identity.patch",
            ],
            series[branding_index:branding_index + 3],
        )
        patch = PATCH.read_text(encoding="utf-8")
        self.assertEqual(1, patch.count("+++ b/"))
        self.assertIn("+++ b/comm/mail/confvars.sh", patch)
        self.assertIn("MOZ_BRANDING_DIRECTORY=comm/mail/branding/mindy", patch)

    def test_windows_package_is_complete(self):
        required = {
            "moz.build", "jar.mn", "configure.sh", "branding.nsi",
            "thunderbird.VisualElementsManifest.xml", "VisualElements_70.png",
            "VisualElements_150.png", "messengerWindow.ico", "newmail.ico",
            "writeMessage.ico", "addressbook.ico", "wizHeader.bmp",
            "wizHeaderRTL.bmp", "wizWatermark.bmp", "pref/thunderbird-branding.js",
            "content/about-logo.svg", "content/about-wordmark.svg",
            "content/about-logo.png", "content/about-logo@2x.png", "content/about.png",
            "content/aboutDialog.css", "content/inAppNotificationData.json",
            "content/logo-gradient.svg", "locales/moz.build", "locales/jar.mn",
            "locales/en-US/brand.ftl", "locales/en-US/brand.dtd",
            "locales/en-US/brand.properties",
        }
        required.update(f"default{size}.png" for size in (16, 22, 24, 32, 48, 64, 128, 256))
        missing = sorted(name for name in required if not (BRAND / name).is_file())
        self.assertEqual([], missing)

    def test_brand_values_are_mindy_owned_and_have_no_external_runtime_urls(self):
        values = [
            BRAND / "configure.sh", BRAND / "branding.nsi",
            BRAND / "pref" / "thunderbird-branding.js",
            *sorted((BRAND / "locales" / "en-US").iterdir()),
        ]
        combined = "\n".join(path.read_text(encoding="utf-8") for path in values)
        visible = combined.replace("http://mozilla.org/MPL/2.0/", "")
        self.assertIn("Mindy Project", visible)
        self.assertIn("Mindy", visible)
        self.assertNotIn("Thunderbird", visible)
        self.assertNotIn("Daily", visible)
        self.assertNotIn("http://", visible)
        self.assertNotIn("https://", visible)
        self.assertEqual([], json.loads((BRAND / "content" / "inAppNotificationData.json").read_text()))

    def test_vector_assets_parse_and_do_not_depend_on_fonts(self):
        vectors = [
            ROOT / "assets" / "brand-production" / "mindy-mark.svg",
            ROOT / "assets" / "brand-production" / "mindy-wordmark.svg",
            *BRAND.glob("content/*.svg"),
        ]
        for path in vectors:
            with self.subTest(path=path.name):
                root = ET.parse(path).getroot()
                self.assertTrue(root.tag.endswith("svg"))
                self.assertNotIn("<text", path.read_text(encoding="utf-8").lower())
        ET.parse(BRAND / "thunderbird.VisualElementsManifest.xml")

    def test_pngs_open_with_expected_rgba_dimensions_and_small_mark_is_legible(self):
        expected = {f"default{size}.png": (size, size) for size in (16, 22, 24, 32, 48, 64, 128, 256)}
        expected.update({
            "VisualElements_70.png": (126, 126),
            "VisualElements_150.png": (270, 270),
            "content/about-logo.png": (192, 192),
            "content/about-logo@2x.png": (384, 384),
            "content/about.png": (300, 236),
        })
        for relative, dimensions in expected.items():
            with self.subTest(relative=relative):
                width, height, depth, color_type, pixels = open_png(BRAND / relative)
                self.assertEqual(dimensions, (width, height))
                self.assertEqual((8, 6), (depth, color_type))
                self.assertIn(0, pixels[3::4])
                self.assertTrue(any(alpha for alpha in pixels[3::4]))
        _, _, _, _, small = open_png(BRAND / "default16.png")
        opaque_rgb = {tuple(small[index:index + 3]) for index in range(0, len(small), 4) if small[index + 3] > 96}
        self.assertGreater(len(opaque_rgb), 3)

    def test_ico_and_bitmap_containers_open_with_expected_frames(self):
        for name in ("messengerWindow.ico", "newmail.ico", "writeMessage.ico", "addressbook.ico"):
            data = (BRAND / name).read_bytes()
            reserved, kind, count = struct.unpack_from("<HHH", data)
            self.assertEqual((0, 1, 7), (reserved, kind, count))
            dimensions = []
            for index in range(count):
                width, height, _, _, planes, bpp, size, offset = struct.unpack_from("<BBBBHHII", data, 6 + 16 * index)
                dimensions.append(width or 256)
                self.assertEqual((planes, bpp), (1, 32))
                self.assertEqual(b"\x89PNG\r\n\x1a\n", data[offset:offset + 8])
                self.assertLessEqual(offset + size, len(data))
            self.assertEqual([16, 24, 32, 48, 64, 128, 256], dimensions)
        for name, dimensions in (("wizHeader.bmp", (150, 57)), ("wizHeaderRTL.bmp", (150, 57)), ("wizWatermark.bmp", (164, 314))):
            data = (BRAND / name).read_bytes()
            self.assertEqual(b"BM", data[:2])
            self.assertEqual(dimensions, struct.unpack_from("<ii", data, 18))
            self.assertEqual(32, struct.unpack_from("<H", data, 28)[0])

    def test_generated_assets_match_the_master_generator_and_hash_manifest(self):
        result = subprocess.run([sys.executable, str(GENERATOR), "--check"], cwd=ROOT, text=True, capture_output=True)
        self.assertEqual(0, result.returncode, result.stdout + result.stderr)
        manifest = json.loads((GENERATOR.parent / "generated-assets.json").read_text())
        for relative, expected_hash in manifest.items():
            self.assertEqual(expected_hash, hashlib.sha256((ROOT / relative).read_bytes()).hexdigest())


if __name__ == "__main__":
    unittest.main()
