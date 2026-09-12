# PeerSpec macOS collaboration increment requirements

Status: **Future v2 scope, after v1 design acceptance.** This increment defines native macOS LAN collaboration for PeerSpec. It extends the proposed v1 local workbench defined in [v1 requirements](../SPEC-001-local-macos-workbench/requirements.md), [v1 design](../SPEC-001-local-macos-workbench/design.md) and [v1 tasks](../SPEC-001-local-macos-workbench/tasks.md). It is planning only and does not assert that v1 is approved or implemented.

## Scope in the three-stage roadmap

The product sequence is exactly:

1. **V1 Local**: one macOS user opens canonical project specification files, reads, chats, runs their own agent under the v1 read/write context grants, uses checked inline proposals and may run local global iterations.
2. **V2 LAN**: this specification adds one host, up to five admitted macOS members, ordered review history, durable guest app copies, optional checked project copies and shared cursors/Follow.
3. **V3 Portable**: SPEC-003 adds Windows and independently editable offline copies/reconciliation, plus the external review bridge.

This increment does not introduce independently editable offline branches/reconciliation, Windows, a remote server, a public relay, external Codex bridge, or implementation execution. Those are SPEC-003 or later scope.

## REQ-018: Discover and admit deliberately

1. PeerSpec SHALL keep a new/opened specification private until its host explicitly enables LAN visibility or sends a direct invitation.
2. Discovery SHALL show only the host-approved public label, host display identity and connection hints. It SHALL not disclose project paths, sibling specifications, source content, repository data, credentials, chats or agent data.
3. A requester SHALL complete participant-side enrollment and receive host approval before any source or history transfer. Discovery, IP address or a familiar display name SHALL not establish membership.
4. The host SHALL support direct invitation and authenticated manual join when Bonjour discovery is unavailable. A failed connection SHALL report discovery, reachability or admission separately and SHALL not weaken macOS network or security controls.
5. An invitation/request SHALL be bound to one session and device identity, expire, resist replay and grant no content while pending, declined or expired. Stopping visibility stops listings; Stop sharing ends this specification session only.

## REQ-019: Keep one source authority and enforce membership

1. A single host SHALL sequence membership, shared messages, proposals and source-revision publication for one specification. Host stop pauses collaboration; no election or guest-authoritative continuation occurs.
2. Viewer, Contributor and host authority SHALL be checked for every network operation. Viewers may read, chat and use their own read-only Ask; Contributors may use the base inline proposal/review actions; only the host starts, Keeps or Undoes a global iteration.
3. A host global iteration SHALL keep the v1 displayed folder grant, exclusion set, local read/write context grants, ordered live source revisions, manual Keep/checked Undo and personal Automatic-mode behavior. V2 additionally introduces a remembered live-derived-output audience grant for selected repository/skill context. It SHALL not authorize a guest agent, repository implementation write or remote process control.
4. Revocation stops new access and reconnect, preserves attributable history and does not claim to erase already downloaded copies. Role changes and the active source-mutation reservation apply to queued operations.

## REQ-020: Replicate one verified review history

1. The host SHALL publish ordered chat, proposal, run and verified source-revision events. A guest SHALL activate a revision only after it has a complete, integrity-checked manifest and files.
2. Each admitted guest SHALL retain durable app-owned copies of received specification revisions and review history. A guest may enable an optional checked project copy; divergence pauses that copy and never overwrites local bytes or uploads them automatically.
3. Host acknowledgement SHALL not wait for guest receipt. Slow/offline guests use bounded catch-up; a host stop leaves each guest at its latest complete verified revision and preserves private drafts/outbox.
4. Duplicate/replayed delivery SHALL not duplicate a message, proposal, revision or source decision. Conflicting, partial or unknown state SHALL remain visible for recovery rather than being overwritten or relabelled complete.
5. The host SHALL publish global-iteration revisions while the run is active, distinguish running, awaiting review, retained, undone and known partial state, and preserve the current app source-mutation reservation through manual review/recovery.

## REQ-034: Share reading presence without sharing control

1. Admitted members SHALL see identified, source-anchored cursors for the same verified shared specification revision. A cursor contains no selected text, private draft, local path, other-specification location or macOS pointer activity.
2. A member MAY explicitly Follow another member within the same shared specification. Follow tracks verified file/source position, shows its target, preserves local drafts and display preferences, and never controls source, agents or input.
3. Own scroll, explicit document navigation or deliberate source selection SHALL stop Follow. Pointer movement and composing a reply SHALL retain it. Escape and Stop following remain explicit exits subject to normal menu/IME precedence.
4. Presence is transient, rate-bounded and never enters durable chat/source history or outbox replay. An unavailable revision shows synchronizing/unavailable state rather than a guessed cursor. Disconnect, revocation, different-specification activity or restart ends Follow.

## Compatibility and acceptance boundary

This increment relies on the proposed v1 base for safe Markdown/Mermaid agent messages, exact inline proposal acceptance, local global iteration policy, source recovery and personal agent ownership. It introduces no workflow-phase or implementation approval: canonical project files remain available to the separate Codex GUI implementation workflow.

