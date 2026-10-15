import { type KeyboardEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton, InlineNotice, useFocusAfterBusy } from "../../components";
import type { Draft, FollowUp, Message, PersonRef, SubmitReceipt } from "../../generated/bindings";
import { discoverSkills, rankReferences, referenceCandidates } from "../../ipc/composer";
import { AgentRunArea } from "../agent/AgentRunArea";
import { useActivityPresenter } from "../editing/ActivityPresenter";
import { EditingReceipt } from "../editing/EditingReceipt";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
import { ContextMeter } from "../usage/ContextMeter";
import { useAgentRun } from "../agent/useRunData";
import { WorkerRunArea } from "../agent/WorkerRunArea";
import { isActiveStatus } from "../agent/runPresentation";
import { useSpecificationEditing } from "../editing/useEditing";
import { sessionDestination } from "../editing/oneSessionModel";
import { useAgentModels } from "./AgentModels";
import { runAppCommand } from "../../app/appCommands";
import { currentPlatform, shortcutLabel } from "../../theme/platform";
import {
  canSteerNow,
  hasDiscussionTurn,
  isModeChangePending,
  needsAgentSettings,
  placeholderFor,
  sendAdvice,
  steersTurn,
} from "./composerAdvice";
import { presentPerson } from "../collaboration/presenceModel";
import { usePresence } from "../collaboration/usePresence";
import { type Sharing, useSharing } from "../collaboration/useSharing";
import {
  type Addressed,
  chooseAgent,
  agentTokenOwner,
  chooseCommand,
  chooseOtherAgent,
  choosePerson,
  hasAgentToken,
  selectAction,
  toggleTag,
} from "./agentAddressing";
import {
  type AgentAction,
  bringsAgentIn,
  editUnavailableWording,
  isTagStale,
  sendLabel,
  tagOfDraft,
  transcriptEvidence,
} from "./agentTag";
import { AgentTagBar } from "./AgentTagBar";
import { type CompletionItem, addressingSource, commandSource, taggedAgentOf } from "./completion";
import { addressablePeople, useAddressablePeople } from "./addressablePeople";
import { draftOwner } from "./composerSession";
import { ComposerOptions } from "./ComposerOptions";
import { useComposerSession, useComposerSnapshot } from "./ComposerSessions";
import { FollowUpList, useFollowUps } from "./FollowUps";
import { SkillInput } from "./SkillInput";
import type { CatalogCompletionSource } from "./useSkillCompletion";
import { VisibilityChoice } from "./VisibilityChoice";
import { useTypingReport } from "./useTypingReport";

/** The steering shortcut as this platform spells it. */
const steerShortcut = shortcutLabel({ key: "enter" }, currentPlatform);

import "./composer.css";

/**
 * Where a composer is shown; the compact one (the floating comment composer) has tighter spacing,
 * and Home's start composer is a card of its own.
 */
export type ComposerPresentation = "pane" | "inline" | "page" | "start";

/**
 * Alt+1 toggles the agent tag, Alt+2 and Alt+3 choose Ask and Edit and tag the agent if needed, in
 * any composer (SPEC-015 REQ-090.4, SPEC-018 REQ-114.3).
 */
const tagShortcuts: Readonly<Record<string, "toggle" | AgentAction>> = {
  Digit1: "toggle",
  Digit2: "ask",
  Digit3: "edit",
};

const noMessages: ReadonlyArray<Message> = [];
const noPeople: ReadonlyArray<PersonRef> = [];

/**
 * The composer of one discussion or of a new one (`conversations-review.md` §6): the notices, the
 * text input and the control row (the agent tag with Ask / Edit, Refine, the model, its reasoning
 * effort and Send; SPEC-018 §4.1). `transcript` is the posted discussion's loaded messages, from
 * which the tag's dimming and the first-entry token are derived without another read. The
 * session behind it (`ComposerSession`) owns the text, the choices, the saving and the sending;
 * the core's `composer_state` decides whether Send is available. `onPosted` is called once the core
 * recorded a message, with its receipt, so the discussion shown can refresh; an unposted composer
 * becomes its discussion through the window's discussions state, not through this callback.
 */
