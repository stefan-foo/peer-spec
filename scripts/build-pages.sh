#!/bin/sh
# Cloudflare Pages runs this from the repository root and publishes only .build/pages.
set -eu
python3 scripts/test-website.py
node --test scripts/test-release-website.mjs
python3 scripts/build-website.py --cloudflare-pages --host peerspec.buyintent.dev --output .build/pages