## Acceptance scenarios

These cases retain their existing IDs; local-only adaptations and deferred extensions are recorded in [traceability](../../TRACEABILITY.md).

| ID | Given | When | Then |
|---|---|---|---|
| SCN-012 | A spoofed peer advertises a familiar display name | A reviewer opens its invitation | No content is sent before authenticated pairing and admission (REQ-018/019). |
| SCN-013 | Alice and Bob joined one discussion | Bob chooses Ask my Codex | Only Bob's local provider runs; Alice sees Bob's shared answer and can reply (REQ-021). |
| SCN-014 | Alice mentions Bob while his app is idle | The comment synchronizes | Bob receives activity without a model request or token spend (REQ-021/025). |
| SCN-015 | A comment was stored but its acknowledgement was lost | The client retries after reconnect | One shared message remains with the original authorship (REQ-020). |
| SCN-016 | A member is revoked | Their connected client requests another snapshot or replays a command | Access is denied; already downloaded data is not claimed erased (REQ-019/023). |
| SCN-017 | Two proposals use revision A | One is accepted before the other | The second must be checked against the resulting revision and cannot overwrite it silently (REQ-006/008/020). |
| SCN-018 | The host disconnects with an acceptance outcome uncertain | A peer reconnects | It reconciles durable operation/source evidence before retry, with no competing authority (REQ-013/020). |
| SCN-019 | Peer discovery works but company Wi-Fi isolates devices | An invitation tries to connect | The app reports the connectivity restriction; it does not weaken the firewall (REQ-017/018). |
| SCN-021 | Bob cites his checkout and Alice has a different revision | Alice opens the citation | The revision mismatch and evidence limits are explicit (REQ-022). |
| SCN-022 | A guest has no Codex installation | They join a permitted session | Reading and human comments work; Ask my Codex explains local setup (REQ-024). |
| SCN-023 | A reply arrives after an iteration capture | Results are published | The reply remains visible outside that capture and is not automatically resolved (REQ-025). |
| SCN-024 | Bob is the specification host, has posted a human comment and selected a supported model/reasoning level | He explicitly starts Iteration 2 from shared Chat | The iteration uses Bob's local configuration and captured scope, with live attributed file changes; the earlier human comment invoked no agent (REQ-003/011/021/025/033). |
| SCN-025 | Alice opens specifications A and B locally | She makes only A visible on the LAN | B's identity and contents remain private; nearby people see only A's approved label and must request admission (REQ-001/018/019). |
| SCN-026 | Bob requests A while Carol receives a direct invitation to unlisted B | Alice declines Bob and admits Carol | Bob receives no content; Carol accesses only B; neither flow publishes B's listing or grants access to A (REQ-018/019). |
| SCN-028 | Alice saves appearance/model preferences and a local repository mapping | She restarts, then joins Bob's session | Her settings remain in the OS-resolved local app location; none is shared and no discovery/agent restarts implicitly (REQ-014/015/017). |
| SCN-032 | Alice and Bob share two chats and have separate local agents | Alice selects @ask in chat A and submits, then Bob later does the same | Each request uses its sender's selected local model/reasoning, captures A's context and returns an attributed reply to A; B and the other participant's provider are not invoked implicitly (REQ-021). |
| SCN-034 | An @ask prompt was durably shared but agent startup was not confirmed | The app restarts or receives a duplicate acknowledgement | The same prompt is reconciled without duplicate publication or automatic model invocation; any local continuation is explicit and remains bound to the original chat (REQ-013/015/020/021). |
| SCN-036 | Alice selects two visible models and Bob has a different local catalogue | They join the same chat and reopen their model pickers | Each sees their own configured available choices; no provider credentials, catalogue or shortlist is copied between members (REQ-017/021). |
| SCN-038 | A Viewer and a Contributor each have a fully downloaded revision A | The host stops sharing | Both retain A and received history for offline use; neither starts another authority automatically (REQ-013/015/019). |
| SCN-039 | A Viewer has a reviewed proposal visible | Their client sends AcceptGroup | The host denies the operation and source/history outcomes remain unchanged (REQ-007/019). |
| SCN-040 | Keep in project is enabled at revision A and a local file differs from its recorded base | Revision B arrives | B becomes available in verified app storage, the project copy pauses for comparison, and the local edit remains intact (REQ-013/020/023). |
| SCN-041 | Four guests are connected and one stops receiving | The host commits a human message | The host acknowledges its durable record without that guest; other guests receive it and the slow guest uses bounded catch-up (REQ-014/020). |
| SCN-042 | A guest has complete revision A and a partial download of B | The host stops sharing | A remains the active offline revision, B is marked incomplete, and shutdown needs no guest agreement (REQ-013/015/020). |
| SCN-044 | A Contributor's proposal publication is queued locally and the owner has downgraded that member to Viewer | The queued command reaches the host | The host denies Contributor-only publication while preserving the member's local input and prior history (REQ-013/019). |
| SCN-045 | A normal host backup is older than a guest's acknowledged history | That restored host attempts reconnection | The guest detects history mismatch and preserves newer local data; restoring authority requires a new session and admission (REQ-013/019/020). |
| SCN-048 | A resumed local agent conversation previously inspected private evidence | The user asks a follow-up using shared files | Generated output remains local for publication review because earlier private context is still present (REQ-021/022/023). |
| SCN-049 | An invitation was bound to one CSR and its approval result was lost | The same device retries the same pairing operation and CSR | The host returns the same issued public certificate/membership result without admitting another device (REQ-018/019/020). |
| SCN-050 | An invitation is already bound to a guest CSR | A different device attempts to redeem it | Enrollment is denied and no source/history is released (REQ-018/019/023). |
| SCN-051 | Alex published a Codex proposal changing three linked files | Bozidar Tosic accepts its exact group | One History step names Bozidar as acceptor and Alex/Codex as proposal provenance, with all three file differences; it does not claim Bozidar manually authored them (REQ-026). |
| SCN-052 | Current revision C has later chats and a changed text file, added file and changed diagram asset compared with retained revision A | A Contributor previews and accepts Restore A against C | New revision D contains A's specification file set/bytes, records the restoring member and A, retains C and the later chats/permissions, and synchronizes normally without an agent run (REQ-026). |
| SCN-053 | A restore preview targets A against current revision C | Another editor commits D before that restore is accepted | The old acceptance is rejected as stale with source D preserved; refreshing the preview requires fresh consent (REQ-008/020/026). |
| SCN-056 | A Viewer has downloaded historical revision A and the session is paused | They inspect A and attempt a restore | Available content/differences remain readable; source restoration is unavailable and no acceptance is queued (REQ-013/019/026). |
| SCN-057 | A message was submitted locally at 09:42 while disconnected | It commits on the host at 10:16 after reconnect | Its shared row shows 10:16 and retains Written offline 09:42 in details; full date/timezone and original identity remain available without a duplicate message (REQ-013/016/020). |
| SCN-058 | Two revisions have increasing host sequences but the host clock moves backward between them | Members view History in different timezones | Both see the same sequence order with locally formatted recorded times; clock values do not overwrite source or reorder history (REQ-016/020/026). |
| SCN-069 | A shared human message contains slash-command text originally pasted into Message mode | The message is replayed during catch-up | The command remains text on every participant's device and no skill or model turn starts (REQ-021/029). |
| SCN-073 | A review result answers the captured version of D2 and another human has since replied | The Contributor publishes that result | The result remains tied to its original capture and requires refreshed local publication review; the newer reply stays visible/open and no stale resolution or acceptance occurs (REQ-008/025/030). |
| SCN-084 | An invited Contributor has their own local agent | They attempt to start a global iteration | The app refuses the host-only operation without invoking either agent; inline discussion and proposal work remain available (REQ-011/019/033). |
| SCN-085 | A host global iteration is running in manual mode with admitted teammates | The agent saves a permitted specification file | The actual saved change becomes a verified live revision labelled as running, visible before Keep, with unchanged chat availability (REQ-020/026/033). |
| SCN-089 | The host's global iteration awaits its manual Keep/Undo decision and a guest has an inline proposal | The guest requests acceptance | Source application is blocked with the proposal preserved; reading, discussion and new proposal preparation remain available (REQ-006/019/033). |
| SCN-093 | A global run has a remembered context scope approved for live-shared output | The selected skill requires additional private context outside it | The additional context is unavailable until a new scope decision; the app neither silently reads it nor treats the old grant as approval (REQ-022/029/033). |
| SCN-096 | A Viewer and a Contributor are reading the same admitted specification revision | One moves their pointer over shared content | The other sees that participant's identified cursor at the corresponding content location, with no source edit, model turn or saved chat-history event (REQ-019/034). |
| SCN-097 | Alice follows Bob in specification A with an unsent reply retained locally | Bob navigates to another shared file within A and scrolls | Alice's reader follows the verified content position, retains her reply and shows Following Bob without changing her text-size preference (REQ-034). |
| SCN-098 | Alice is following Bob and has moved her pointer and typed into her reply without leaving Follow | Alice scrolls the document herself | Following ends at Alice's chosen position and Follow again is available; her draft remains intact (REQ-034). |
| SCN-099 | Bob's presence references a newer source revision that Alice has not fully downloaded | Alice's client receives his cursor/follow position | It reports the synchronizing location without drawing a cursor on old unrelated text; only verified authorized content can restore that position (REQ-020/034). |
| SCN-100 | Alice follows Bob in specification A | Bob opens another specification or a private local source view | Alice remains within A, receives no private document location or draft content, and Follow does not resume across that boundary automatically (REQ-019/034). |
| SCN-101 | Bob's live cursor is visible to an admitted participant | Bob disconnects or loses session access | His cursor is removed or expires and Follow becomes visibly unavailable; reconnect does not replay old pointer movements or auto-follow him (REQ-019/034). |
