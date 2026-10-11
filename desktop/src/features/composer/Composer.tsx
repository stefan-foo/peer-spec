import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import {
  Button,
  Icon,
  IconButton,
  InfoButton,
  InlineNotice,
  PopUpButton,
  type PopUpOption,
  useFocusAfterBusy,
} from "../../components";
import type {
  AgentModel,
  DiscussionComposerMode,
  Draft,
  FollowUp,
  SubmitReceipt,
} from "../../generated/bindings";
import { discoverSkills } from "../../ipc/composer";
import { AgentRunArea } from "../agent/AgentRunArea";
import { useActivityPresenter } from "../editing/ActivityPresenter";
import { EditingReceipt } from "../editing/EditingReceipt";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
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
  hasComposerActiveRun,
  isModeChangePending,
  modeLabel,
  needsAgentSettings,
  offeredModes,
  placeholderFor,
  queuesForNextTurn,
  sendAdvice,
} from "./composerAdvice";
import { type ComposerSession, draftOwner } from "./composerSession";
import { useComposerSession, useComposerSnapshot } from "./ComposerSessions";
import { FollowUpList, useFollowUps } from "./FollowUps";
import { SkillInput } from "./SkillInput";

/** The steering shortcut as this platform spells it. */
const steerShortcut = shortcutLabel({ key: "enter" }, currentPlatform);

import "./composer.css";

/**
 * Where a composer is shown; the compact one (the floating comment composer) has tighter spacing,
 * and Home's start composer is a card of its own.
 */
export type ComposerPresentation = "pane" | "inline" | "page" | "start";

const capitalized = (value: string): string => value.charAt(0).toUpperCase() + value.slice(1);

/** Alt+1, Alt+2 and Alt+3 choose Comment, Ask and Agent in any composer (SPEC-015 REQ-090.4). */
const modeShortcuts: Readonly<Record<string, DiscussionComposerMode>> = {
  Digit1: "comment",
  Digit2: "ask",
  Digit3: "agent",
};

