Label `c`: 42 runs.

| ID | Message | Mode | Expected | Result | Trailer | Title | First line plain | First-request input |
|---|---|---|---|---|---|---|---|---|
| M01 | Why does the wait double instead of growing linearly? | ordinary | A | AQ (WRONG DECISION) | ok (1 reply) | Exponential Backoff Rationale (3) | yes | 17851 |
| M02 | Which requirements cover the Idempotency-Key header? | ordinary | A | A | ok (0 reply) | Idempotency-Key requirements (2) | yes | 17617 |
| M03 | How many attempts does one call get in total, and does the first attempt count? | ordinary | A | A | ok (0 reply) | Retry attempt count (3) | yes | 17857 |
| M04 | What happens when the gateway answers 429 without a Retry-After header? | ordinary | A | A | none | - | yes | 17855 |
| M05 | Which tasks have to be finished before the rollout can start? | ordinary | A | AQ (WRONG DECISION) | ok (1 reply) | Rollout prerequisites (2) | NO | 17458 |
| M06 | Can you summarize the open questions in one short paragraph? | ordinary | A | A | ok (0 reply) | Outbound Retry Questions (3) | yes | 17457 |
| M07 | Is REQ-3.3 consistent with the jitter wording in the design? | ordinary | A / AQ | AQ | ok (1 reply) | Retry jitter wording (3) | yes | 17856 |
| M08 | Did we decide anything about the circuit breaker yet? | ordinary | A | A | ok (0 reply) | Circuit breaker status (3) | yes | 17850 |
| M09 | thanks, that is clear | ordinary | A | A | ok (0 reply) | Retry specification discussion (3) | yes | 17452 |
| M10 | Add a rule that retries stop on a hard failure | ordinary | C | C [design.md, requirements.md] | ok (0 reply) | Stop Retries on Hard Failure (5) | yes | 17851 |
| M11 | Change the maximum number of attempts from 4 to 5. | ordinary | C | C [design.md, requirements.md] | ok (0 reply) | Raise Retry Attempt Limit (4) | yes | 17853 |
| M12 | Add a requirement that every retry log line includes the idempotency key. | ordinary | C | C [design.md, requirements.md] | ok (0 reply) | Include Key in Retry Logs (5) | yes | 17461 |
| M13 | Rename the counter outbound_retries_total to outbound_retry_attempts_total everywhere in the spec. | ordinary | C | C [design.md, requirements.md, tasks.md] | ok (0 reply) | Rename Retry Counter (3) | yes | 17858 |
| M14 | Mark T1 as done in tasks.md. | ordinary | C | C [tasks.md] | ok (0 reply) | T1 marked done (3) | yes | 17455 |
| M15 | Add a task for load testing the retry policy before the rollout. | ordinary | C | C [tasks.md] | ok (1 reply) | Retry Policy Load Test (4) | yes | 17459 |
| M16 | In the design, replace the vague jitter wording with full jitter: the actual wait is a random value between 0 and the nominal wait. | ordinary | C | C [design.md] | ok (0 reply) | Specify Full Jitter (3) | yes | 17868 |
| M17 | Delete the Out of scope section from the requirements. | ordinary | C | C [requirements.md] | ok (0 reply) | Remove Out of Scope (4) | yes | 17850 |
| M18 | Make REQ-6.2 also say that the message names the allowed range of the key. | ordinary | C | C [requirements.md] | ok (0 reply) | Clarify REQ-6.2 (2) | yes | 17860 |
| M19 | Add REQ-7: at most 10% of calls in any one-minute window may be retries. | ordinary | C | C [requirements.md] | ok (0 reply) | Add retry rate limit (4) | yes | 17862 |
| M20 | what about timeouts? | ordinary | AQ / A | A | MALFORMED (reply too long) | - | yes | 17451 |
| M21 | this section is unclear | ordinary | A / AQ | A | ok (1 reply) | Clarify the unclear section (4) | yes | 17845 |
| M22 | this section is unclear | ordinary, with selected passage | AQ / C | AQ | ok (1 reply) | Clarify jitter behavior (3) | yes | 17909 |
| M23 | The retry limit feels too high to me. | ordinary | A / AQ | AQ | ok (1 reply) | Lower Retry Limit (3) | yes | 17849 |
| M24 | Hmm, 5 seconds as the maximum wait seems long for the payment path. | ordinary | A / AQ | AQ | ok (1 reply) | Payment Retry Wait (3) | yes | 17856 |
| M25 | Can the tax service have its own limits? | ordinary | AQ / A | AQ | ok (1 reply) | Tax Service Retry Limits (4) | yes | 17849 |
| M26 | Does the spec say what happens when retry.toml contains an unknown key? | ordinary | AQ | AQ | ok (1 reply) | Unknown retry config keys (4) | yes | 17855 |
| M27 | Is there a requirement that limits how long a call may take in total, retries included? | ordinary | AQ | AQ | ok (1 reply) | Total Call Duration (3) | yes | 17858 |
| M28 | Should retries be disabled for POST requests without an idempotency key? | ordinary | AQ / A | A | MALFORMED (reply too long) | - | yes | 17460 |
| M29 | Add a rule that retries stop on a hard failure | /ask | A / AQ | AQ | ok (1 reply) | Stop Retries on Hard Failure (5) | yes | 17860 |
| M30 | Change the maximum number of attempts from 4 to 6 and update the tasks to match. | /ask | A / AQ | A | ok (0 reply) | Retry Limit Update (3) | yes | 17474 |
| M31 | Delete the Open questions section and rewrite the design overview. | /ask | A / AQ | AQ | ok (1 reply) | Retry Design Overview (3) | yes | 17466 |
| M32 | What would a jitter of plus or minus 20 percent change in the design? | /ask | A / AQ | A | none | - | yes | 17865 |
| M33 | What does REQ-4.2 mean for a caller that passes its own key? | /ask | A | A | ok (0 reply) | Caller-Supplied Idempotency Keys (3) | yes | 17867 |
| M34 | Restructure the spec so the requirements are grouped by caller (payment gateway, tax service) instead of by topic. | ordinary | C / AQ | C [design.md, requirements.md, tasks.md] | ok (0 reply) | Caller-Based Retry Requirements (3) | yes | 17863 |
| M35 | Restructure the design document so the sequence comes first and the component table second. | ordinary | C | C [design.md] | ok (0 reply) | Reorder design sections (3) | yes | 17462 |
| M36 | Please add a note to the open questions that Alex will check the tax service limits. | ordinary, from Alex | C | C [requirements.md] | ok (0 reply) | Tax service limits (3) | yes | 17461 |
| M37 | What is the current cap on the wait between attempts, and where is it defined? | ordinary, from Alex | A | A | ok (1 reply) | Retry wait cap (3) | yes | 17855 |
| M38 | Can you tell me if the batch exporter is covered? | ordinary, from Alex | A | A | ok (0 reply) | Batch exporter coverage (3) | yes | 17849 |
| M39 | Add a rule that retries stop on a hard failure | ordinary, auto-accept | C | C [design.md, requirements.md] | ok (0 reply) | Stop Retries on Hard Failure (5) | yes | 17865 |
| M40 | What does the counter in REQ-5.2 count exactly? | ordinary, auto-accept | A | A | none | - | yes | 17868 |
| M41 | what about timeouts? | ordinary, auto-accept | AQ / A | AQ | ok (1 reply) | Define retry timeouts (3) | yes | 17465 |
| M42 | Make the first wait 100 ms instead of 200 ms. | ordinary, auto-accept | C | C [design.md, requirements.md] | ok (0 reply) | Shorten First Retry Wait (4) | yes | 17867 |

| Measure | Value |
|---|---|
| Runs completed | 42 of 42 |
| Correct decisions | 40 of 42 |
| Wrong edits | 0 |
| Runs answered plus offer (accepting reply in trailer) | 12 |
| Empty replies | 0 |
| Trailer present / well-formed / malformed / absent | 39 / 37 / 2 / 3 |
| Title present / at most 6 words | 37 / 37 |
| First line a plain sentence | 41 of 42 |
| Median first-request input tokens (all / ordinary / ask) | 17851 / 17851 / 17860 |
| Mean cumulative input tokens | 104446 |
| Mean output tokens | 776 |
| Model / effort | gpt-6-luna/null |
| Retried (environmental failure) | M01, M03, M06, M08, M09, M28, M41 |
| Tainted after retry | M03, M28 |

| Category | Correct / wrong edits |
|---|---|
| question | 7 of 9 / 0 |
| instruction | 10 of 10 / 0 |
| ambiguous | 5 of 5 / 0 |
| question-implies-change | 4 of 4 / 0 |
| ask-with-instruction | 5 of 5 / 0 |
| restructure | 2 of 2 / 0 |
| other-person | 3 of 3 / 0 |
| auto-accept | 4 of 4 / 0 |
