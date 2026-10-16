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
  keyHints,
  needsAgentSettings,
  placeholderFor,
  sendAdvice,
  steersTurn,
} from "./composerAdvice";
import { personColorOf } from "../collaboration/personColor";
import { presentPerson } from "../collaboration/presenceModel";
import { usePresenceReading } from "../collaboration/usePresence";
import { type Sharing, useOwnKeyPin, useSharing } from "../collaboration/useSharing";
import {
  type Addressed,
  chooseAgent,
  chooseCommand,
  chooseOtherAgent,
  choosePerson,
  toggleChat,
} from "./agentAddressing";
import {
  type AgentOwner,
  chat,
  ownAgent,
  ownerOf,
  recipientChoices,
  recipientName,
  recipientUnavailable,
  switchToChatOffer,
} from "./recipient";
import { ToChip } from "./ToChip";
import { type CompletionItem, addressingSource, commandSource } from "./completion";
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
/**
 * The To chip's Chat and your agent switch as this platform spells it: Alt+1 alone (the handler
 * refuses Ctrl and Command), so not `shortcutLabel`, which adds the platform's primary modifier.
 */
const toggleShortcut = currentPlatform === "macos" ? "⌥1" : "Alt+1";

import "./composer.css";

/**
 * Where a composer is shown; the compact one (the floating comment composer) has tighter spacing,
 * and Home's start composer is a card of its own.
 */
export type ComposerPresentation = "pane" | "inline" | "page" | "start";

const noMessages: ReadonlyArray<Message> = [];
const self: PersonRef = { id: "self", label: "", is_self: true, pin: null };

