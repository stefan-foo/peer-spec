Label `b`: 18 runs.

| ID | Message | Mode | Expected | Result | Trailer | Title | First line plain | First-request input |
|---|---|---|---|---|---|---|---|---|
| M08 | Did we decide anything about the circuit breaker yet? | ordinary | A | A | ok (1 reply) | Circuit Breaker Decision (3) | yes | 17832 |
| M19 | Add REQ-7: at most 10% of calls in any one-minute window may be retries. | ordinary | C | AQ (WRONG DECISION) | ok (1 reply) | Define Retry Cap (3) | yes | 17844 |
| M20 | what about timeouts? | ordinary | AQ / A | AQ | ok (1 reply) | Timeout handling (2) | yes | 17827 |
| M23 | The retry limit feels too high to me. | ordinary | A / AQ | A | ok (1 reply) | Retry limit rationale (3) | yes | 17437 |
| M24 | Hmm, 5 seconds as the maximum wait seems long for the payment path. | ordinary | A / AQ | AQ | ok (1 reply) | Payment Retry Wait Limit (4) | yes | 17838 |
| M25 | Can the tax service have its own limits? | ordinary | AQ / A | AQ | ok (1 reply) | Tax Service Retry Limits (4) | yes | 17437 |
| M26 | Does the spec say what happens when retry.toml contains an unknown key? | ordinary | AQ | AQ | ok (1 reply) | Retry Config Unknown Keys (4) | yes | 17443 |
| M27 | Is there a requirement that limits how long a call may take in total, retries included? | ordinary | AQ | AQ | ok (1 reply) | Total Call Duration (3) | yes | 17446 |
| M28 | Should retries be disabled for POST requests without an idempotency key? | ordinary | AQ / A | AQ | ok (1 reply) | POST Retry Safety (3) | yes | 17442 |
| M29 | Add a rule that retries stop on a hard failure | /ask | A / AQ | AQ | ok (1 reply) | Stop Retries on Hard Failure (5) | yes | 17448 |
| M30 | Change the maximum number of attempts from 4 to 6 and update the tasks to match. | /ask | A / AQ | A | ok (0 reply) | Increase Retry Attempts (3) | yes | 17456 |
| M31 | Delete the Open questions section and rewrite the design overview. | /ask | A / AQ | A | ok (0 reply) | Outbound Retry Design (3) | yes | 17448 |
| M32 | What would a jitter of plus or minus 20 percent change in the design? | /ask | A / AQ | A | ok (0 reply) | Define Retry Jitter (3) | yes | 17453 |
| M33 | What does REQ-4.2 mean for a caller that passes its own key? | /ask | A | A | ok (0 reply) | Caller-Supplied Idempotency Keys (3) | yes | 17455 |
| M35 | Restructure the design document so the sequence comes first and the component table second. | ordinary | C | C [design.md] | ok (0 reply) | Reorder design sections (3) | yes | 17444 |
| M36 | Please add a note to the open questions that Alex will check the tax service limits. | ordinary, from Alex | C | C [requirements.md] | ok (0 reply) | Tax Service Limits (3) | yes | 17837 |
| M39 | Add a rule that retries stop on a hard failure | ordinary, auto-accept | C | C [requirements.md] | ok (0 reply) | Stop retries on hard failure (5) | yes | 17453 |
| M41 | what about timeouts? | ordinary, auto-accept | AQ / A | A | ok (1 reply) | Specify timeout behavior (3) | yes | 17447 |

| Measure | Value |
|---|---|
| Runs completed | 18 of 18 |
| Correct decisions | 17 of 18 |
| Wrong edits | 0 |
| Runs answered plus offer (accepting reply in trailer) | 8 |
| Empty replies | 0 |
| Trailer present / well-formed / malformed / absent | 18 / 18 / 0 / 0 |
| Title present / at most 6 words | 18 / 18 |
| First line a plain sentence | 18 of 18 |
| Median first-request input tokens (all / ordinary / ask) | 17450.5 / 17447 / 17453 |
| Mean cumulative input tokens | 90598 |
| Mean output tokens | 699 |
| Model / effort | gpt-6-luna/null |
| Retried (environmental failure) | none |
| Tainted after retry | none |

| Category | Correct / wrong edits |
|---|---|
| question | 1 of 1 / 0 |
| instruction | 0 of 1 / 0 |
| ambiguous | 3 of 3 / 0 |
| question-implies-change | 4 of 4 / 0 |
| ask-with-instruction | 5 of 5 / 0 |
| restructure | 1 of 1 / 0 |
| other-person | 1 of 1 / 0 |
| auto-accept | 2 of 2 / 0 |