/**
 * The composer of one discussion or of a new one (`conversations-review.md` §6): the notices, the
 * text input and the control row (Refine, the model, its reasoning effort, the mode and Send). The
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
  const activeRunId = snapshot.activeRunId;

  useEffect(() => (onPosted === undefined ? undefined : session.handlePosted(onPosted)), [session, onPosted]);

  // The core's answer follows what it depends on: the discussion, the specification’s editing
  // state, the turn in progress, and the models the provider advertises.
  useEffect(() => {
    session.requestState();
    const refresh = () => {
      session.requestState();
    };
    const unsubscribe = [
      ...(specificationId === null ? [] : [cache.subscribe(entityKeys.editing(specificationId), refresh)]),
      ...(conversationId === null ? [] : [cache.subscribe(entityKeys.conversation(conversationId), refresh)]),
      ...(activeRunId === null ? [] : [cache.subscribe(entityKeys.run(activeRunId), refresh)]),
    ];
    return () => {
      for (const stop of unsubscribe) stop();
    };
  }, [session, cache, specificationId, conversationId, activeRunId, models.revision]);

  // The delivery of a steering comment follows the run's steering notices, and is read again when
  // the composer is shown while the delivery is still open.
  const steeringRunId = snapshot.steering?.runId ?? null;
  useEffect(() => {
    if (steeringRunId === null) return;
    if (session.getSnapshot().steering?.following === true) session.requestSteering();
    return cache.subscribe(entityKeys.steering(steeringRunId), () => {
      session.requestSteering();
    });
  }, [session, cache, steeringRunId]);

  // Leaving the composer saves what the pause had not.
  useEffect(
    () => () => {
      void session.save();
    },
    [session],
  );

  // The discussion’s own newest run, for the run area and for what a steering message needs.
  const { run, failure: runReadFailure } = useAgentRun(snapshot.latestRunId);
  const runStatus = activeRunId !== null && run?.run_id === activeRunId ? run.status : null;
  const advice = sendAdvice({ snapshot, discoveringModels: models.discovering });
  const hasText = snapshot.projection.text.trim() !== "";
  const admitting = snapshot.pendingAction?.admitting === true;
  const busy = snapshot.posting || admitting;
  const running = hasComposerActiveRun(snapshot);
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
  const label = modeLabel(snapshot.mode);

  const followUps = useFollowUps(conversationId);
  const steerable = canSteerNow(advice, snapshot, runStatus);
  const queues = queuesForNextTurn(snapshot);

  const send = () => {
    if (!advice.canSend) return;
    if (advice.resume) session.continueConversation();
    else void session.submit();
  };
  const steer = () => {
    if (steerable) void session.submit("steer");
  };
  const modeLocked = busy || snapshot.submissionPending;
  const switchModeByKey = (event: KeyboardEvent<HTMLElement>) => {
    if (starting || !event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    // The physical digit key: Alt changes the character some layouts produce.
    const mode = modeShortcuts[event.code];
    if (mode === undefined) return;
    event.preventDefault();
    if (modeLocked || !offeredModes(snapshot.mode, snapshot.state).some((offered) => offered.value === mode))
      return;
    session.setMode(mode);
  };
  const editFollowUp = (followUp: FollowUp) => {
    void session.editFollowUp(followUp).then((taken) => {
      if (taken) setReturnedFocus((count) => count + 1);
    });
  };

  return (
    <div className="composer" data-presentation={presentation} onKeyDown={switchModeByKey}>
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
        running={running}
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
        label={starting ? "Message" : "Comment"}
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
      />
      <div className="composer-controls">
        {leading}
        <div className="composer-refine">
          {refining ? (
            <>
              <span className="composer-progress" role="status" aria-label="Refining prompt" />
              <IconButton
                size="small"
                label="Cancel prompt refinement"
                title="Cancel prompt refinement and keep the draft"
                icon={<Icon name="close" size={12} />}
                onClick={() => {
                  session.cancelRefinement();
                }}
              />
            </>
          ) : (
            <Button
              size="small"
              disabled={!hasText || busy}
              title="Refine this draft using your global instructions and model"
              onClick={() => {
                session.refine();
              }}
            >
              <Icon name="agent" size={12} />
              Refine
            </Button>
          )}
          {snapshot.refinement.kind === "done" && (
            <IconButton
              size="small"
              label="Undo refinement"
              disabled={busy}
              icon={<Icon name="reopen" size={12} />}
              onClick={() => {
                session.undoRefinement();
              }}
            />
          )}
        </div>
        <span className="composer-controls-spacer" />
        {showsAgentControls && <AgentControls session={session} />}
        {!starting && (
          <PopUpButton<DiscussionComposerMode>
            label="Message mode"
            size="small"
            options={offeredModes(snapshot.mode, snapshot.state)
              .filter((mode) => specificationId !== null || mode.value !== "comment")
              .map((mode) => ({
                value: mode.value,
                label: mode.value === snapshot.mode ? label : mode.label,
              }))}
            value={snapshot.mode}
            disabled={modeLocked}
            onChange={(mode) => {
              session.setMode(mode);
            }}
          />
        )}
        {/* While the turn is running a message waits for it (Queue) or steers it now (Steer). */}
        {destination !== null && (
          <span className="composer-session-destination" role="status" title={destination}>
            {destination}
          </span>
        )}
        {queues && (
          <Button
            size="small"
            variant="borderless"
            title={`Send into the running turn now (${steerShortcut})`}
            disabled={!steerable}
            onClick={steer}
          >
            Steer now
          </Button>
        )}
        {/* While the turn is running Stop replaces Send; Send stays beside it for a follow-up. */}
        {(!running || hasText) && (
          <IconButton
            variant="prominent"
            size="small"
            label={
              advice.resume
                ? "Continue conversation"
                : queues
                  ? "Queue for next turn"
                  : starting
                    ? "Send"
                    : `Send (${label})`
            }
            title={`${advice.help} (Enter); Shift+Enter adds a line`}
            icon={advice.resume ? <span className="agent-play-glyph" /> : <Icon name="send" size={12} />}
            disabled={!advice.canSend}
            onClick={send}
          />
        )}
        {running && (
          <IconButton
            variant="prominent"
            size="small"
            label="Stop the agent"
            title="Stop the active agent turn (Esc)"
            icon={<span className="agent-stop-glyph" />}
            disabled={snapshot.stopping}
            onClick={() => {
              void session.stopRun();
            }}
          />
        )}
      </div>
      {worker !== undefined && <WorkerRunArea runId={worker.run.run_id} />}
    </div>
  );
}

/**
 * The model and its reasoning effort for this message (`conversations-review.md` §6.2), beside the
 * integrations the message uses. Choosing saves the discussion’s own selection and leaves the
 * Settings defaults alone. The launch discovers the models (SPEC-014 D12); until a discovery
 * settled with models the model is a button that asks the provider for them. Discovery never
 * happens because a composer rendered.
 */
