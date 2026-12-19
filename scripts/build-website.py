"""Stage the reviewed static site for a single HTTPS origin, separate from releases."""

import argparse
import html
import json
from pathlib import Path
import re
import shutil
import xml.etree.ElementTree as ET


SOURCE = Path(__file__).resolve().parents[1] / "website"

# Indexable pages and their landscape link previews.
PAGES = {
    "index.html": ("workspace-overview-1260", "A discussion pinned to a shipment requirement in PeerSpec"),
    "workbench.html": ("passage-review", "Reviewing a selected requirement in the workbench"),
    "docs.html": ("workspace-overview-1260", "Reviewing a shipment tracking requirement and a late carrier scan"),
    "research.html": ("preview-research", "Shipment tracking folders in GitHub Spec Kit and OpenSpec"),
    "design.html": ("layout-under-heading", "Reviewing an alternative layout for the PeerSpec homepage"),
    "git-review.html": ("preview-git-review", "A reviewer and a client agree who handles a failed refund"),
    "extensions.html": ("preview-extensions", "Provider settings for ChatGPT, Claude Code and OpenCode"),
    "android.html": ("preview-android", "A mobile discussion about guest checkout and a declined card"),
    "plugins.html": ("preview-plugins", "An approval table for staging, production and emergency rollbacks"),
    "plugin-api.html": ("preview-plugin-api", "A plugin manifest registers a viewer for checklist files"),
    "download.html": ("workspace-overview-1260", "The PeerSpec desktop workbench"),
}

# Keep private drafts, build outputs and release files out of the publication.
STATIC_FILES = (
    "homepage-prototype.html",
    "return-status.html",
    "assets/agent-connections.webp",
    "assets/android-guest-checkout-detail.webp",
    "assets/android-guest-checkout.webp",
    "assets/ask-on-passage-480.webp",
    "assets/ask-on-passage.webp",
    "assets/design-compact.webp",
    "assets/design-review.webp",
    "assets/discussion-pin-1074.webp",
    "assets/discussion-pin-mobile.webp",
    "assets/discussion-pin.webp",
    "assets/git-match-menu.webp",
    "assets/guide-add-project.webp",
    "assets/guide-review-card.webp",
    "assets/guide-review-diff.webp",
    "assets/guide-review.webp",
    "assets/guide-selection.webp",
    "assets/homepage-design-diff.webp",
    "assets/homepage-design-request-mobile.webp",
    "assets/homepage-design-request.webp",
    "assets/homepage-variation-discussion-360.webp",
    "assets/homepage-variation-discussion-720.webp",
    "assets/homepage-variation-discussion.webp",
    "assets/layout-image-first-canvas.webp",
    "assets/layout-image-first.webp",
    "assets/layout-in-text-canvas.webp",
    "assets/layout-in-text.webp",
    "assets/layout-project-navigator.webp",
    "assets/layout-under-heading-canvas.webp",
    "assets/layout-under-heading.webp",
    "assets/layout-workspace-header-mobile.webp",
    "assets/layout-workspace-header.webp",
    "assets/pair-programming-204.webp",
    "assets/pair-programming-408.webp",
    "assets/pair-programming.webp",
    "assets/passage-pin.webp",
    "assets/passage-review-720.webp",
    "assets/passage-review.webp",
    "assets/plugin-install.webp",
    "assets/preview-android.webp",
    "assets/preview-extensions.webp",
    "assets/preview-git-review.webp",
    "assets/preview-plugin-api.webp",
    "assets/preview-plugins.webp",
    "assets/preview-research.webp",
    "assets/refund-canvas.webp",
    "assets/shared-discussion.webp",
    "assets/shared-people.webp",
    "assets/specification-files.webp",
    "assets/workspace-overview-1260.webp",
    "assets/workspace-overview-840.webp",
    "assets/workspace-overview.webp",
    "assets/workspace-shipment-requirement.webp",
    "design-preview.js",
    "design.css",
    "favicon.ico",
    "home-links.js",
    "passage-drawer.css",
    "passage-drawer.js",
    "passage-pins.css",
    "passage-pins.js",
    "passage-target.css",
    "passage-target.js",
    "passage-tools.css",
    "passage-tools.js",
    "plugin-api.css",
    "release.js",
    "screenshot-viewer.css",
    "screenshot-viewer.js",
    "site-nav.js",
    "site.css",
)


