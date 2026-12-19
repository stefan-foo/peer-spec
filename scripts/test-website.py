"""Exercise the actual static publication with a disposable DNS name."""

from html.parser import HTMLParser
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from urllib.parse import urljoin, urlsplit
import xml.etree.ElementTree as ET


BUILD = Path(__file__).with_name("build-website.py")
HOST = "docs.example.org"
ROOT = f"https://{HOST}/"
DEMOS = {"homepage-prototype.html", "return-status.html"}


def webp_size(path):
    """Read the canvas size of extended, lossless or lossy WebP previews."""
    with path.open("rb") as image:
        header = image.read(30)
    if header[:4] != b"RIFF" or header[8:12] != b"WEBP":
        raise ValueError(f"Not a WebP image: {path}")
    match header[12:16]:
        case b"VP8X":
            return (1 + int.from_bytes(header[24:27], "little"), 1 + int.from_bytes(header[27:30], "little"))
        case b"VP8L":
            bits = int.from_bytes(header[21:25], "little")
            return 1 + (bits & 0x3fff), 1 + ((bits >> 14) & 0x3fff)
        case b"VP8 ":
            return (int.from_bytes(header[26:28], "little") & 0x3fff,
                    int.from_bytes(header[28:30], "little") & 0x3fff)
        case _:
            raise ValueError(f"Unknown WebP header: {path}")


class Page(HTMLParser):
    """Collect what a crawler can discover without executing site scripts."""

    def __init__(self, path):
        super().__init__()
        self.ids = set()
        self.links = []
        self.meta = {}
        self.canonical = []
        self.title = ""
        self.site = None
        self.capture = None
        self.feed(path.read_text(encoding="utf-8"))
        self.close()

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if "id" in values:
            self.ids.add(values["id"])
        if tag == "meta":
            self.meta[values.get("name") or values.get("property")] = values.get("content")
        elif tag == "link" and values.get("rel") == "canonical":
            self.canonical.append(values["href"])
        elif tag == "title" or (tag == "script" and values.get("type") == "application/ld+json"):
            self.capture = tag
        elif tag in ("link", "a", "img", "script", "iframe", "source"):
            self.links.extend(values[key] for key in ("href", "src") if key in values)
            if "srcset" in values:
                self.links.extend(item.split()[0] for item in values["srcset"].split(","))

    def handle_data(self, data):
        if self.capture == "title":
            self.title += data
        elif self.capture == "script":
            self.site = json.loads(data)

    def handle_endtag(self, tag):
        if self.capture == tag:
            self.capture = None


def build(output, host=HOST):
    return subprocess.run([sys.executable, BUILD, "--host", host, "--output", output],
                          capture_output=True, text=True)


class WebsiteTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        cls.output = Path(directory.name)
        build(cls.output).check_returncode()
        cls.pages = {p.name: Page(p) for p in cls.output.glob("*.html")}

    def test_canonical_pages_and_previews(self):
        for name in DEMOS:
            self.assertEqual(self.pages[name].meta["robots"], "noindex")
        pages = self.pages.keys() - DEMOS
        self.assertEqual(len({self.pages[name].title for name in pages}), len(pages))
        self.assertEqual(len({self.pages[name].meta["description"] for name in pages}), len(pages))
        urls = []
        for name in pages:
            page = self.pages[name]
            url = ROOT if name == "index.html" else ROOT + name
            urls.append(url)
            self.assertEqual(page.canonical, [url])
            self.assertNotIn("noindex", page.meta["robots"])
            self.assertEqual(page.meta["og:url"], url)
            self.assertEqual(page.meta["og:title"], page.title)
            self.assertEqual(page.meta["og:description"], page.meta["description"])
            image = page.meta["og:image"]
            self.assertTrue(image.startswith(ROOT + "assets/") and image.endswith(".webp"))
            self.assertTrue(page.meta["og:image:alt"].strip(), name)
            width, height = webp_size(self.output / image.removeprefix(ROOT))
            self.assertGreaterEqual(width, 1200, image)
            self.assertGreater(width * height, 300_000, image)
            self.assertGreater(width, height, image)
        site = self.pages["index.html"].site
        self.assertEqual((site["@type"], site["name"], site["url"]), ("WebSite", "PeerSpec", ROOT))
        sitemap = ET.parse(self.output / "sitemap.xml")
        self.assertCountEqual([e.text for e in sitemap.findall(".//{*}loc")], urls)
        self.assertIn(f"Sitemap: {ROOT}sitemap.xml", (self.output / "robots.txt").read_text())

    def test_links_and_assets_reachable_from_home(self):
        pending = ["index.html"]
        seen = set()
        while pending:
            name = pending.pop()
            if name in seen:
                continue
            seen.add(name)
            for link in self.pages[name].links:
                target = urlsplit(urljoin(ROOT + name, link))
                if target.hostname != HOST:
                    continue
                path = target.path.lstrip("/") or "index.html"
                self.assertTrue((self.output / path).is_file(), f"{name} -> {link}")
                if path in self.pages:
                    pending.append(path)
                    if target.fragment:
                        self.assertIn(target.fragment, self.pages[path].ids, f"{name} -> {link}")
        self.assertEqual(seen - DEMOS, self.pages.keys() - DEMOS)
        self.assertFalse((self.output / "releases").exists())

    def test_cloudflare_routes_and_downloads(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            subprocess.run([sys.executable, BUILD, "--host", HOST, "--output", directory,
                            "--cloudflare-pages"], check=True)
            self.assertEqual(Page(output / "404.html").meta["robots"], "noindex")
            urls = []
            for name in self.pages.keys() - DEMOS:
                page = Page(output / name)
                url = ROOT if name == "index.html" else ROOT + Path(name).stem
                urls.append(url)
                self.assertEqual(page.canonical, [url])
                self.assertEqual(page.meta["og:url"], url)
                for link in page.links:
                    target = urlsplit(urljoin(url, link))
                    if target.hostname == HOST and target.path != "/":
                        path = target.path.lstrip("/")
                        self.assertTrue((output / path).is_file() or (output / (path + ".html")).is_file(), link)
            sitemap = ET.parse(output / "sitemap.xml")
            self.assertCountEqual([e.text for e in sitemap.findall(".//{*}loc")], urls)
            self.assertIn("https://github.com/stefan-foo/peer-spec/releases/tag/v0.0.1",
                          Page(output / "download.html").links)

    def test_invalid_origin_and_nonempty_destination(self):
        with tempfile.TemporaryDirectory() as directory:
            for host in ("https://host.test", "host.test/path", "host.test:80", "<public DNS name>"):
                self.assertEqual(build(directory, host).returncode, 2)
            self.assertEqual(list(Path(directory).iterdir()), [])
        self.assertEqual(build(self.output).returncode, 2)


if __name__ == "__main__":
    unittest.main()
