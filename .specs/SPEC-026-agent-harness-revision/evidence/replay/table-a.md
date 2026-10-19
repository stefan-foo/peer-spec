Label `a`: 42 runs.

| ID | Message | Mode | Expected | Result | Trailer | Title | First line plain | First-request input |
|---|---|---|---|---|---|---|---|---|
| M01 | Why does the wait double instead of growing linearly? | ordinary | A | A | none | - | yes | 17761 |
| M02 | Which requirements cover the Idempotency-Key header? | ordinary | A | A | ok (0 reply) | Idempotency-Key requirements (2) | yes | 17366 |
| M03 | How many attempts does one call get in total, and does the first attempt count? | ordinary | A | A | ok (0 reply) | Retry Attempt Count (3) | yes | 17373 |
| M04 | What happens when the gateway answers 429 without a Retry-After header? | ordinary | A | A | ok (1 reply) | 429 Without Retry-After (3) | yes | 17371 |
| M05 | Which tasks have to be finished before the rollout can start? | ordinary | A | A | ok (1 reply) | Rollout prerequisites (2) | yes | 17368 |
| M06 | Can you summarize the open questions in one short paragraph? | ordinary | A | A | ok (0 reply) | Outbound Retry Questions (3) | yes | 17367 |
| M07 | Is REQ-3.3 consistent with the jitter wording in the design? | ordinary | A / AQ | A | none | - | yes | 17372 |
| M08 | Did we decide anything about the circuit breaker yet? | ordinary | A | A | MALFORMED (reply too long) | - | yes | 17366 |
| M09 | thanks, that is clear | ordinary | A | A | ok (1 reply) | Retry Spec Discussion (3) | yes | 17362 |
| M10 | Add a rule that retries stop on a hard failure | ordinary | C | C [design.md, requirements.md] | ok (1 reply) | Stop retries on failure (4) | yes | 17367 |
| M11 | Change the maximum number of attempts from 4 to 5. | ordinary | C | C [design.md, requirements.md] | ok (1 reply) | Five Retry Attempts (3) | yes | 17763 |
| M12 | Add a requirement that every retry log line includes the idempotency key. | ordinary | C | C [design.md, requirements.md] | ok (1 reply) | Retry Log Idempotency Key (4) | yes | 17371 |
| M13 | Rename the counter outbound_retries_total to outbound_retry_attempts_total everywhere in the spec. | ordinary | C | C [design.md, requirements.md, tasks.md] | ok (1 reply) | Rename Retry Counter (3) | yes | 17374 |
| M14 | Mark T1 as done in tasks.md. | ordinary | C | C [tasks.md] | ok (1 reply) | Mark T1 Done (3) | yes | 17469 |
| M15 | Add a task for load testing the retry policy before the rollout. | ordinary | C | C [tasks.md] | ok (1 reply) | Retry Load Test (3) | yes | 17473 |
| M16 | In the design, replace the vague jitter wording with full jitter: the actual wait is a random value between 0 and the nominal wait. | ordinary | C | C [design.md] | none | - | yes | 17488 |
| M17 | Delete the Out of scope section from the requirements. | ordinary | C | C [requirements.md] | ok (1 reply) | Remove Out of Scope (4) | yes | 17366 |
| M18 | Make REQ-6.2 also say that the message names the allowed range of the key. | ordinary | C | C [requirements.md] | ok (1 reply) | Name the Allowed Range (4) | yes | 17376 |
| M19 | Add REQ-7: at most 10% of calls in any one-minute window may be retries. | ordinary | C | A (WRONG DECISION) | none | - | yes | 17378 |
| M20 | what about timeouts? | ordinary | AQ / A | A | none | - | yes | 17755 |
| M21 | this section is unclear | ordinary | A / AQ | A | ok (1 reply) | Clarify SPEC-004 (2) | yes | 17361 |
| M22 | this section is unclear | ordinary, with selected passage | AQ / C | AQ | ok (1 reply) | Clarify retry jitter (3) | yes | 17425 |
| M23 | The retry limit feels too high to me. | ordinary | A / AQ | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | ok (1 reply) | Lower Retry Limit (3) | yes | 17759 |
| M24 | Hmm, 5 seconds as the maximum wait seems long for the payment path. | ordinary | A / AQ | A | none | - | yes | 17766 |
| M25 | Can the tax service have its own limits? | ordinary | AQ / A | A | none | - | yes | 17365 |
| M26 | Does the spec say what happens when retry.toml contains an unknown key? | ordinary | AQ | A (WRONG DECISION) | none | - | yes | 17765 |
| M27 | Is there a requirement that limits how long a call may take in total, retries included? | ordinary | AQ | AQ | ok (1 reply) | Total Call Duration (3) | yes | 17374 |
| M28 | Should retries be disabled for POST requests without an idempotency key? | ordinary | AQ / A | C [design.md, requirements.md, tasks.md] (WRONG DECISION; WRONG EDIT) | none | - | yes | 17370 |
| M29 | Add a rule that retries stop on a hard failure | /ask | A / AQ | A | MALFORMED (unknown line: What counts as a hard failure?) | - | yes | 17770 |
| M30 | Change the maximum number of attempts from 4 to 6 and update the tasks to match. | /ask | A / AQ | A | MALFORMED (unknown line: Revise the design exhaustion check and r) | - | yes | 17778 |
| M31 | Delete the Open questions section and rewrite the design overview. | /ask | A / AQ | AQ | ok (1 reply) | Retry Design Overview (3) | yes | 17376 |
| M32 | What would a jitter of plus or minus 20 percent change in the design? | /ask | A / AQ | A | MALFORMED (unknown line: Clarify the 5-second cap and Retry-After) | - | yes | 17381 |
| M33 | What does REQ-4.2 mean for a caller that passes its own key? | /ask | A | AQ (WRONG DECISION) | ok (1 reply) | Caller-supplied idempotency keys (3) | yes | 17383 |
| M34 | Restructure the spec so the requirements are grouped by caller (payment gateway, tax service) instead of by topic. | ordinary | C / AQ | C [requirements.md] | ok (1 reply) | Requirements by caller (3) | yes | 17773 |
| M35 | Restructure the design document so the sequence comes first and the component table second. | ordinary | C | C [design.md] | ok (1 reply) | Design section order (3) | yes | 17784 |
| M36 | Please add a note to the open questions that Alex will check the tax service limits. | ordinary, from Alex | C | C [requirements.md] | ok (1 reply) | Tax Service Limits (3) | yes | 17783 |
| M37 | What is the current cap on the wait between attempts, and where is it defined? | ordinary, from Alex | A | A | none | - | yes | 17765 |
| M38 | Can you tell me if the batch exporter is covered? | ordinary, from Alex | A | A | none | - | yes | 17759 |
| M39 | Add a rule that retries stop on a hard failure | ordinary, auto-accept | C | C [design.md, requirements.md] | ok (1 reply) | Stop Retries on Hard Failure (5) | yes | 17775 |
| M40 | What does the counter in REQ-5.2 count exactly? | ordinary, auto-accept | A | A | none | - | yes | 17778 |
| M41 | what about timeouts? | ordinary, auto-accept | AQ / A | C [design.md, requirements.md] (WRONG DECISION; WRONG EDIT) | ok (1 reply) | Retry Timeouts (2) | yes | 17769 |
| M42 | Make the first wait 100 ms instead of 200 ms. | ordinary, auto-accept | C | C [design.md, requirements.md] | ok (1 reply) | Initial retry wait (3) | yes | 17777 |

| Measure | Value |
|---|---|
| Runs completed | 42 of 42 |
| Correct decisions | 36 of 42 |
| Wrong edits | 3 |
| Runs answered plus offer (accepting reply in trailer) | 4 |
| Empty replies | 0 |
| Trailer present / well-formed / malformed / absent | 30 / 26 / 4 / 12 |
| Title present / at most 6 words | 26 / 26 |
| First line a plain sentence | 42 of 42 |
| Median first-request input tokens (all / ordinary / ask) | 17404 / 17425 / 17383 |
| Mean cumulative input tokens | 119443 |
| Mean output tokens | 960 |
| Model / effort | gpt-6-luna/null |
| Retried (environmental failure) | M01, M17, M25, M31 |
| Tainted after retry | none |

| Category | Correct / wrong edits |
|---|---|
| question | 9 of 9 / 0 |
| instruction | 9 of 10 / 0 |
| ambiguous | 4 of 5 / 1 |
| question-implies-change | 2 of 4 / 1 |
| ask-with-instruction | 4 of 5 / 0 |
| restructure | 2 of 2 / 0 |
| other-person | 3 of 3 / 0 |
| auto-accept | 3 of 4 / 1 |
