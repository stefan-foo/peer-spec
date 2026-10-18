# SPEC-023 — Agent providers as plugins (ACP)

Status: **Draft (2026-10-18). Not authorized; nothing built.** D1–D9 come from the user's review on 2026-10-18 (in
the SPEC-021 session); Q1–Q5 are answered. Next: design and tasks. Not first in line: GitLab review (SPEC-017) is the first
extension (SPEC-022 D5). Design notes and code-size estimates: [design.md](design.md). Research:
[SPEC-021 evidence/research.md](../SPEC-021-provider-settings/evidence/research.md) §3–4.

## Outcome and scope

Any agent program that speaks the Agent Client Protocol (ACP) can be added to Peer Spec as a provider, without
provider-specific code in Peer Spec: OpenCode, Goose, Gemini CLI and about 40 others, and through them local models
such as Ollama. Added providers appear on Providers, their models and reasoning levels on Models and in the model
menu, like Codex and Claude Code, with whatever features they can support shown honestly.

In scope: one generic ACP adapter in the core, Peer Spec extension methods for what ACP lacks, adding a provider (a
command, a SPEC-022 extension, or an ACP registry entry), sign-in through ACP's methods, protection for added
providers, and how missing capabilities are shown.

Out of scope: Codex and Claude Code (built in, native adapters; SPEC-021), Peer Spec calling model APIs directly, the
plugin host and Extensions page (SPEC-022).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| SPEC-021 | Provides the common provider status shape (D8), id-keyed settings and model references, and interfaces that list what the core reports (REQ-143). Added providers use the same Providers and Models pages. |
| SPEC-022 | An ACP agent is a program plugin; official provider extensions install through its host and appear on its Extensions page. |
| SPEC-008 / SPEC-016 | Containment and the private agent workspace: added providers run in the private copy; their protection is D3. |

## Decisions

### Recorded with the user (2026-10-18)

| ID | Decision |
|---|---|
| D1 | Added providers speak **standard ACP**, so existing ACP agents work without a Peer Spec-specific plugin. Peer Spec defines optional **extension methods** (usage limits, protection facts, the proposal contract) that official provider extensions implement; agents without them still work with fewer features shown. |
| D2 | Codex and Claude Code stay built in. Only additional providers are plugins. |
| D3 | **Protection for added providers:** on macOS each added agent runs inside a Seatbelt sandbox limited to its private copy (and what it needs to start); where no OS sandbox is available (Windows today) it runs unconfined and is labelled **"Less protected"** on its Providers row and in its Protection. Peer Spec also answers the agent's ACP permission requests deny-by-default within that sandbox. The user can still use a less protected provider. |
| D4 | Local models arrive through an agent that supports them (for example OpenCode or Goose with Ollama), not through Peer Spec calling model APIs. |

| D5 | (Q1) Official provider extensions implement the **proposal contract and protection facts** first; usage limits and steering later. |
| D6 | (Q2) Agents can be added from the **public ACP registry from the first version**, as well as by command line or as a SPEC-022 extension; the install command is always shown and confirmed before it runs. |
| D7 | (Q3) An agent's sign-in command is shown **to copy** by default; "Open terminal" only for agents whose own terms allow apps to start their login. |
| D8 | (Q4) Added agents edit their **private copy only**, exactly like Codex and Claude Code (SPEC-016): proposals come from the copy's bytes; Peer Spec does not serve file access over ACP. One mechanism for every provider. |
| D9 | (Q5) Options an agent reports beyond model, reasoning level and mode appear as a **plain list in its Providers details**, with no layout per agent. |

### Open questions (answered 2026-10-18 by D5–D9, kept for the record)

| ID | Question | Proposed answer |
|---|---|---|
| Q1 | Which Peer Spec extension methods first: usage limits, protection facts, the structured proposal contract, steering? | Proposal contract and protection facts first (they decide whether review and the sandbox work); limits and steering later. |
| Q2 | Use the public ACP registry for one-click install, or only commands and SPEC-022 extensions? | Commands and extensions first; the registry later, always showing the install command for confirmation. |
| Q3 | Sign-in: ACP `terminal` sign-in runs the agent's login interactively. Open a terminal for it, or show the command to copy (as SPEC-021 does for Claude Code)? | Show and copy by default; "Open terminal" only for agents whose own terms allow it. |
| Q4 | How do agents that edit files themselves fit review? ACP lets the client serve file reads and writes; agents may also write directly in the private copy. | Serve file access through Peer Spec where the agent supports it; otherwise derive proposals from the private copy's bytes as SPEC-016 does. Either way changes reach the specification only through review. |
| Q5 | Settings an agent reports as config options beyond model, level and mode: show them generically in its details? | Yes, as a plain list of the agent's options in its Providers details, with no Peer Spec-specific layout per agent. |

## Requirements

### REQ-147: Adding a provider

1. A user SHALL be able to add a provider from a command (program, arguments, environment, display name), an
   installed SPEC-022 extension or the public ACP registry (install command shown and confirmed); it SHALL then appear on Providers with the common status (SPEC-021 REQ-139).
2. Models, reasoning levels and modes SHALL come from what the agent reports and SHALL be rebuilt on every change it
   reports; nothing about an added agent's models SHALL be hard-coded.

### REQ-148: Capabilities and protection

1. A capability the agent does not offer (limits, steering, compaction, protection facts) SHALL be shown as not
   offered, never as working.
2. Protection SHALL follow D3; the label SHALL be derived from what the core established on this computer.
3. Changes by an added provider SHALL reach the specification only through proposals and review, as for built-in
   providers.

## Scenarios

| ID | Scenario |
|---|---|
| SCN-415 | Adding OpenCode by its ACP command shows it on Providers as "Ready"; its Ollama models appear on Models and in the model menu under an "OpenCode" heading. |
| SCN-416 | On Windows an added agent's row reads "Less protected"; on macOS it runs in a Seatbelt sandbox and the row does not. |
| SCN-417 | An agent without usage reporting shows "Not offered by this agent" where limits would be. |
