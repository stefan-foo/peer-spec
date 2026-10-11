import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import type { AgentModel } from "../../generated/bindings";
import { agentModelKey, modelKey } from "../settings/agentChoice";
import { useAgentModels } from "./AgentModels";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

const capitalized = (value: string): string => value.charAt(0).toUpperCase() + value.slice(1);

/** What the message's provider session may use: the Settings switches, which a message does not override. */
function integrationsText(configuration: {
  mcp_servers_enabled?: boolean;
  plugins_enabled?: boolean;
  skills_enabled?: boolean;
}): string {
  const state = (enabled: boolean | undefined): string => (enabled === false ? "off" : "on");
  return `Integrations from Settings: MCP servers ${state(configuration.mcp_servers_enabled)}, plugins ${state(configuration.plugins_enabled)}, skills ${state(configuration.skills_enabled)}`;
}

/**
 * The model and reasoning effort of this message as a text chip, and the menu behind it
 * (`conversations-review.md` §6.2). The menu lists the models the provider advertises (hidden models
 * and levels of Settings > Agent > Advanced are not offered), the reasoning efforts of the chosen
 * model, Refresh models, the integrations the message uses and Refine prompt. Choosing saves the
 * discussion's own selection and leaves the Settings defaults alone. The launch discovers the
 * models (SPEC-014 D12); until a discovery settled with models the menu offers to load them.
 * Discovery never happens because a composer rendered. A composer without agent controls (a
 * Comment) shows no model control. One model at one level is plain text without a menu.
 */
export function ComposerOptions({
  session,
  agentControls,
  hasText,
  busy: composerBusy,
}: {
  session: ComposerSession;
  /** Shows the model chip; without it the menu holds only the prompt refinement. */
  agentControls: boolean;
  hasText: boolean;
  /** A message is being recorded: nothing about the draft changes meanwhile. */
  busy: boolean;
}): ReactElement {
  const snapshot = useComposerSnapshot(session);
  const models = useAgentModels();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);

  const modelsBusy =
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
  const available = models.pickable?.models ?? null;
  const selected: AgentModel | undefined = available?.find((model) => agentModelKey(model) === modelValue);
  const name =
    selected?.display_name ??
    (current === null || current.model_id === "" ? "Choose model" : current.model_id);
  const chipText = models.discovering ? "Loading models…" : effort === "" ? name : `${name} · ${effort}`;

  const choose = (model: AgentModel, reasoning: string) => {
    session.setModel({
      model: { provider: model.provider, model_id: model.id },
      reasoning_effort: reasoning,
    });
  };

  // One shown model, or one shown level, leaves nothing to choose: the chip is plain text for it (D12).
  const onlyModel = available?.length === 1 && selected !== undefined;
  const onlyEffort =
    selected !== undefined &&
    selected.reasoning_efforts.length === 1 &&
    selected.reasoning_efforts[0] === effort;
  const refining = snapshot.refinement.kind === "running";
  const actions: MenuAction[] = [];
  if (agentControls) {
    if (available === null) {
      actions.push({
        label: "Load available models",
        disabled: modelsBusy,
        onSelect: () => {
          models.discover();
        },
      });
    } else {
      for (const model of onlyModel ? [] : available) {
        actions.push({
          id: `model:${agentModelKey(model)}`,
          label: model.display_name,
          checked: agentModelKey(model) === modelValue,
          disabled: modelsBusy,
          onSelect: () => {
            choose(model, model.reasoning_efforts.includes(effort) ? effort : model.default_reasoning_effort);
          },
        });
      }
      if (selected !== undefined) {
        const levels = selected.reasoning_efforts;
        const offered = levels;
        if (offered.length > 1) {
          actions.push({
            label: "Reasoning effort",
            separated: true,
            disabled: modelsBusy,
            submenu: offered.map((level) => ({
              id: `effort:${level}`,
              label: capitalized(level),
              checked: level === effort,
              onSelect: () => {
                choose(selected, level);
              },
            })),
          });
        }
      }
      actions.push({
        label: "Refresh models",
        separated: true,
        disabled: modelsBusy,
        onSelect: () => {
          models.discover();
        },
      });
    }
    const integrations = models.configuration;
    if (integrations !== undefined && integrations !== null) {
      actions.push({ label: integrationsText(integrations), disabled: true, onSelect: close });
    }
  }
  actions.push({
    label: "Refine prompt",
    separated: actions.length > 0,
    disabled: !hasText || composerBusy || refining,
    onSelect: () => {
      session.refine();
    },
  });

  // A separator only divides two groups, so the first entry never has one.
  const [first, ...rest] = actions;
  const menu: MenuAction[] = first === undefined ? [] : [{ ...first, separated: false }, ...rest];

  if (!agentControls) return <></>;
  if (onlyModel && onlyEffort && !models.discovering) {
    return (
      <span className="composer-options">
        <span
          className="composer-chip"
          data-choice="none"
          title="Only this model and reasoning level are shown (Settings › Agent › Advanced)"
        >
          <span className="composer-chip-text">{chipText}</span>
        </span>
      </span>
    );
  }

  return (
    <span className="composer-options">
      <button
        ref={button}
        type="button"
        className="composer-chip"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Model and options: ${chipText}`}
        title="Model, reasoning effort and prompt options"
        onClick={() => {
          setOpen((shown) => !shown);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span className="composer-chip-text">{chipText}</span>
        <Icon name="menu" size={11} />
      </button>
      {open && (
        <MenuPopup
          label="Message options"
          actions={menu}
          anchor={button}
          align="end"
          onDismiss={close}
          onCloseAll={() => {
            close();
            button.current?.focus();
          }}
        />
      )}
    </span>
  );
}
