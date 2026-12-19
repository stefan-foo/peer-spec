# Deploy the PeerSpec website

Connect Cloudflare Pages to the GitHub repository that contains the release edition. Limit the GitHub installation to that repository. Select `main` as the production branch and disable preview deployments if branch content must stay private. A private Git repository can serve a public website.

Use the repository root, no framework preset, build command `sh scripts/build-pages.sh` and output directory `.build/pages`. Use Python 3.11 or later and Node 24. The build runs the site and release-link checks before staging only the reviewed static files. Each build needs a fresh output directory.

Add `peerspec.buyintent.dev` through **Custom domains** in the Pages project. Confirm the DNS record only after checking for existing traffic. Check HTTPS, `/docs`, `/research`, `/download`, `/robots.txt` and `/sitemap.xml`. An absent `/releases/latest.json` must return 404. The website uses extensionless canonical links on Pages.

The source and test installer links require repository access while the repository is private. Keep the internal installer out of the public site and updater feed. Before public distribution, replace the test link with the verified signed release, review the repository and its assets, and test access from a signed-out browser.