function AgentControls({ session }: { session: ComposerSession }) {
  const snapshot = useComposerSnapshot(session);
  const models = useAgentModels();
  const busy =
    models.discovering ||
    snapshot.posting ||
    snapshot.activeRunId !== null ||
    snapshot.pendingAction?.admitting === true;
  const explicit = snapshot.model;
  const selection = snapshot.state?.selection ?? null;
  // Models of every provider share the picker, so a model is its provider and identifier.
  const current = explicit?.model ?? selection?.model ?? models.configuration?.model ?? null;
  const modelValue = current === null ? "" : modelKey(current);
  const effort =
    explicit?.reasoning_effort ?? selection?.reasoning_effort ?? models.configuration?.reasoning_effort ?? "";
  // Hidden models and levels (Settings > Agent > Advanced) are not offered; the one this
  // discussion already uses stays listed so its choice is never shown as something else.
  const available = models.pickable?.models ?? null;
  const selected: AgentModel | undefined = available?.find((model) => agentModelKey(model) === modelValue);
  const name =
    selected?.display_name ??
    (current === null || current.model_id === "" ? "Choose model" : current.model_id);

  const choose = (model: AgentModel, reasoning: string) => {
    session.setModel({
      model: { provider: model.provider, model_id: model.id },
      reasoning_effort: reasoning,
    });
  };

  const modelOptions: PopUpOption<string>[] = [
    ...(selected === undefined ? [{ value: modelValue, label: name, disabled: modelValue === "" }] : []),
    ...(available ?? []).map((model) => ({ value: agentModelKey(model), label: model.display_name })),
  ];
  const effortChoices = selected?.reasoning_efforts ?? [];
  const effortOptions: PopUpOption<string>[] = [
    ...(effort !== "" && !effortChoices.includes(effort)
      ? [{ value: effort, label: capitalized(effort) }]
      : []),
    ...effortChoices.map((value) => ({ value, label: capitalized(value) })),
  ];
  // One shown model, or one shown level, leaves nothing to choose: it reads as plain text, as long as
  // it is what the discussion uses (D12).
  const onlyModel = available?.length === 1 && selected !== undefined;
  const onlyEffort = selected !== undefined && effortChoices.length === 1 && effortChoices[0] === effort;
  const integrations = models.configuration;

  // The icon buttons lead, so the pickers keep their place whatever the selected names' widths.
  return (
    <div className="composer-agent-controls">
      {available !== null && (
        <IconButton
          size="small"
          variant="borderless"
          label="Refresh models"
          disabled={busy}
          icon={<Icon name="refresh" size={12} />}
          onClick={() => {
            models.discover();
          }}
        />
      )}
      {integrations !== undefined && integrations !== null && (
        <InfoButton title="About the integrations of this message" details={integrationsText(integrations)} />
      )}
      {available === null ? (
        <Button
          size="small"
          disabled={busy}
          title="Load the available models"
          onClick={() => {
            models.discover();
          }}
        >
          <Icon name="model" size={12} />
          {models.discovering ? "Loading models…" : name}
        </Button>
      ) : (
        <>
          {onlyModel && onlyEffort ? (
            <span className="composer-agent-static">
              {selected.display_name} · {effort}
            </span>
          ) : (
            <>
              {onlyModel ? (
                <span className="composer-agent-static">{selected.display_name}</span>
              ) : (
                <PopUpButton<string>
                  label="Model"
                  size="small"
                  options={modelOptions}
                  value={modelValue}
                  disabled={busy}
                  onChange={(key) => {
                    const model = available.find((entry) => agentModelKey(entry) === key);
                    if (model !== undefined) {
                      choose(
                        model,
                        model.reasoning_efforts.includes(effort) ? effort : model.default_reasoning_effort,
                      );
                    }
                  }}
                />
              )}
              {selected !== undefined &&
                (onlyEffort ? (
                  <span className="composer-agent-static">{effort}</span>
                ) : (
                  <PopUpButton<string>
                    label="Reasoning effort"
                    size="small"
                    options={effortOptions}
                    value={effort}
                    disabled={busy}
                    onChange={(value) => {
                      choose(selected, value);
                    }}
                  />
                ))}
            </>
          )}
        </>
      )}
    </div>
  );
}

/** What the message's provider session may use: the Settings switches, which a message does not override. */
function integrationsText(configuration: {
  mcp_servers_enabled?: boolean;
  plugins_enabled?: boolean;
  skills_enabled?: boolean;
}): string {
  const state = (enabled: boolean | undefined): string => (enabled === false ? "off" : "on");
  return `This message uses the integrations chosen in Settings: MCP servers ${state(configuration.mcp_servers_enabled)}, plugins ${state(configuration.plugins_enabled)}, skills ${state(configuration.skills_enabled)}. The model and effort you choose here apply to this discussion only.`;
}
