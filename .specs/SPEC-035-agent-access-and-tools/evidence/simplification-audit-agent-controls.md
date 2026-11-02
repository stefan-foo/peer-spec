# Simplification audit: agent, composer and Settings (2026-11-02)

A read-only audit by a Sonnet subagent. Paths are relative to `desktop/src/features`. The findings are listed with the most
valuable first.

1. **Composer placeholder is a how-to line** (`composer/composerAdvice.ts:27-63`, for example "Enter to queue a follow-up ·
   Ctrl+Enter to steer…"). Replace it with "Message", or with "Note" when the message goes to the people in the discussion.
   The key hints stay in Send's tooltip.
2. **Composer row clutter.**
   - Delete the approvals lock chip; Access replaces it.
   - Delete the "One session · 2nd in line" label (`Composer.tsx:723`, `oneSessionModel.ts:28-45`).
3. **The Agent settings page is mostly deletable** (`settings/AgentEditsSettings.tsx`).
   - Auto-accept goes into Access.
   - "Conflict handling" (three options): pick review and drop the row.
   - "Agent mode for new specifications": drop it.
   - The remaining "Let others talk to my agent" moves to Collaboration, and the Agent page is deleted. *Needs the owner.*
4. **Agent mode (Parallel / Sequential / One session) is over-exposed** (`DiscussionsPanel.tsx:226`, `OneSessionStrip.tsx:95-99`,
   descriptions in `editing/editingModel.ts:27-42`).
   - Keep it in one place, without descriptions.
   - Drop the strip submenus. *Needs the owner.*
5. **Every Settings section has a subtitle** (`settings/SettingsSection.tsx:40`; for example "How agent changes are approved
   and applied."). Remove the `description` prop.
6. **Settings captions and empty-state coaching** to delete:
   - `ModelsPage.tsx:177-179`
   - `ModelVisibilitySettings.tsx:136`
   - `ProtectionStatus.tsx:126, 140, 145`
   - in `ProvidersPage.tsx`: "No provider is on…" and "The providers have not been checked yet."
7. **Paragraph-length info icons** everywhere (approval, default mode, conflict, talk policy, models, MCP, plugins, skills,
   web access, cost, protection). Keep tooltips only where an action is risky.
8. **The provider details panel is a diagnostics console** (`ProviderDetails.tsx`, `ProviderProgram.tsx`,
   `ProviderProtection.tsx`, `ProtectionStatus.tsx`, `ContainmentMatrix.tsx`).
   - A row shows the name, state, sign-in and a Use switch, and the program is detected automatically.
   - Integration switches go behind "More".
   - Protection moves out of the normal view, since it is verified when a turn starts.
   - Remove the Approvals and Claude commands rows.
9. **The Models page duplicates the composer picker.**
   - Keep one "Default model and reasoning" row; the refiner and diagram repair follow it.
   - Put the visibility matrix behind "Manage models…".
   - Drop the "Updated …" caption and the table header.
10. **The Prompts page**, with editor, preview and dirty guard (`PromptsSettings.tsx`).
    - Remove "Preview sample".
    - Move editing to an "Edit prompts…" dialog.
11. **Transcript failure row.**
    - Offer only Retry and Dismiss; "Start new session" appears only when the context is refused, and "Open settings" only
      for a provider setup failure.
    - Delete the `AgentRunArea.tsx:80-90` status line, which duplicates "Cooking…".
    - Delete "Nothing needs your attention" in `AgentStatus.tsx:164`.
12. **Request cards and the remaining composer chrome.**
    - `AgentRequestActions.tsx` duplicates Steer.
    - Move the "Always allow X" split menu (`AgentRequestCard.tsx:60-83`) to a per-person setting.
    - Make the `toNotice` "… switched to your agent" (`Composer.tsx:566-569`) silent.
    - Remove the ModeChangePending notice (`composerAdvice.ts:92`).

**To delete for Access:**

- `ApprovalsRow.tsx`, `ComposerApprovals.tsx`, `ApprovalModeIcon.tsx`
- `ClaudeCommandsRow.tsx`, `claudeCommands.ts`
- `approvals.css`, `useProviderApprovals.ts`
- `autoAcceptActions` in `agentModeMenu.ts`
- the Auto-accept row
- `approvalModeActions`
