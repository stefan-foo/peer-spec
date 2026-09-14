# Provider setup timeout — 2026-09-14

The reported Luna Max run retained `Unavailable: Provider setup timed out.` before completion. The shared JSONL request deadline was 30 seconds and the error did not identify the operation. The retained failure cannot establish which request stalled or why.

Setup-only probes against the affected specification cwd completed initialize, config/read, skills/list, model/list, integration verification and thread/start successfully. All individual requests took less than one second, including with Codex session variables removed and a desktop-style PATH. No model turn or project write was submitted by those probes. The original provider stall was not reproduced.

The transport now permits 120 seconds per setup request, retaining cooperative cancellation and the same request identity without automatic retries. Timeout errors identify the protocol operation and elapsed allowance. This mitigates slow startup and makes recurrence diagnosable; it is not evidence of a resolved underlying provider stall. Permissions, instruction discovery, model selection and stored contracts are unchanged.

Validation:

- Two transport regression tests passed: an actual delayed child response at 31 seconds succeeds without resubmission; a bounded failure names its operation and cancellation interrupts a pending request promptly.
- Six ordinary agent-run integration tests passed for failure retention, admission/capture behavior, compatibility and restart recovery.
- `real_luna_max_ask_completes_after_provider_setup` passed through the production core and installed Codex account in 33.33 seconds. The disposable specification answer contained the exact fixture sentinel with Luna authorship and Max effort; source bytes were unchanged.
- `scripts/build-app.sh` passed compilation, formatting, bridge generation and signing. `git diff --check` passed.

The rebuilt application must be relaunched to use the changed transport. A recurrence will name the stalled setup operation; no successful retry of the user's original discussion is claimed.
