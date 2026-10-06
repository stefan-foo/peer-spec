import { useEffect, useRef, useState } from "react";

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
} from "../../components";
import type { AgentModel, DiscussionComposerMode, Draft, SubmitReceipt } from "../../generated/bindings";
import { discoverSkills } from "../../ipc/composer";
import { useAgentModels } from "./AgentModels";
import { composerModes, modeLabel, placeholderFor, sendAdvice } from "./composerAdvice";
import type { ComposerSession } from "./composerSession";
import { useComposerSession, useComposerSnapshot } from "./ComposerSessions";
import { SkillInput } from "./SkillInput";

import "./composer.css";

/** Where a composer is shown; the compact one (the inline card) has tighter spacing. */
export type ComposerPresentation = "pane" | "inline" | "page";

const capitalized = (value: string): string => value.charAt(0).toUpperCase() + value.slice(1);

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
}: {
  draft: Draft;
  presentation: ComposerPresentation;
  onPosted?: (receipt: SubmitReceipt) => void;
  /** Increases to ask for the focus (a new composer takes it). */
  focusRequest?: number;
}) {
  const session = useComposerSession(draft);
  const snapshot = useComposerSnapshot(session);
  const models = useAgentModels();
  const { cache } = useWorkbenchData();
  const [pasteFailure, setPasteFailure] = useState<string | null>(null);
  const conversationId = snapshot.draft.conversation_id;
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
      cache.subscribe(entityKeys.editing(draft.specification_id), refresh),
      ...(conversationId === null ? [] : [cache.subscribe(entityKeys.conversation(conversationId), refresh)]),
      ...(activeRunId === null ? [] : [cache.subscribe(entityKeys.run(activeRunId), refresh)]),
    ];
    return () => {
      for (const stop of unsubscribe) stop();
    };
  }, [session, cache, draft.specification_id, conversationId, activeRunId, models.revision]);

  // Leaving the composer saves what the pause had not.
  useEffect(
    () => () => {
      void session.save();
    },
    [session],
  );

  const advice = sendAdvice({ snapshot, discoveringModels: models.discovering });
  const hasText = snapshot.projection.text.trim() !== "";
  const busy = snapshot.posting;
  // Sending disables the Send button that had focus, so when the message is recorded (or refused)
  // the input takes focus again, ready for the next message.
  const [returnedFocus, setReturnedFocus] = useState(0);
  const wasPosting = useRef(false);
  useEffect(() => {
    if (wasPosting.current && !busy) setReturnedFocus((count) => count + 1);
    wasPosting.current = busy;
  }, [busy]);
  const refining = snapshot.refinement.kind === "running";
  const showsAgentControls = snapshot.mode !== "comment" || activeRunId !== null;
  const label = modeLabel(snapshot.mode, snapshot.state);

  return (
    <div className="composer" data-presentation={presentation}>
      {models.failure !== null && <InlineNotice>{models.failure}</InlineNotice>}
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
      {advice.notice !== null && <InlineNotice severity="information">{advice.notice}</InlineNotice>}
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
      <SkillInput
        editor={session}
        projection={snapshot.projection}
        disabled={!snapshot.loaded}
        readOnly={busy}
        label="Comment"
        placeholder={placeholderFor(snapshot.mode, snapshot.state)}
        catalog={(operationId) => discoverSkills(operationId, draft.specification_id)}
        focusRequest={focusRequest + returnedFocus}
        onSend={() => {
          if (advice.canSend) void session.submit();
        }}
        onFailure={setPasteFailure}
      />
      <div className="composer-controls">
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
        <PopUpButton<DiscussionComposerMode>
          label="Message mode"
          size="small"
          options={composerModes.map((mode) => ({
            value: mode.value,
            label: mode.value === snapshot.mode ? label : mode.label,
          }))}
          value={snapshot.mode}
          disabled={busy || snapshot.submissionPending}
          onChange={(mode) => {
            session.setMode(mode);
          }}
        />
        <IconButton
          variant="prominent"
          size="small"
          label={`Send (${label})`}
          title={`${advice.help} (Enter); Shift+Enter adds a line`}
          icon={<Icon name="send" size={12} />}
          disabled={!advice.canSend}
          onClick={() => {
            void session.submit();
          }}
        />
      </div>
    </div>
  );
}

/**
 * The model and its reasoning effort for this message (`conversations-review.md` §6.2), beside the
 * integrations the message uses. Choosing saves the discussion’s own selection and leaves the
 * Settings defaults alone. Before the models were discovered the model is a button that asks the
 * provider for them; discovery never happens because a composer rendered.
 */
function AgentControls({ session }: { session: ComposerSession }) {
  const snapshot = useComposerSnapshot(session);
  const models = useAgentModels();
  const busy = models.discovering || snapshot.posting || snapshot.activeRunId !== null;
  const explicit = snapshot.model;
  const selection = snapshot.state?.selection ?? null;
  const modelId =
    explicit?.model.model_id ?? selection?.model.model_id ?? models.configuration?.model.model_id ?? "";
  const effort =
    explicit?.reasoning_effort ?? selection?.reasoning_effort ?? models.configuration?.reasoning_effort ?? "";
  const available = models.setup?.models ?? null;
  const selected: AgentModel | undefined = available?.find((model) => model.id === modelId);
  const name = selected?.display_name ?? (modelId === "" ? "Choose model" : modelId);

  const choose = (model: AgentModel, reasoning: string) => {
    session.setModel({
      model: { provider: model.provider, model_id: model.id },
      reasoning_effort: reasoning,
    });
  };

  const modelOptions: PopUpOption<string>[] = [
    ...(selected === undefined ? [{ value: modelId, label: name, disabled: modelId === "" }] : []),
    ...(available ?? []).map((model) => ({ value: model.id, label: model.display_name })),
  ];
  const integrations = models.configuration;

  return (
    <div className="composer-agent-controls">
      {available === null ? (
        <Button
          size="small"
          disabled={busy}
          title="Load available Codex models"
          onClick={() => {
            models.discover();
          }}
        >
          <Icon name="model" size={12} />
          {models.discovering ? "Loading models…" : name}
        </Button>
      ) : (
        <>
          <PopUpButton<string>
            label="Codex model"
            size="small"
            options={modelOptions}
            value={modelId}
            disabled={busy}
            onChange={(id) => {
              const model = available.find((entry) => entry.id === id);
              if (model !== undefined) {
                choose(
                  model,
                  model.reasoning_efforts.includes(effort) ? effort : model.default_reasoning_effort,
                );
              }
            }}
          />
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
          {selected !== undefined && (
            <PopUpButton<string>
              label="Reasoning effort"
              size="small"
              options={selected.reasoning_efforts.map((value) => ({ value, label: capitalized(value) }))}
              value={effort}
              disabled={busy}
              onChange={(value) => {
                choose(selected, value);
              }}
            />
          )}
        </>
      )}
      {integrations !== undefined && integrations !== null && (
        <InfoButton title="About the integrations of this message" details={integrationsText(integrations)} />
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