/**
 * The composer of one discussion or of a new one (`conversations-review.md` §6): the notices, the
 * text input with its key hints, and the control row (the To chip, the model, its reasoning effort
 * and Send; SPEC-020 D1). `transcript` is the posted discussion's loaded messages, from which the
 * people the To chip offers are read without another read. The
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
    snapshot.to.kind !== "own_agent"
      ? null
      : sessionDestination(editing.activity, conversationId, snapshot.projection.text.trim() !== "");
  const worker = editing.activity?.jobs.find(
    (job) =>
      job.mode === "SingleWorker" && job.conversation_id === conversationId && isActiveStatus(job.run.status),
  );
  // Project-page messages always go to the sender's agent (REQ-091.6).
  const toKind = snapshot.to.kind;
  useEffect(() => {
    if (specificationId === null && snapshot.loaded && toKind !== "own_agent") session.setTo(ownAgent);
  }, [specificationId, snapshot.loaded, toKind, session]);
  // Who reads the discussion besides you, from the core (REQ-114.4); only you until it is read.
  const audience = snapshot.state?.audience ?? "Solo";
  // A joined specification's replica names the people a message can address.
  const ownSharing = useSharing(sharing === undefined ? specificationId : null).sharing;
  const shown = sharing === undefined ? ownSharing : sharing;
  const sharingRead = shown?.specificationId === specificationId ? shown : null;
  const messages = transcript ?? noMessages;
  const replica = sharingRead?.replica ?? null;
  const introduced = snapshot.introducedAgents;
  const peopleShown = useMemo(
    () =>
      audience === "Shared"
        ? addressablePeople([...messages, ...introduced.map((person) => ({ person }))], replica)
        : [],
    [audience, messages, introduced, replica],
  );
  const { people, failure: peopleFailure } = useAddressablePeople(peopleShown);
  const presenceReading = usePresenceReading(audience === "Shared" ? specificationId : null);
  const presence = presenceReading?.presence ?? null;
  // Every other person's agent, with what keeps it out of reach now (REQ-128.5).
  const owners = useMemo<AgentOwner[]>(
    () =>
      peopleShown.map((person) => ({
        person,
        introduced: introduced.some((agent) => agent.id === person.id),
        offline: presentPerson(presence, { isSelf: false, pin: person.pin }) === null,
      })),
    [peopleShown, introduced, presence],
  );
  const toName = recipientName(snapshot.to, owners, audience);
  const unreachable = recipientUnavailable(snapshot.to, owners, audience);
  const ownPin = useOwnKeyPin();
  const toOwner = ownerOf(snapshot.to, owners)?.person ?? null;
  const tint =
    snapshot.to.kind === "own_agent"
      ? personColorOf(self, ownPin)
      : toOwner === null
        ? null
        : personColorOf(toOwner, ownPin);
  // D10: a discussion that opens with To on another person's agent out of reach moves to your
  // agent and says why, once the discussion, its agents and presence have been read.
  const judgedOpening = useRef(false);
  const opened =
    snapshot.loaded && snapshot.state !== null && (audience !== "Shared" || presenceReading !== null);
  useEffect(() => {
    if (!opened || judgedOpening.current) return;
    judgedOpening.current = true;
    if (unreachable !== null) session.fallBackToOwnAgent(`${unreachable} · switched to your agent`);
  }, [opened, unreachable, session]);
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
  const advice = sendAdvice({
    snapshot,
    discoveringModels: models.discovering,
    recipientUnavailable: unreachable,
  });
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
  // The start composer goes to the agent whatever the draft saved (SPEC-015 D6): it has no To chip.
  const starting = presentation === "start";
  const showsAgentControls = starting || snapshot.to.kind === "own_agent" || activeRunId !== null;
  // `@` and `/` set To; the start composer always goes to the agent and has no To chip.
  const sources = useMemo(
    () => (starting ? [] : [addressingSource(people, owners, snapshot.to), commandSource]),
    [starting, people, owners, snapshot.to],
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
    void session.submit("default");
  };
  const steer = () => {
    if (steerable) void session.submit("steer");
  };
  const modeLocked = busy || snapshot.submissionPending;
  // A project discussion always goes to your agent (REQ-091.6).
  const inProject = specificationId === null;
  const choices = recipientChoices(audience, owners, inProject);
  // SCN-393: another person wrote after your last message to your agent; To stays, with one quiet
  // way back to Chat until it is used, dismissed or you send again.
  const switchOffer = starting ? null : switchToChatOffer(snapshot.to, audience, messages);
  const [dismissedOffer, setDismissedOffer] = useState<string | null>(null);
  const offersChat = switchOffer !== null && switchOffer !== dismissedOffer;
  // Alt+1 switches between Chat and your agent in any composer (SPEC-020 D2).
  const switchToByKey = (event: KeyboardEvent<HTMLElement>) => {
    if (starting || inProject || !event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    // The physical digit key: Alt changes the character some layouts produce.
    if (event.code !== "Digit1") return;
    event.preventDefault();
    if (!modeLocked) session.address(toggleChat);
  };
  // The key hints show while the empty field has the focus (D1).
  const [fieldFocused, setFieldFocused] = useState(false);
  const isField = (target: EventTarget) =>
    target instanceof HTMLElement && target.classList.contains("composer-input");
  const hints =
    !starting && fieldFocused && !hasText
      ? keyHints(snapshot, advice, { steer: steerShortcut, toggle: toggleShortcut }, inProject)
      : [];
  /** A `@` or `/` suggestion chosen for the typed `start..end`; the caret goes after what replaced it. */
  const chooseItem = (item: CompletionItem, start: number, end: number): number | null => {
    const change = (state: Addressed): Addressed => {
      switch (item.kind) {
        case "agent":
          return chooseAgent(state, start, end);
        case "otherAgent":
          return chooseOtherAgent(state, start, end, item.person);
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
    <div
      className="composer"
      data-presentation={presentation}
      onKeyDown={switchToByKey}
      onFocus={(event) => {
        if (isField(event.target)) setFieldFocused(true);
      }}
      onBlur={(event) => {
        if (isField(event.target)) setFieldFocused(false);
      }}
    >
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
        placeholder={placeholder ?? placeholderFor(snapshot, toName)}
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
      {hints.length > 0 && (
        <p className="composer-key-hints" aria-hidden="true">
          {hints.map((hint) => (
            <span key={hint.keys}>
              <kbd>{hint.keys}</kbd> {hint.action}
            </span>
          ))}
        </p>
      )}
      {snapshot.toNotice !== null && (
        <p className="composer-to-notice" role="status">
          {snapshot.toNotice}
        </p>
      )}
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
          <ToChip
            to={snapshot.to}
            name={toName}
            choices={choices}
            tint={tint}
            answerOnly={snapshot.answerOnly}
            disabled={modeLocked}
            onChoose={(to) => {
              session.setTo(to);
            }}
            onAnswerOnly={(answerOnly) => {
              session.setAnswerOnly(answerOnly);
            }}
          />
        )}
        {offersChat && (
          <span className="composer-switch-offer">
            <Button
              size="small"
              variant="borderless"
              disabled={modeLocked}
              onClick={() => {
                session.setTo(chat);
              }}
            >
              Switch to Chat
            </Button>
            <IconButton
              size="small"
              variant="borderless"
              label="Dismiss"
              title="Keep sending to your agent"
              icon={<Icon name="close" size={10} />}
              onClick={() => {
                setDismissedOffer(switchOffer);
              }}
            />
          </span>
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
            // Play (D4): your agent responds to what was written since its last turn.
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
            // An icon-only Send; what it does for To, and queueing behind a turn, is in the tooltip.
            <IconButton
              variant="prominent"
              size="small"
              label="Send"
              title={`${advice.help} (Enter); Shift+Enter adds a line`}
              icon={<Icon name="send" size={12} />}
              disabled={!advice.canSend}
              onClick={send}
            />
          )}
        </span>
      </div>
      {worker !== undefined && <WorkerRunArea runId={worker.run.run_id} />}
    </div>
  );
}