def public_host(value: str) -> str:
    labels = value.lower().split(".")
    if (not value.isascii() or len(value) > 253 or len(labels) < 2 or labels[-1].isdigit()
            or not all(re.fullmatch(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?", label) for label in labels)):
        raise argparse.ArgumentTypeError("expected a public DNS name without a scheme, port or path")
    return value.lower()


def render(name: str, origin: str, url: str) -> str:
    source = (SOURCE / name).read_text(encoding="utf-8")
    head, end, body = source.partition("</head>")
    title = re.search(r"<title>([^<]+)</title>", head)
    description = re.search(r'<meta name="description" content="([^"]+)">', head)
    if not end or not title or not description or "noindex" in head:
        raise ValueError(f"{name} needs an indexable head, title and description")

    image, alt = PAGES[name]
    tags = [
        f'<link rel="canonical" href="{url}">',
        '<meta name="robots" content="max-image-preview:large">',
        '<meta name="twitter:card" content="summary_large_image">',
        '<meta property="og:type" content="website">',
        '<meta property="og:site_name" content="PeerSpec">',
        f'<meta property="og:url" content="{url}">',
        f'<meta property="og:title" content="{html.escape(html.unescape(title[1]))}">',
        f'<meta property="og:description" content="{description[1]}">',
        f'<meta property="og:image" content="{origin}/assets/{image}.webp">',
        f'<meta property="og:image:alt" content="{html.escape(alt)}">',
    ]
    if name == "index.html":
        site = {"@context": "https://schema.org", "@type": "WebSite", "name": "PeerSpec", "url": url}
        tags.append(f'<script type="application/ld+json">{json.dumps(site)}</script>')

    # Local file previews use index.html so the phone menu can open the home page.
    return head + "".join(f"  {tag}\n" for tag in tags) + end + body.replace('href="index.html"', 'href="./"')


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, type=public_host)
    parser.add_argument("--cloudflare-pages", action="store_true",
                        help="use Pages' extensionless URLs and return 404 for missing files")
    parser.add_argument("--output", required=True, type=Path, help="new or empty staging directory")
    args = parser.parse_args()
    output = args.output
    if output.is_symlink() or (output.exists() and (not output.is_dir() or any(output.iterdir()))):
        parser.error("output must be a new or empty staging directory")
    for name in (*PAGES, *STATIC_FILES):
        path = SOURCE / name
        if not path.is_file() or path.is_symlink() or path.parent.is_symlink():
            parser.error(f"expected a regular website file: {name}")
    output.mkdir(parents=True, exist_ok=True)
    (output / "assets").mkdir()
    for name in STATIC_FILES:
        shutil.copyfile(SOURCE / name, output / name)

    origin = f"https://{args.host}"
    sitemap = ET.Element("urlset", xmlns="http://www.sitemaps.org/schemas/sitemap/0.9")
    for name in PAGES:
        route = name.removesuffix(".html") if args.cloudflare_pages else name
        url = origin + ("/" if name == "index.html" else "/" + route)
        page = render(name, origin, url)
        if args.cloudflare_pages:
            page = re.sub(r'href="([a-z0-9-]+)\.html(?=[#?"])', r'href="\1', page)
        (output / name).write_text(page, encoding="utf-8")
        ET.SubElement(ET.SubElement(sitemap, "url"), "loc").text = url

    if args.cloudflare_pages:
        # Without a 404 page, Pages serves the homepage for a missing release manifest.
        (output / "404.html").write_text(
            '<!doctype html><html lang="en"><meta charset="utf-8"><title>Page not found · PeerSpec</title>'
            '<meta name="robots" content="noindex"><h1>Page not found</h1><a href="/">PeerSpec home</a></html>',
            encoding="utf-8",
        )

    ET.indent(sitemap)
    ET.ElementTree(sitemap).write(output / "sitemap.xml", encoding="utf-8", xml_declaration=True)
    (output / "robots.txt").write_text(
        f"User-agent: *\nAllow: /\n\nSitemap: {origin}/sitemap.xml\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
