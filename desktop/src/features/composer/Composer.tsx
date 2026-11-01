import {
  type ChangeEvent,
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton, InlineNotice, useFocusAfterBusy } from "../../components";
import type { Draft, FollowUp, SubmitReceipt } from "../../generated/bindings";
import {
  discoverSkills,
  listExtensionCommands,
  rankReferences,
  referenceCandidates,
} from "../../ipc/composer";
import { AgentRunArea } from "../agent/AgentRunArea";
import { useActivityPresenter } from "../editing/ActivityPresenter";
import { EditingReceipt } from "../editing/EditingReceipt";
import { receiptJobOf } from "../editing/editingModel";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
import { ContextMeter } from "../usage/ContextMeter";
import { useAgentRun } from "../agent/useRunData";
import { WorkerRunArea } from "../agent/WorkerRunArea";
import { isActiveStatus, isDismissibleFailure } from "../agent/runPresentation";
import { useSpecificationEditing } from "../editing/useEditing";
import { sessionDestination } from "../editing/oneSessionModel";
import { useAgentModels } from "./AgentModels";
import { selectedModel } from "./selectedModel";
import { runAppCommand } from "../../app/appCommands";
import { currentPlatform, keyLabel, shiftedKeyLabel, shortcutLabel } from "../../theme/platform";
import {
  canSteerNow,
  attachmentsBlockedReason,
  hasContent,
  hasDiscussionTurn,
  imagesBlockedReason,
  isModeChangePending,
  needsAgentSettings,
  placeholderFor,
  sendAdvice,
  sendTooltip,
} from "./composerAdvice";
import { personColor, personColorOf } from "../collaboration/personColor";
import { useOwnKeyPin } from "../collaboration/useSharing";
import {
  type Addressed,
  chooseAgent,
  chooseCommand,
  chooseOtherAgent,
  choosePerson,
  commandSpans,
  toggleAnswerOnly,
  toggleChat,
} from "./agentAddressing";
import { ownAgent, ownerOf, recipientChoices, recipientName, recipientUnavailableText } from "./recipient";
import { ToChip } from "./ToChip";
import { type CompletionItem, addressingSource, commandSource, extensionCommandItems } from "./completion";
import { useAddressablePeople } from "./addressablePeople";
import { ComposerAttachments } from "./ComposerAttachments";
import { ExcerptReplyChips } from "./ExcerptReplyChips";
import { type DesignSending, draftOwner } from "./composerSession";
import { chooseCompact, compactUnavailableText, isCompactCommand } from "./compactCommand";
import { ComposerApprovals } from "./ComposerApprovals";
import { ComposerOptions, type LookAgainOption } from "./ComposerOptions";
import { useComposerSession, useComposerSnapshot } from "./ComposerSessions";
import { FollowUpList, useFollowUps } from "./FollowUps";
import { SkillInput } from "./SkillInput";
import type { CatalogCompletionSource } from "./useSkillCompletion";
import { VisibilityChoice } from "./VisibilityChoice";
import { useAttachmentDrop } from "./useAttachmentDrop";
import { useTypingReport } from "./useTypingReport";

import "./composer.css";

/** The keys the composer names in its placeholder and tooltips, as this platform spells them. */
const enterKey = keyLabel("enter", currentPlatform);
const steerShortcut = shortcutLabel({ key: "enter" }, currentPlatform);
const lineBreakShortcut = shiftedKeyLabel("enter", currentPlatform);

/**
 * Where a composer is shown; the compact one (the floating comment composer) has tighter spacing,
 * and Home's start composer is a card of its own.
 */
export type ComposerPresentation = "pane" | "inline" | "page" | "start";

