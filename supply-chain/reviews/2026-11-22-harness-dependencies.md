# Agent harness dependency review, 2026-11-22

## Shipped fixes

| Component | Reviewed release | Publisher | Verification |
| --- | --- | --- | --- |
| SQLite | 3.54.1, October 16 | SQLite project, public domain | Official amalgamation ZIP SHA3-256 and sqlite3.c SHA3-256 matched the separate upstream download and release publications. Both sqlite3.c and sqlite3.h contained the published source ID. |
| rusqlite | 0.41.0, October 24 | gwenn, MIT | crates.io checksum matched. Published VCS revision a60e76b5 matched the GitHub-verified release commit. |
| libsqlite3-sys | 0.39.1, October 25 | gwenn, MIT | crates.io checksum matched. Published VCS revision fb7c711f matched a GitHub-verified commit. Its package license matched the retained wrapper license byte for byte. |
| pulldown-cmark | 0.13.6, October 30 | Martin1887, MIT | crates.io checksum matched. Published VCS revision 014b61d3 matched the upstream release. The commit is unsigned. |

SQLite 3.53.4 and the old Rust binding bundled a SQLite version affected by the local WAL information disclosure. Peer Spec opens its workbench database inside its locked, owner-only data directory. A preexisting database and WAL can arrive in a copied store or through a different data directory selected with the CLI or environment. Opening an ordinary Markdown specification does not open it as a database. Existing stores keep their application schema. Rebuild the reviewed SQLite prefix and application together. The source ID, header and runtime verification select the patched native library. [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0459.html)

Both Markdown advisories require explicitly enabled wikilink parsing. The core uses default parsing or named extension flags that exclude wikilinks. The 0.13.6 pin fixes both parser paths and retires the two exceptions that expired November 13. [Event growth advisory](https://rustsec.org/advisories/RUSTSEC-2026-0414.html) · [Nested wikilinks advisory](https://rustsec.org/advisories/RUSTSEC-2026-0433.html)

## Provenance and build behavior

- The SQLite archive was fetched over authenticated HTTPS from the project's www2.sqlite.org host after the primary hostname failed certificate validation. The archive hash matched before any extraction. Only the amalgamation and two headers entered the tree. [Archive digest](https://sqlite.org/download.html) · [Source ID and source digest](https://sqlite.org/releaselog/3_54_1.html) · [Local source manifest](../../vendor/sqlite/SOURCE-MANIFEST.txt) · [Copyright](https://sqlite.org/copyright.html)
- The crate archives matched the official registry index SHA-256s now in Cargo.lock. Their VCS metadata matched upstream, and both published build scripts matched the source at those commits. The rusqlite crate has no build script. libsqlite3-sys supports the project's existing native prefix and introduces a separate optional SQLCipher source. The project leaves SQLCipher disabled. The Markdown build script generates parser tests only with its gen-tests feature. The resolved lock changed three versions and checksums and added no packages or dependency edges. All three releases are older than the project's two-week review window. The crates.io trusted-publishing field was empty for these releases. [Rust binding release](https://github.com/rusqlite/rusqlite/releases/tag/v0.41.0) · [FFI source](https://github.com/rusqlite/rusqlite/commit/fb7c711f4e988db149f43cac68f7865b25d0b10e) · [Markdown parser release](https://github.com/pulldown-cmark/pulldown-cmark/releases/tag/v0.13.6)
- OSV returned zero known advisory matches for the three new crate versions. The upstream issue-title searches for malware and compromise in the two Rust projects since September 1 returned zero reports. These checks cover published evidence as of the review date.
- The locked Cargo advisory, ban, license and source gates passed. The SQLite verifier matched the source and all 21 reviewed definitions. The Windows release inventory tool generated notices and an SBOM from the lockfile and prepared CEF tree.

## Desktop tooling

The desktop npm license/source gate passed. The npm production-only audit found zero vulnerabilities. The full audit reported nine moderate affected packages from a single minimatch 10.2.6 advisory in the ESLint development graph. Upstream identifies 11.0.1 as patched. npm suggested ESLint 10.15.0 and typescript-eslint 8.73.0. The npm packages retain their current pins. [Upstream minimatch advisory](https://github.com/isaacs/minimatch/security/advisories/GHSA-g3hv-75wg-m249)

The latest published Tauri 3 bundler is 3.0.0-alpha.5 from November 6. Its Windows NSIS packaging still requires separate libEGL and libGLESv2 files, which the current CEF distribution omits. Tauri merged the packaging correction on November 9. The desktop keeps its compatible versions pending a published bundler with that correction. [Tauri change](https://github.com/tauri-apps/tauri/pull/16338)

## Local speech

The Windows fallback uses the operating system’s Windows PowerShell and .NET Framework System.Speech 4.0.0.0. The PowerShell executable resolved from the system directory had a valid Microsoft signature on the validation machine. The checked-in script loads the installed assembly and selects a Microsoft desktop dictation recognizer. The existing locked windows-sys dependency supplies the system directory lookup. Audio and language models are handled on the device. The host includes the script in its executable and installs no native runtime or model. The browser path offers the browser’s own on-device model installation on request. Model packages come from the operating system or browser under its own update and verification process. Peer Spec does not pin or independently attest those packages.

An in-memory synthesized phrase was transcribed with the installed en-US engine. An unsupported language produced the language-installation response. No personal microphone recording or cloud transcription was used in those checks. [Microsoft SpeechRecognitionEngine](https://learn.microsoft.com/en-us/dotnet/api/system.speech.recognition.speechrecognitionengine?view=netframework-4.8)

## Optional provider runtime

Peer Spec uses a user-installed Antigravity CLI. The executable was staged locally for validation and is distributed separately.

### Google Antigravity CLI for Windows x64

Google's official PowerShell installer was inspected as text. It points to the HTTPS updater manifest that identified version `1.5.14`, build `5302690847260672`. The installer was not run. Google distributes the proprietary service and downloadable software under its Antigravity terms or the applicable organizational terms. Peer Spec communicates with the official CLI over Google's documented editor protocol. [Installer source](https://antigravity.google/cli/install.ps1) · [Windows x64 manifest](https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/windows_amd64.json) · [Google terms](https://www.antigravity.google/terms) · [Editor protocol](https://antigravity.google/docs/ide/extensions/acp/)

The 238,615,704-byte Windows executable matched the manifest SHA-512, `785548b23242ec9112759bb4b525d94a3d4d2e9868e5cedb9ea34e5ce01dbb00abf5de66c41d8f4903e8a4379445f685483f999ece91867bfbd9d4812760d835`. Windows reported a valid Authenticode signature from Google LLC, certificate thumbprint `607A3EDAA64933E94422FC8F0C80388E0590986C`, timestamped by DigiCert. Defender's targeted scan of the staged binary found no threats. A clean temporary profile with automatic updates disabled confirmed the version, ACP initialization and signed-out session response. No model turn or real sign-in was exercised. [Exact executable](https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.14-5302690847260672/windows-x64/cli_windows_x64.exe) · [Release](https://github.com/google-antigravity/antigravity-cli/releases/tag/1.5.14)

The project's GitHub advisory list returned zero published entries on November 22. A September Windows report describes Bitdefender blocking an unidentified build during suspected self-update. It remained open without a maintainer response or a matching artifact hash. The Defender result applies to the tested binary and signatures, not to future updates or other antivirus engines. [Advisory list](https://github.com/google-antigravity/antigravity-cli/security/advisories) · [Windows detection report](https://github.com/google-antigravity/antigravity-cli/issues/1107)
