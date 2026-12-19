# SDD specification lifecycle

## State file

For new changes write a file named `.state` in the change directory. Its complete content is one lowercase token, UTF-8 without BOM, quotation marks or trailing newline. It identifies the current gate. The existence of a later draft, a checked task or an APK does not grant approval. Use stable local sequence IDs when the repository uses them; a numbered draft does not need an external ticket. Repository-specific approvals still apply.

| Token | Work and authority to leave the phase |
|---|---|
| `requirements` | Initial state. Capture outcomes, boundaries and acceptance examples. Move to `design` after the owner accepts the requirements. |
| `design` | Resolve the design and UI decisions against the approved requirements. Move to `tasks` after the owner accepts one approach. |
| `tasks` | Break the approved work into verifiable tasks and record dependencies. On authorization to implement the agreed plan, move to `implementing` as work begins. |
| `implementing` | Track execution, evidence, failures and outstanding checks. Stay here if blocked or partially shipped. Before sealing, review delivered behavior against requirements, resolve discrepancies, run required tests, record evidence and any required owner acceptance. |
| `implemented` | Terminal historical record. The authorized implementer or finalizer writes this token last, once completion is supported by evidence. |

Read the marker before work and again before changing it. Record approvals and actual completion evidence in the change's existing tasks, decisions or review record, including who approved, when, and checks or commits where available. Update the marker last. In read-only or review-only operations report discrepancies instead of repairing them. For an old change with no marker, preserve its existing workflow. On authorized migration establish state from approval and implementation evidence. An unknown or malformed marker needs reconciliation before mutation. Do not auto-promote based on filenames.

A request for a batch of review drafts may include candidate design and clickable UI options at `requirements`. Label these drafts in each file. Reread requirements before drafting dependent material. Task planning for execution follows approval of the selected design. On a material revision during open work, identify invalidated approvals and return to the earliest affected gate before proceeding. Review, analysis, interruption and archiving are activities, not extra phase values.

## Historical records

Freeze the meaning of all artifacts at `implemented`, including requirements, decisions, prototypes and recorded evidence. This is a workflow policy, not an OS read-only bit. Explicit typo, spelling, formatting or link repairs are allowed if behavior, examples, decisions and evidence keep the same meaning. No implementation/refinement/sync/cleanup command may silently reopen the record. If a later decision changes even one behavior, create a new ID at `requirements`. In the successor record `Supersedes: <old ID>#<requirement or decision>`, the old rule, the replacement and the reason. Leave the predecessor and its marker untouched. Resolve historical conflicts using implemented successors; a draft does not change current behavior. Archive in place by default. If later promoting a decision, keep the frozen original and record the reference in the new/global decision or an external index.

## Requirements phase

Describe the user, the meaningful outcome, in-scope operations, explicitly deferred adjacent responsibilities, observable rules, acceptance examples with inputs and results, and unresolved choices. Give requirements stable IDs. Distinguish unknown data from valid zero or empty values.

## Analysis phase

When investigation changes a decision, separate observations and evidence from assumptions. Document constraints, feasibility, competing approaches and the evidence still needed. Optional analysis does not advance the gate.

## Design phase

Explain ownership, input and output contracts, state changes, persistence, concurrency and error recovery where they matter. Map them to requirement IDs. For UI, describe navigation, meaningful empty/error/success states, accessibility and an inspectable prototype. Identify any unselected alternative with the trade-off. Read the approved requirements when selecting a design.

## Tasks phase

Reread the approved requirements and selected design. Order concrete implementation slices by dependency, name the owner/component, link requirements and specify a reproducible check for each. Track release, migration and failure cases when applicable.

## Implementation phase

Check the controlling state and authorizations. Mark tasks complete only after implementation and checks. Resolve required evidence and reviews before sealing. An implementation report describes work actually performed. Never populate it with projected results.