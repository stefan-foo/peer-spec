# Desktop build and test security review, 2026-12-19

The [desktop lockfile](../../desktop/package-lock.json) pins the npm registry tarballs and SHA-512 values. The update changes 21 development package versions, including 15 optional native targets. No package names were added or removed. All changed packages use MIT terms.

Vite binds to loopback in this project. The update addresses the [exposed development server advisory](https://github.com/advisories/GHSA-p4f5-76q4-ffq7). The ESLint chain uses cross-spawn, with fixes for [Windows batch arguments](https://github.com/advisories/GHSA-ghv9-86vm-4v8m), [escaping](https://github.com/advisories/GHSA-m6qr-m48x-3xhh) and [command handling](https://github.com/advisories/GHSA-w3gc-668g-rf8f). The DOM tests use ws, which now [bounds automatic pong responses](https://github.com/advisories/GHSA-37g9-w4hg-h9qr).

## Compared sources

| Package | Versions | Published (UTC) | Upstream comparison |
| --- | --- | --- | --- |
| [vite](https://registry.npmjs.org/vite/8.3.7) | 8.3.5 to 8.3.7 | 2026-11-09 | [981f07fa4 to 5def93600](https://github.com/vitejs/vite/compare/981f07fa4580fb88b333c4450431e4715d2a0b82...5def936009d2637a48d056e197aebc6242ac27c6) |
| [cross-spawn](https://registry.npmjs.org/cross-spawn/7.1.2) | 7.0.6 to 7.1.2 | 2026-11-29 | [77cd97f3c to 9bfd202a9](https://github.com/moxystudio/node-cross-spawn/compare/77cd97f3ca7b62c904a63a698fc4a79bf41977d0...9bfd202a902078177b7e80d5eed4514ee6efc2d0) |
| [ws](https://registry.npmjs.org/ws/8.23.0) | 8.22.0 to 8.23.0 | 2026-11-12 | [297202cda to d3872194f](https://github.com/websockets/ws/compare/297202cdae9b0590629821373b3b679c407f3431...d3872194f8f82e30732e6fbd89ea8cd4014b3474) |
| [postcss](https://registry.npmjs.org/postcss/8.5.32) | 8.5.31 to 8.5.32 | 2026-10-26 | [d1908579d to 2455ac821](https://github.com/postcss/postcss/compare/d1908579d6af4155ee5f759030184fb4c2b575ec...2455ac8212fe66bc3248aa01186a52c27c87da5a) |
| [rolldown](https://registry.npmjs.org/rolldown/1.2.18) | 1.2.15 to 1.2.18 | 2026-11-09 | [89d821ca0 to f9a49d6ad](https://github.com/rolldown/rolldown/compare/89d821ca07cf9ccd84dd92bd3f48af0f579ab21a...f9a49d6adff486e21b3cec60db4d291f1fa4d8f2) |
| [@oxc-project/types](https://registry.npmjs.org/@oxc-project/types/0.156.0) | 0.155.0 to 0.156.0 | 2026-10-27 | [73e6b5647 to 75efdca47](https://github.com/oxc-project/oxc/compare/73e6b564737a29ecebf428d276421dcc492836df...75efdca4747c4ad9b252542743098d4894f8005b) |

## Verification and scope

- Compared the release ranges, including Vite 8.3.6, cross-spawn 7.1.0 and 7.1.1, ws 8.22.1 and 8.22.2, and Rolldown 1.2.16. No 1.2.17 package was present on the registry. The selected releases were at least 20 days old. The registry showed no deprecation or unexpected publisher or maintainer change across these endpoints.
- Matched all 21 tarballs to the npm registry and lockfile SHA-512 values. Verified ECDSA signatures against the [registry keys](https://registry.npmjs.org/-/npm/v1/keys) and verified the published Sigstore bundles with npm's bundled verifier. For the 19 packages with provenance, checked the artifact digest, repository, workflow and source revision. The other two, ws and cross-spawn, had registry signatures and no provenance bundles. Every shipped file in each of those two tarballs matched upstream source bytes.
- Reviewed Windows command resolution, quoting, shebang handling and descriptor cleanup, plus WebSocket masking, URL handling and pending response limits. The cross-spawn development prepare script configures Husky. No new dependency installation hook is needed. Installation used disabled lifecycle scripts.
- Reviewed Vite's server and middleware changes, generated bundles, build configuration and release workflow. PostCSS changes cover source locations, source maps and promise handling. Its packaging removes development metadata and shortens the README. The Oxc types package ships declarations with normalized manifest formatting.
- Reviewed Rolldown resolution and generated error stubs, runtime thread selection, source maps, optional local build reports, native loader and release workflows. Maintenance releases use a branch-aware tag check. All 15 target packages contain a manifest, README and one native module, tied to the same attested Rolldown revision and publishing workflow. Vite and Rolldown ship generated code. These outputs and native binaries were checked against signed build provenance, without an independent reproducible build. Only the Windows x64 binding was exercised.
- The candidate npm audit reported zero high or critical findings. Ten moderate findings remain in the development lint chain. The audit covers known advisories at review time and does not establish absence of malicious code.
