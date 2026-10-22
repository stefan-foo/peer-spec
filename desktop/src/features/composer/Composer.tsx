import {
  type ChangeEvent,
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton, InlineNotice, useFocusAfterBusy } from "../../components";
import type { Draft, FollowUp, SubmitReceipt } from "../../generated/bindings";
import { discoverSkills, rankReferences, referenceCandidates } from "../../ipc/composer";
import { AgentRunArea } from "../agent/AgentRunArea";
import { useActivityPresenter } from "../editing/ActivityPresenter";
import { EditingReceipt } from "../editing/EditingReceipt";
import { receiptJobOf } from "../editing/editingModel";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
import { ContextMeter } from "../usage/ContextMeter";
import { useAgentRun } from "../agent/useRunData";
import { WorkerRunArea } from "../agent/WorkerRunArea";
import { isActiveStatus } from "../agent/runPresentation";
import { useSpecificationEditing } from "../editing/useEditing";
import { sessionDestination } from "../editing/oneSessionModel";
import { agentModelKey, modelKey } from "../settings/agentChoice";
import { useAgentModels } from "./AgentModels";
import { runAppCommand } from "../../app/appCommands";
import { currentPlatform, shortcutLabel } from "../../theme/platform";
import {
  canSteerNow,
  contextChangeNotice,
  hasContent,
  hasDiscussionTurn,
  holdsImage,
  imagesUnreadable,
  isModeChangePending,
  needsAgentSettings,
  placeholderFor,
  sendAdvice,
  steerAttachmentsNote,
  steersTurn,
} from "./composerAdvice";
import { personColor, personColorOf } from "../collaboration/personColor";
import { useOwnKeyPin } from "../collaboration/useSharing";
import {
  type Addressed,
  chooseAgent,
  chooseCommand,
  chooseOtherAgent,
  choosePerson,
  toggleChat,
} from "./agentAddressing";
import { ownAgent, ownerOf, recipientChoices, recipientName, recipientUnavailableText } from "./recipient";
import { ToChip } from "./ToChip";
import { type CompletionItem, addressingSource, commandSource } from "./completion";
import { useAddressablePeople } from "./addressablePeople";
import { ComposerAttachments } from "./ComposerAttachments";
import { attachmentsUnavailableText, draftOwner } from "./composerSession";
import { ComposerOptions } from "./ComposerOptions";
import { useComposerSession, useComposerSnapshot } from "./ComposerSessions";
import { FollowUpList, useFollowUps } from "./FollowUps";
import { SkillInput } from "./SkillInput";
import type { CatalogCompletionSource } from "./useSkillCompletion";
import { VisibilityChoice } from "./VisibilityChoice";
import { useAttachmentDrop } from "./useAttachmentDrop";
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
 * The composer of one discussion or of a new one (`conversations-review.md` §6): the notices, the
 * text input, whose placeholder says what the next message does, and the control row (the To
 * chip, the model, its reasoning effort and Send; SPEC-020 D1). The other people's agents To
 * offers, and why one cannot take a message, are the core's answer (`composer_state`). The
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
  suggestedPrompt = null,
  leading,
}: {
  draft: Draft;
  presentation: ComposerPresentation;
  onPosted?: (receipt: SubmitReceipt) => void;
  /** Increases to ask for the focus (a new composer takes it). */
  focusRequest?: number;
  /** Replaces the mode's prompt in the empty input (Home: "Start a discussion…"). */
  placeholder?: string;
  /** The latest own-agent answer's first suggested reply, accepted into an empty draft with Tab. */
  suggestedPrompt?: string | null;
  /** A control at the start of the control row (Home: the project the discussion starts in). */
  leading?: ReactNode;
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
  const newestReceipt = receiptJobOf(editing.activity, conversationId);
  // A request that changed nothing has nothing to report or retry.
  const receiptJob = newestReceipt?.state === "NoChanges" && !newestReceipt.can_retry ? null : newestReceipt;
  const destination =
    snapshot.to.kind !== "own_agent"
      ? null
      : sessionDestination(editing.activity, conversationId, hasContent(snapshot));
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
  // Every other person's agent the core offers, with why it cannot take a message (REQ-128.5).
  const agents = snapshot.agents;
  const peopleShown = useMemo(() => agents.map((agent) => agent.person), [agents]);
  const { people, failure: peopleFailure } = useAddressablePeople(peopleShown);
  const toName = recipientName(snapshot.to, agents, audience);
  const ownPin = useOwnKeyPin();
  const toOwner = ownerOf(snapshot.to, agents);
  const tint =
    snapshot.to.kind === "own_agent"
      ? personColor(ownPin ?? "self")
      : toOwner === null
        ? null
        : personColorOf(toOwner, ownPin);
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
      ...(specificationId === null || audience !== "Shared"
        ? []
        : [cache.subscribe(entityKeys.presence(specificationId), refresh)]),
      ...(conversationId === null ? [] : [cache.subscribe(entityKeys.conversation(conversationId), refresh)]),
      ...(activeRunId === null ? [] : [cache.subscribe(entityKeys.run(activeRunId), refresh)]),
    ];
    return () => {
      for (const stop of unsubscribe) stop();
    };
  }, [session, cache, specificationId, conversationId, activeRunId, models.revision, audience]);

  // Leaving the composer saves what the pause had not.
  useEffect(
    () => () => {
      void session.save();
    },
    [session],
  );

  // The discussion’s own newest run, for the run area.
  const { run, failure: runReadFailure } = useAgentRun(snapshot.latestRunId);
  // The selected model, as the core's answer or the choices name it; it words what the model cannot read.
  const chosenModel =
    snapshot.state?.selection?.model ?? snapshot.model?.model ?? models.configuration?.model ?? null;
  const modelName =
    (chosenModel === null
      ? undefined
      : models.pickable?.models.find((model) => agentModelKey(model) === modelKey(chosenModel))
          ?.display_name) ??
    chosenModel?.model_id ??
    "The selected model";
  const advice = sendAdvice({ snapshot, discoveringModels: models.discovering, modelName });
  const hasText = snapshot.projection.text.trim() !== "";
  // Text or attachments: a message of only attachments can be sent.
  const hasMessage = hasContent(snapshot);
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
    () => (starting ? [] : [addressingSource(people, agents, snapshot.to), commandSource]),
    [starting, people, agents, snapshot.to],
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
  const queues = steersTurn(snapshot) && hasMessage;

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
  // The paperclip, the drop target and the pasted files; why they are unavailable is the core's answer.
  const attachmentsBlock =
    snapshot.state?.attachments_unavailable != null
      ? attachmentsUnavailableText
      : snapshot.state?.attachments.images === "Unsupported" &&
          snapshot.state.attachments.files === "Unsupported"
        ? `${modelName} can’t take attachments`
        : null;
  const box = useRef<HTMLDivElement>(null);
  const picker = useRef<HTMLInputElement>(null);
  const addDropped = useCallback(
    (files: File[]) => {
      session.addAttachments(files, false);
    },
    [session],
  );
  const drop = useAttachmentDrop(box, attachmentsBlock === null && !modeLocked, addDropped);
  const addPicked = (event: ChangeEvent<HTMLInputElement>) => {
    session.addAttachments(Array.from(event.target.files ?? []), false);
    // The same file can be chosen again.
    event.target.value = "";
  };
  // A project discussion always goes to your agent (REQ-091.6).
  const inProject = specificationId === null;
  const choices = recipientChoices(audience, agents, inProject);
  // Alt+1 switches between Chat and your agent in any composer (SPEC-020 D2).
  const switchToByKey = (event: KeyboardEvent<HTMLElement>) => {
    if (starting || inProject || !event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    // The physical digit key: Alt changes the character some layouts produce.
    if (event.code !== "Digit1") return;
    event.preventDefault();
    if (!modeLocked) session.address(toggleChat);
  };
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
    <div className="composer" data-presentation={presentation} onKeyDown={switchToByKey}>
      {models.failure !== null && <InlineNotice>{models.failure}</InlineNotice>}
      <RecoveryBlockerList
        placement={conversationId === null ? null : { kind: "discussion", id: conversationId }}
      />
      {specificationId !== null && (
        <EditingReceipt
          editing={editing}
          job={receiptJob}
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
                Show edit history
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
      {snapshot.attachmentFailure !== null && (
        <InlineNotice
          onDismiss={() => {
            session.dismissAttachmentFailure();
          }}
        >
          {snapshot.attachmentFailure}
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
      {snapshot.toNotice !== null && (
        <p className="composer-to-notice" role="status">
          {`${recipientUnavailableText(snapshot.toNotice)} · switched to your agent`}
        </p>
      )}
      {showsAgentControls && snapshot.state?.context_change != null && (
        <InlineNotice severity="warning" density="compact">
          {contextChangeNotice(snapshot.state.context_change)}
        </InlineNotice>
      )}
      {/* The field and its controls share one frame. */}
      <div
        className="composer-box"
        ref={box}
        data-drop={drop.over ? "over" : drop.ready ? "ready" : undefined}
      >
        <ComposerAttachments
          attachments={snapshot.draft.attachments}
          pending={snapshot.pendingAttachments}
          unreadable={
            holdsImage(snapshot) && imagesUnreadable(snapshot) ? `${modelName} can’t read images` : null
          }
          onRemove={(attachmentId) => {
            session.removeAttachment(attachmentId);
          }}
          onEmpty={() => {
            setReturnedFocus((count) => count + 1);
          }}
        />
        <SkillInput
          editor={session}
          projection={snapshot.projection}
          disabled={!snapshot.loaded}
          readOnly={busy}
          label="Message"
          suggestedPrompt={snapshot.to.kind === "own_agent" && !running ? suggestedPrompt : null}
          placeholder={
            placeholder ??
            placeholderFor(snapshot, toName, advice.resume, {
              steer: followUps.steerUnavailable === null && !snapshot.stopping ? steerShortcut : null,
            })
          }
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
          onFiles={(files) => {
            session.addAttachments(files, true);
          }}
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
            <ToChip
              to={snapshot.to}
              name={toName}
              choices={choices}
              tint={audience === "Shared" ? tint : null}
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
                title={
                  followUps.steerUnavailable ??
                  steerAttachmentsNote(snapshot) ??
                  `Send into the running turn now (${steerShortcut})`
                }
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
            <input
              ref={picker}
              type="file"
              multiple
              hidden
              tabIndex={-1}
              aria-hidden="true"
              data-attach-input="true"
              onChange={addPicked}
            />
            <IconButton
              size="small"
              variant="borderless"
              label={attachmentsBlock ?? "Attach files"}
              icon={<Icon name="attach" size={14} />}
              disabled={attachmentsBlock !== null || modeLocked}
              data-attach="true"
              onClick={() => {
                picker.current?.click();
              }}
            />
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
                title={
                  advice.plainHelp === true ? advice.help : `${advice.help} (Enter); Shift+Enter adds a line`
                }
                icon={<Icon name="send" size={12} />}
                disabled={!advice.canSend}
                onClick={send}
              />
            )}
          </span>
        </div>
        {drop.over && (
          <div className="composer-drop" aria-hidden="true">
            <Icon name="attach" size={16} />
            Drop to attach
          </div>
        )}
      </div>
      {worker !== undefined && <WorkerRunArea runId={worker.run.run_id} />}
    </div>
  );
}