/**
 * The composer of one discussion or of a new one (`conversations-review.md` §6): the notices, the
 * text input, whose placeholder says what the next message does, and the control row (the To
 * chip at the start; the context meter, Attach, the approval mode, the model with its reasoning
 * effort and Send at the end; SPEC-020 D1). The other people's agents To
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
  design,
  lookAgain,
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
  /**
   * A design's selection dialog (SPEC-024 §24): the core answers for the design, an empty field may
   * send, and Send posts the design request. Keep the object stable between renders.
   */
  design?: DesignSending;
  /** The look-again switch of a design request to your own agent, in the model menu (D14). */
  lookAgain?: LookAgainOption;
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
  // The ask your agent is answering beside the discussion's turn; its end changes what Send does.
  const ask = snapshot.state?.ask ?? null;
  const askRunId = ask?.run_id ?? null;
  useTypingReport(specificationId, conversationId, snapshot.projection.text, audience === "Shared");

  useEffect(() => (onPosted === undefined ? undefined : session.handlePosted(onPosted)), [session, onPosted]);

  // Before the effect below reads the core's answer, which depends on it.
  useLayoutEffect(() => {
    if (design === undefined) return undefined;
    session.attachDesign(design);
    return () => {
      session.attachDesign(null);
    };
  }, [session, design]);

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
      ...(askRunId === null ? [] : [cache.subscribe(entityKeys.run(askRunId), refresh)]),
    ];
    return () => {
      for (const stop of unsubscribe) stop();
    };
  }, [session, cache, specificationId, conversationId, activeRunId, askRunId, models.revision, audience]);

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
  const { chosen, advertised } = selectedModel(snapshot, models);
  const advertisedName = advertised?.display_name;
  const chosenId = chosen?.model_id;
  const modelName = useMemo(
    () => advertisedName ?? chosenId ?? "The selected model",
    [advertisedName, chosenId],
  );
  const latestRunFailed =
    run !== null && isDismissibleFailure(run.status) && run.error !== null && !snapshot.latestRunFailureDismissed;
  const advice = sendAdvice({ snapshot, discoveringModels: models.discovering, modelName, latestRunFailed });
  const hasText = snapshot.projection.text.trim() !== "";
  const admitting = snapshot.continuing;
  const busy = snapshot.posting || admitting;
  // The discussion’s own turn is in progress, so the composer offers its Stop (the worker has its own).
  const running = snapshot.activeRunId !== null;
  // The send button is Stop while the turn runs (or `/compact` compacts) and nothing is written or attached.
  const compacting = snapshot.compactionOperation !== null;
  const stoppable = running || compacting;
  const stopsTurn = stoppable && !hasContent(snapshot);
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
    if (wasRunning.current && !stoppable && lost) setReturnedFocus((count) => count + 1);
    wasRunning.current = stoppable;
  }, [stoppable]);
  useFocusAfterBusy(snapshot.stopping);
  const refining = snapshot.refinement.kind === "running";
  // The start composer goes to the agent whatever the draft saved (SPEC-015 D6): it has no To chip.
  const starting = presentation === "start";
  const showsAgentControls = starting || snapshot.to.kind === "own_agent" || activeRunId !== null;

  // `/` reads enabled extension commands without starting programs; `#` lists specification references.
  const catalogs = useMemo<CatalogCompletionSource[]>(
    () => [
      {
        trigger: "/",
        discover: () =>
          listExtensionCommands().then((commands) => ({
            diagnostic: null,
            rank: (query) => Promise.resolve(extensionCommandItems(commands, query)),
          })),
      },
      ...(specificationId === null
        ? []
        : [
            {
              trigger: "#" as const,
              discover: () =>
                referenceCandidates(specificationId).then((candidates) => ({
                  diagnostic: null,
                  rank: (query: string) =>
                    rankReferences(candidates, query).then((found) =>
                      found.map((reference) => ({ kind: "reference", reference }) as const),
                    ),
                })),
            },
          ]),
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
  // What `/compact` does is the core's answer; this composer's own compaction holds it until it settles.
  const compactReason = compactUnavailableText(
    compacting ? { Unavailable: { reason: "Compacting" } } : (snapshot.state?.compact_command ?? null),
  );
  // `/compact` acts only on a message to your own agent; to Chat or another person's agent it is text.
  const compactsOnSend = snapshot.to.kind === "own_agent";
  const inProject = specificationId === null;
  // `@` and `/` set To (and `/compact` acts); the start composer always goes to the agent and has no To chip.
  const sources = useMemo(
    () =>
      starting
        ? [commandSource(null, { addressing: false })]
        : [
            addressingSource(people, agents, snapshot.to),
            commandSource(compactsOnSend ? { unavailable: compactReason } : null),
          ],
    [starting, people, agents, snapshot.to, compactsOnSend, compactReason],
  );

  const followUps = useFollowUps(conversationId);
  // A stop under way (requested here, or already asked of the turn) ends the turn: nothing can steer it.
  const stopping = snapshot.stopping || snapshot.state?.stop_requested === true;
  const steerUnavailable = stopping ? "The agent is stopping" : followUps.steerUnavailable;
  const steerable = canSteerNow(advice, snapshot, steerUnavailable);

  const stop = () => {
    if (compacting) session.cancelCompaction();
    else void session.stopRun();
  };
  const send = () => {
    if (
      !starting &&
      compactsOnSend &&
      conversationId !== null &&
      isCompactCommand(snapshot.projection.text)
    ) {
      void session.compactContext(conversationId);
      return;
    }
    if (!advice.canSend) return;
    if (advice.resume) {
      session.continueConversation();
      return;
    }
    void session.submit("default");
  };
  // The primary modifier with Enter steers the turn when it can be steered, and sends as Enter does otherwise.
  const steer = () => {
    if (steerable) void session.submit("steer");
    else send();
  };
  const modeLocked = busy || snapshot.submissionPending;
  // The paperclip, the drop target and the pasted files; why they are unavailable is the core's answer.
  const attachmentsBlock = attachmentsBlockedReason(snapshot);
  const box = useRef<HTMLDivElement>(null);
  const picker = useRef<HTMLInputElement>(null);
  const addDropped = useCallback(
    (files: File[]) => {
      session.addAttachments(files, false);
    },
    [session],
  );
  const releasePreview = useCallback(
    (attachmentId: string) => {
      session.releaseAttachmentPreview(attachmentId);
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
  const choices = recipientChoices(audience, agents, inProject);
  // The mode of a message to an agent: continue with the agent, or ask it for an answer only. It
  // switches with Answer only in the To menu and with Shift+Tab in the text field; a discussion
  // that offers answers only has no other mode.
  const answerOnlyFixed = (snapshot.state?.agent_mode_unavailable ?? null) !== null;
  const showsMode = !starting && snapshot.to.kind !== "chat";
  const modeSwitchable = showsMode && !answerOnlyFixed && !modeLocked;
  // Alt+1 switches between Chat and your agent in any composer (SPEC-020 D2); Shift+Tab in the
  // text field switches the mode. Elsewhere, and where the mode cannot switch, Shift+Tab moves the
  // focus back as usual.
  const switchToByKey = (event: KeyboardEvent<HTMLElement>) => {
    if (
      event.key === "Tab" &&
      event.shiftKey &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.nativeEvent.isComposing &&
      event.target instanceof HTMLTextAreaElement &&
      modeSwitchable
    ) {
      event.preventDefault();
      session.address(toggleAnswerOnly);
      return;
    }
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
        case "compact":
          // An action, not an address: it leaves To and is handled when sent.
          return { ...state, projection: chooseCompact(state.projection, start, end) };
        case "skill":
        case "extensionCommand":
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
          onEditQueued={(queued) =>
            session.takeBackQueued(queued).then((taken) => {
              if (taken) setReturnedFocus((count) => count + 1);
              return taken;
            })
          }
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
              variant="borderless"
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
        <InlineNotice severity={followUps.failureSeverity} onDismiss={followUps.dismissFailure}>
          {followUps.failure}
        </InlineNotice>
      )}
      {/* A refused steer only matters while the turn runs; once it ends, Send sends the draft. */}
      {snapshot.steerRefusal !== null && running && (
        <InlineNotice
          severity="information"
          onDismiss={() => {
            session.dismissFailure();
          }}
        >
          {snapshot.steerRefusal}
        </InlineNotice>
      )}
      <FollowUpList
        followUps={followUps.followUps}
        ask={ask}
        running={hasDiscussionTurn(snapshot)}
        turnAnswersOnly={snapshot.state?.turn_answers_only === true}
        steerUnavailable={steerUnavailable}
        busy={followUps.busy || busy}
        onEdit={editFollowUp}
        onSendNow={followUps.sendNow}
        onAskNow={followUps.askNow}
        onStopAsk={followUps.stopAsk}
        onRemove={followUps.remove}
      />
      {snapshot.toNotice !== null && (
        <p className="composer-to-notice" role="status">
          {`${recipientUnavailableText(snapshot.toNotice)} · switched to your agent`}
        </p>
      )}
      {/* The field and its controls share one frame. */}
      <div
        className="composer-box"
        ref={box}
        data-drop={drop.over ? "over" : drop.ready ? "ready" : undefined}
      >
        <ExcerptReplyChips
          replies={snapshot.draft.excerpt_replies}
          disabled={busy}
          onSaveNote={(index, note) => {
            void session.updateExcerptReplyNote(index, note);
          }}
          onRemove={(index) => {
            void session.removeExcerptReply(index);
          }}
        />
        <ComposerAttachments
          attachments={snapshot.draft.attachments}
          pending={snapshot.pendingAttachments}
          previews={snapshot.attachmentPreviews}
          unreadable={imagesBlockedReason(snapshot, modelName)}
          onRemove={(attachmentId) => {
            session.removeAttachment(attachmentId);
          }}
          onPreviewDone={releasePreview}
          onEmpty={() => {
            setReturnedFocus((count) => count + 1);
          }}
        />
        <div className="composer-input-host">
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
                enter: enterKey,
                steer: steerUnavailable === null ? steerShortcut : null,
              })
            }
            catalog={(operationId) => discoverSkills(operationId, owner, chosen?.provider ?? null)}
            catalogKey={chosen?.provider ?? ""}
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
              // Esc in the empty composer (the one whose send button is Stop) stops the discussion's own turn.
              if (!stopsTurn || stopping) return false;
              stop();
              return true;
            }}
            onFailure={setPasteFailure}
            onFiles={(files) => {
              session.addAttachments(files, true);
            }}
            sources={sources}
            catalogs={catalogs}
            onChooseItem={chooseItem}
            commandWords={(projection) => commandSpans(projection, { compacts: !starting && compactsOnSend })}
          />
          {/* Refine prompt has its own slot beside the input; the button shows while it has text and is hovered or focused. */}
          {showsAgentControls && (
            <span className="composer-refine">
              {hasText && (
                <IconButton
                  size="small"
                  label="Refine prompt"
                  icon={<Icon name="agent" size={14} />}
                  disabled={busy || refining}
                  onClick={() => {
                    session.refine();
                  }}
                />
              )}
            </span>
          )}
        </div>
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
          {/* The approval mode belongs to the chosen model's provider, whether or not the model is a choice. */}
          {showsAgentControls && <ComposerApprovals provider={chosen?.provider ?? null} />}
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
            {showsAgentControls && <ComposerOptions session={session} lookAgain={lookAgain} />}
            {/* To and Send are one pill: the recipient on the neutral part, Send on the accent part. */}
            <span className="composer-send-pill" data-joined={starting ? undefined : true}>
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
              {stopsTurn ? (
                // While the turn runs and nothing is written, the send button is Stop; once there is
                // something to send it is Send again, which queues a follow-up or steers the turn.
                <IconButton
                  variant="prominent"
                  size="small"
                  label={stopping ? "Stopping…" : "Stop"}
                  {...(stopping ? {} : { shortcut: "Esc" })}
                  icon={<span className="agent-stop-glyph" aria-hidden="true" />}
                  disabled={stopping}
                  onClick={stop}
                />
              ) : advice.resume ? (
                // Play (D4): your agent responds to what was written since its last turn.
                <IconButton
                  variant="prominent"
                  size="small"
                  label="Continue conversation"
                  title={`${advice.help} (${enterKey})`}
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
                  title={sendTooltip(advice, snapshot, steerable, {
                    enter: enterKey,
                    steer: steerShortcut,
                    lineBreak: lineBreakShortcut,
                  })}
                  icon={
                    <Icon
                      name={snapshot.answerOnly ? "sendForAnswer" : "send"}
                      size={snapshot.answerOnly ? 14 : 12}
                    />
                  }
                  data-answer-only={snapshot.answerOnly ? "true" : undefined}
                  disabled={!advice.canSend}
                  onClick={send}
                />
              )}
            </span>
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