export function Composer({
  draft,
  presentation,
  onPosted,
  focusRequest = 0,
  placeholder,
  leading,
  transcript,
  sharing,
}: {
  draft: Draft;
  presentation: ComposerPresentation;
  onPosted?: (receipt: SubmitReceipt) => void;
  /** Increases to ask for the focus (a new composer takes it). */
  focusRequest?: number;
  /** Replaces the mode's prompt in the empty input (Home: "Start a discussion…"). */
  placeholder?: string;
  /** A control at the start of the control row (Home: the project the discussion starts in). */
  leading?: ReactNode;
  /** The posted discussion's messages as loaded, in order; none for a new discussion. */
  transcript?: ReadonlyArray<Message> | undefined;
  /** The specification's sharing as the view showing the composer already reads it; read here when absent. */
  sharing?: Sharing | null;
}) {
  const owner = draftOwner(draft);
  // A project discussion has no specification and so no editing state (SPEC-014 project discussions).
  const specificationId = "Specification" in owner ? owner.Specification.specification_id : null;
  const session = useComposerSession(draft);
  const snapshot = useComposerSnapshot(session);
  const models = useAgentModels();
  const activityPresenter = useActivityPresenter();
  const { cache } = useWorkbenchData();
  const [pasteFailure, setPasteFailure] = useState<string | null>(null);
  const conversationId = snapshot.draft.conversation_id;
  const editing = useSpecificationEditing(specificationId);
  const destination =
    snapshot.mode === "comment"
      ? null
      : sessionDestination(editing.activity, conversationId, snapshot.projection.text.trim() !== "");
  const worker = editing.activity?.jobs.find(
    (job) =>
      job.mode === "SingleWorker" && job.conversation_id === conversationId && isActiveStatus(job.run.status),
  );
  // Project-page messages always address the sender's agent (REQ-091.6).
  useEffect(() => {
    if (specificationId === null && snapshot.loaded && snapshot.mode === "comment") session.setMode("ask");
  }, [specificationId, snapshot.loaded, snapshot.mode, session]);
  // Who reads the discussion besides you, from the core (REQ-114.4); only you until it is read.
  const audience = snapshot.state?.audience ?? "Solo";
  // A joined specification's replica names the people a message can address.
  const ownSharing = useSharing(sharing === undefined ? specificationId : null).sharing;
  const shown = sharing === undefined ? ownSharing : sharing;
  const sharingRead = shown?.specificationId === specificationId ? shown : null;
  const tag = tagOfDraft(snapshot.mode, snapshot.untaggedAction, snapshot.requestOwner);
  const messages = transcript ?? noMessages;
  const evidence = useMemo(() => transcriptEvidence(messages), [messages]);
  const stale = isTagStale(tag, audience, evidence, snapshot.tagAcknowledged);
  const agentTokenPresent = hasAgentToken(snapshot.projection);
  const replica = sharingRead?.replica ?? null;
  const peopleShown = useMemo(
    () => (audience === "Shared" ? addressablePeople(messages, replica) : []),
    [audience, messages, replica],
  );
  const { people, failure: peopleFailure } = useAddressablePeople(peopleShown);
  // Other people's agents introduced in the discussion (REQ-115.1), greyed out while their owner is away (REQ-115.6).
  const introducedShown = audience === "Shared" ? snapshot.introducedAgents : noPeople;
  const { people: introducedAgents, failure: agentsFailure } = useAddressablePeople(introducedShown, "agent");
  const presence = usePresence(audience === "Shared" ? specificationId : null);
  const taggedAgent = taggedAgentOf(agentTokenOwner(snapshot.projection));
  const activeRunId = snapshot.activeRunId;
  useTypingReport(specificationId, conversationId, snapshot.projection.text, audience === "Shared");

  useEffect(() => (onPosted === undefined ? undefined : session.handlePosted(onPosted)), [session, onPosted]);

  // The core's answer follows what it depends on: the discussion, the specification’s editing
  // state and sharing, the turn in progress, and the models the provider advertises.
  useEffect(() => {
    session.requestState();
    const refresh = () => {
      session.requestState();
    };
    const unsubscribe = [
      ...(specificationId === null
        ? []
        : [
            cache.subscribe(entityKeys.editing(specificationId), refresh),
            cache.subscribe(entityKeys.sharing(specificationId), refresh),
          ]),
      ...(conversationId === null ? [] : [cache.subscribe(entityKeys.conversation(conversationId), refresh)]),
      ...(activeRunId === null ? [] : [cache.subscribe(entityKeys.run(activeRunId), refresh)]),
    ];
    return () => {
      for (const stop of unsubscribe) stop();
    };
  }, [session, cache, specificationId, conversationId, activeRunId, models.revision]);

  // Leaving the composer saves what the pause had not.
  useEffect(
    () => () => {
      void session.save();
    },
    [session],
  );

  // The discussion’s own newest run, for the run area.
  const { run, failure: runReadFailure } = useAgentRun(snapshot.latestRunId);
  const advice = sendAdvice({ snapshot, discoveringModels: models.discovering });
  const hasText = snapshot.projection.text.trim() !== "";
  const admitting = snapshot.pendingAction?.admitting === true;
  const busy = snapshot.posting || admitting;
  // The discussion’s own turn is in progress, so the composer offers its Stop (the worker has its own).
  const running = snapshot.activeRunId !== null;
  // Sending disables the Send button that had focus, so when the message is recorded (or refused)
  // the input takes focus again, ready for the next message. The same when Stop ends the turn and
  // takes its own button away.
  const [returnedFocus, setReturnedFocus] = useState(0);
  const wasBusy = useRef(false);
  const wasRunning = useRef(false);
  useEffect(() => {
    if (wasBusy.current && !busy) setReturnedFocus((count) => count + 1);
    wasBusy.current = busy;
  }, [busy]);
  useEffect(() => {
    const lost = document.activeElement === null || document.activeElement === document.body;
    if (wasRunning.current && !running && lost) setReturnedFocus((count) => count + 1);
    wasRunning.current = running;
  }, [running]);
  useFocusAfterBusy(snapshot.stopping);
  const refining = snapshot.refinement.kind === "running";
  // The start composer addresses the agent whatever mode the draft saved (SPEC-015 D6): it has no mode control.
  const starting = presentation === "start";
  const showsAgentControls = starting || snapshot.mode !== "comment" || activeRunId !== null;
  // `@` and `/` change the tag; the start composer always addresses the agent and has no tag.
  const sources = useMemo(
    () =>
      starting
        ? []
        : [
            addressingSource(
              people,
              introducedAgents,
              taggedAgent,
              (person) => presentPerson(presence, { isSelf: false, pin: person.pin }) === null,
            ),
            commandSource,
          ],
    [starting, people, introducedAgents, taggedAgent, presence],
  );

  // `#` lists the specification's requirements, headings and files (SPEC-018 §10); a project has none.
  const catalogs = useMemo<CatalogCompletionSource[]>(
    () =>
      specificationId === null
        ? []
        : [
            {
              trigger: "#",
              discover: () =>
                referenceCandidates(specificationId).then((candidates) => ({
                  diagnostic: null,
                  rank: (query) =>
                    rankReferences(candidates, query).then((found) =>
                      found.map((reference) => ({ kind: "reference", reference }) as const),
                    ),
                })),
            },
          ],
    [specificationId],
  );

  // The runs whose notices can change the discussion's context reading, and its selected model's provider.
  const latestRunId = snapshot.latestRunId;
  const meterRuns = useMemo(
    () => [latestRunId, activeRunId].filter((id): id is string => id !== null),
    [latestRunId, activeRunId],
  );
  const selectedProvider =
    snapshot.model?.model.provider ??
    snapshot.state?.selection?.model.provider ??
    models.configuration?.model.provider ??
    null;

  const followUps = useFollowUps(conversationId);
  const steerable = canSteerNow(advice, snapshot, followUps.steerUnavailable);
  // Send keeps the text for the next turn, with Steer now beside it.
  const queues = steersTurn(snapshot) && hasText;

  const send = () => {
    if (!advice.canSend) return;
    if (advice.resume) {
      session.continueConversation();
      return;
    }
    session.acknowledgeTag(evidence.newest);
    void session.submit("default", bringsAgentIn(tag, audience, evidence, agentTokenPresent));
  };
  const steer = () => {
    if (steerable) void session.submit("steer");
  };
  const modeLocked = busy || snapshot.submissionPending;
  // Edit is left out where the core does not offer it; a saved Edit choice stays as it is.
  const editUnavailable = editUnavailableWording(snapshot.state?.agent_mode_unavailable ?? null);
  // A project discussion always addresses your agent (REQ-091.6).
  const removable = specificationId !== null;
  const toggle = () => {
    if (tag.tagged && !removable) return;
    session.address(toggleTag);
    session.acknowledgeTag(evidence.newest);
  };
  const chooseAction = (action: AgentAction) => {
    if (action === "edit" && editUnavailable !== null && tag.action !== "edit") return;
    session.address((state) => selectAction(state, action));
  };
  const switchTagByKey = (event: KeyboardEvent<HTMLElement>) => {
    if (starting || !event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    // The physical digit key: Alt changes the character some layouts produce.
    const shortcut = tagShortcuts[event.code];
    if (shortcut === undefined) return;
    event.preventDefault();
    if (modeLocked) return;
    if (shortcut === "toggle") toggle();
    else chooseAction(shortcut);
  };
  /** A `@` or `/` suggestion chosen for the typed `start..end`; the caret goes after what replaced it. */
  const chooseItem = (item: CompletionItem, start: number, end: number): number | null => {
    const change = (state: Addressed): Addressed => {
      switch (item.kind) {
        case "agent":
          return chooseAgent(state, start, end);
        case "otherAgent":
          return chooseOtherAgent(state, start, end, item.token, item.person);
        case "person":
          return choosePerson(state, start, end, item.token);
        case "command":
          return chooseCommand(state, item.command, start, end);
        case "skill":
        case "reference":
          return state;
      }
    };
    const before = session.getProjection().text.length;
    if (!session.address(change)) return null;
    return end + session.getProjection().text.length - before;
  };
  const editFollowUp = (followUp: FollowUp) => {
    void session.editFollowUp(followUp).then((taken) => {
      if (taken) setReturnedFocus((count) => count + 1);
    });
  };

  return (
    <div className="composer" data-presentation={presentation} onKeyDown={switchTagByKey}>
      {models.failure !== null && <InlineNotice>{models.failure}</InlineNotice>}
      <RecoveryBlockerList
        placement={conversationId === null ? null : { kind: "discussion", id: conversationId }}
      />
      {specificationId !== null && (
        <EditingReceipt
          specificationId={specificationId}
          conversationId={conversationId}
          onEditQueued={(instruction) => {
            void session.restoreQueued(instruction).then(() => {
              setReturnedFocus((count) => count + 1);
            });
          }}
        />
      )}
      <AgentRunArea session={session} snapshot={snapshot} run={run} readFailure={runReadFailure} />
      {snapshot.refinementFailure !== null && (
        <InlineNotice
          title="Couldn’t refine the draft"
          onDismiss={() => {
            session.dismissRefinementFailure();
          }}
        >
          {snapshot.refinementFailure}
        </InlineNotice>
      )}
      {advice.notice !== null && (
        <InlineNotice severity="information">
          {advice.notice}
          {activityPresenter !== null && isModeChangePending(snapshot.state?.send_unavailable ?? null) && (
            <span className="composer-notice-action">
              <Button
                size="small"
                variant="borderless"
                onClick={() => {
                  activityPresenter.show();
                }}
              >
                Show activity
              </Button>
            </span>
          )}
          {needsAgentSettings(snapshot.state?.send_unavailable ?? null) && (
            <span className="composer-notice-action">
              <Button
                size="small"
                variant="borderless"
                title="Open Settings to set up the agent and its default model on the Agent page"
                onClick={() => {
                  runAppCommand("open_settings");
                }}
              >
                Open settings
              </Button>
            </span>
          )}
        </InlineNotice>
      )}
      {snapshot.saveFailure !== null && (
        <InlineNotice title="Not saved">
          {snapshot.saveFailure}
          <span className="composer-notice-action">
            <Button
              size="small"
              onClick={() => {
                session.retrySave();
              }}
            >
              <Icon name="refresh" size={12} />
              Retry save
            </Button>
          </span>
        </InlineNotice>
      )}
      {peopleFailure !== null && <InlineNotice>{peopleFailure}</InlineNotice>}
      {agentsFailure !== null && <InlineNotice>{agentsFailure}</InlineNotice>}
      {(snapshot.failure !== null || pasteFailure !== null) && (
        <InlineNotice
          onDismiss={() => {
            session.dismissFailure();
            setPasteFailure(null);
          }}
        >
          {snapshot.failure ?? pasteFailure}
        </InlineNotice>
      )}
      {followUps.failure !== null && (
        <InlineNotice onDismiss={followUps.dismissFailure}>{followUps.failure}</InlineNotice>
      )}
      <FollowUpList
        followUps={followUps.followUps}
        running={hasDiscussionTurn(snapshot)}
        steerUnavailable={followUps.steerUnavailable}
        busy={followUps.busy || busy}
        onEdit={editFollowUp}
        onSendNow={followUps.sendNow}
        onRemove={followUps.remove}
      />
      <SkillInput
        editor={session}
        projection={snapshot.projection}
        disabled={!snapshot.loaded}
        readOnly={busy}
        label="Message"
        placeholder={placeholder ?? placeholderFor(snapshot.mode, snapshot.state, specificationId === null)}
        catalog={(operationId) => discoverSkills(operationId, owner)}
        focusRequest={focusRequest + returnedFocus}
        onSend={send}
        onSendAlternate={steer}
        onRecall={() => {
          // Up in the empty composer takes the newest follow-up back, as Claude Code does.
          const newest = followUps.followUps.at(-1);
          if (newest === undefined || busy || followUps.busy) return false;
          editFollowUp(newest);
          return true;
        }}
        onEscape={() => {
          // Esc in the empty composer stops the discussion's own turn.
          if (!running || hasText || snapshot.stopping) return false;
          void session.stopRun();
          return true;
        }}
        onFailure={setPasteFailure}
        sources={sources}
        catalogs={catalogs}
        onChooseItem={chooseItem}
      />
      <div className="composer-controls">
        {leading}
        {/* A new discussion of a shared specification chooses who can read it (REQ-116.1). */}
        {snapshot.state?.offers_visibility_choice === true && (
          <VisibilityChoice
            value={snapshot.draft.visibility}
            disabled={modeLocked}
            onChange={(visibility) => {
              void session.setVisibility(visibility);
            }}
          />
        )}
        {!starting && (
          <AgentTagBar
            tag={tag}
            stale={stale}
            disabled={modeLocked}
            editUnavailable={editUnavailable}
            removable={removable}
            onToggle={toggle}
            onAction={chooseAction}
          />
        )}
        {/* The controls at the end wrap below the others as one group when the panel is narrow. */}
        <span className="composer-controls-end">
          {refining && (
            <>
              <span className="composer-progress" role="status" aria-label="Refining prompt" />
              <IconButton
                size="small"
                variant="borderless"
                label="Cancel prompt refinement"
                title="Cancel prompt refinement and keep the draft"
                icon={<Icon name="close" size={12} />}
                onClick={() => {
                  session.cancelRefinement();
                }}
              />
            </>
          )}
          {snapshot.refinement.kind === "done" && (
            <IconButton
              size="small"
              variant="borderless"
              label="Undo refinement"
              disabled={busy}
              icon={<Icon name="reopen" size={12} />}
              onClick={() => {
                session.undoRefinement();
              }}
            />
          )}
          {/* While the turn is running a message waits for it (Queue) or steers it now (Steer). */}
          {destination !== null && (
            <span className="composer-session-destination" role="status" title={destination}>
              {destination}
            </span>
          )}
          {conversationId !== null && showsAgentControls && (
            <ContextMeter
              conversationId={conversationId}
              runIds={meterRuns}
              fallbackProvider={selectedProvider}
            />
          )}
          <ComposerOptions
            session={session}
            agentControls={showsAgentControls}
            hasText={hasText}
            busy={busy}
          />
          {queues && (
            <Button
              size="small"
              variant="borderless"
              title={followUps.steerUnavailable ?? `Send into the running turn now (${steerShortcut})`}
              disabled={!steerable}
              onClick={steer}
            >
              Steer now
            </Button>
          )}
          {/* While the turn is running Stop sits beside Send, which queues or steers a follow-up. */}
          {running && (
            <Button
              size="small"
              title="Stop the active agent turn (Esc)"
              disabled={snapshot.stopping}
              onClick={() => {
                void session.stopRun();
              }}
            >
              Stop
            </Button>
          )}
          {advice.resume ? (
            <IconButton
              variant="prominent"
              size="small"
              label="Continue conversation"
              title={`${advice.help} (Enter)`}
              icon={<span className="agent-play-glyph" />}
              disabled={!advice.canSend}
              onClick={send}
            />
          ) : (
            // The words follow the tag, dimmed or not (REQ-114.7a); the start composer always addresses the
            // agent. Queueing behind a turn is in the tooltip.
            <Button
              variant="prominent"
              size="small"
              title={`${advice.help} (Enter); Shift+Enter adds a line`}
              disabled={!advice.canSend}
              onClick={send}
            >
              {sendLabel(starting ? { ...tag, tagged: true } : tag, conversationId === null)}
            </Button>
          )}
        </span>
      </div>
      {worker !== undefined && <WorkerRunArea runId={worker.run.run_id} />}
    </div>
  );
}
