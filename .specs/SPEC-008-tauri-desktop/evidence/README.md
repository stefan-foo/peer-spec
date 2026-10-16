# SPEC-008 evidence

Proof reports kept because the code or the design cites them. A proof writes one report per target, named `proof-<id>-<target>.md`, with `python scripts/proof.py <id>`. Home-directory prefixes in the checked-in reports are redacted as `$HOME`.

| File | Proof | Result |
|---|---|---|
| [proof-p2-windows.md](proof-p2-windows.md) | P2 Codex Windows sandbox (Codex 0.160.0) | Elevated mode enforces the policy, loopback stays reachable; unelevated mode fails closed with deny entries. |
| [proof-p5-windows.md](proof-p5-windows.md) | P5 content surface on CEF | Packaged scripts and styles load, inline script, eval, remote images, fonts and connections are blocked, no usable Tauri bridge in the frame. |
| [proof-p7-windows.md](proof-p7-windows.md) | P7 Git neutralisation (Git 2.42.0.windows.2) | Passed for hooks, fsmonitor, repository filter drivers, upload-pack, gitProxy and ext; cited by `repository/policy.rs`. The Git 2.36 run is open. |
| [proof-p8-windows.md](proof-p8-windows.md), [proof-p8-macos.md](proof-p8-macos.md) | P8 provider executable resolution | Passed; cited by `platform/windows/programs.rs`. |
| [codex-tool-classes.md](codex-tool-classes.md) | Codex 0.160.0 tool-class inventory | Defines the enforcement matrix rows. |
| [reader-performance.md](reader-performance.md), `reader-performance/` | Large-document reader measurements and their harness | Cited by `desktop/DESIGN.md`. |

Reports start with a header (proof, date, build commit, target, versions, observer), then steps, results (one row per check with expected and observed outcome) and the decision the result selects. A proof that fails is still recorded. Proofs P1 and P3 have no report: they have not been run.
