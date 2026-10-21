import { type ReactElement, useCallback, useLayoutEffect, useRef, useState } from "react";

import {
  Icon,
  InlineNotice,
  type MenuAction,
  type MenuItemAction,
  MenuPopup,
  SegmentedControl,
} from "../../components";
import type { AgentModel } from "../../generated/bindings";
import {
  agentModelKey,
  hasReasoningLevels,
  levelForChosenModel,
  modelKey,
  reasoningLabel,
} from "../settings/agentChoice";
import { providerNames } from "../settings/providerState";
import {
  approvalModeLabels,
  approvalModes,
  approvalModeUnavailable,
  useProviderApprovals,
} from "../settings/useProviderApprovals";
import { useAgentModels } from "./AgentModels";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

/**
 * The model and reasoning effort of this message as a text chip, and the menu behind it
 * (`conversations-review.md` §6.2, SPEC-015 prototype `.mmenu`). The one menu lists, under a "Model"
 * header, the models the provider advertises (hidden models and levels of Settings > Models
 * are not offered; the models of two or more providers sit under a heading each), then under
 * "Reasoning" the chosen model's levels as an inline segmented control, then "Approvals" (Ask, Auto
 * review and Full access of the chosen model's provider, the current one checked, a mode the provider
 * does not offer disabled with the reason; the same setting as Settings > Providers), then Refresh
 * models and Refine prompt; it carries no footnote. The menu keeps its width and height while the choice
 * changes: Reasoning is there for models that offer it (a lone level is shown selected and quiet) and
 * invisible copies of every level set reserve the room of the largest (SPEC-021 D5); the Approvals
 * section has the same three entries for every provider. Choosing a model or level saves the
 * discussion's own selection and leaves the Settings defaults alone; choosing an approval mode saves
 * the provider's setting, which every discussion of the provider follows. The launch discovers the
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
  /** Shows the model chip for modes that use an agent. */
  agentControls: boolean;
  hasText: boolean;
  /** A message is being recorded: nothing about the draft changes meanwhile. */
  busy: boolean;
}): ReactElement {
  const snapshot = useComposerSnapshot(session);
  const models = useAgentModels();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const focusAfterChoice = useRef(false);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  useLayoutEffect(() => {
    if (!open && focusAfterChoice.current) {
      focusAfterChoice.current = false;
      button.current?.focus();
    }
  }, [open]);

  const modelsBusy =
    models.discovering ||
    snapshot.posting ||
    snapshot.activeRunId !== null ||
    snapshot.pendingAction?.admitting === true;
  // The core's answer describes the choices shown now, with the level the model offers in place of
  // a saved one it does not (REQ-137.2); while a changed choice is read, the choice itself is shown.
  const selection = snapshot.state?.selection ?? null;
  const explicit = snapshot.model;
  // Models of every provider share the picker, so a model is its provider and identifier.
  const current = selection?.model ?? explicit?.model ?? models.configuration?.model ?? null;
  const modelValue = current === null ? "" : modelKey(current);
  const approvals = useProviderApprovals(agentControls && current !== null ? current.provider : null);
  const effort =
    selection?.reasoning_effort ?? explicit?.reasoning_effort ?? models.configuration?.reasoning_effort ?? "";
  const available = models.pickable?.models ?? null;
  const selected: AgentModel | undefined = available?.find((model) => agentModelKey(model) === modelValue);
  if (!agentControls) return <></>;

  const fullName =
    selected?.display_name ??
    (current === null || current.model_id === "" ? "Choose model" : current.model_id);
  const separator = fullName.indexOf("/");
  const name =
    current?.provider === "opencode" && separator >= 0 ? fullName.slice(separator + 1).trimStart() : fullName;
  const level = current?.provider === "opencode" && effort === "default" ? "" : reasoningLabel(effort);
  // The text for assistive technology and the tooltip: the whole choice, never shortened.
  const chipText = models.discovering
    ? "Loading models…"
    : level === ""
      ? fullName
      : `${fullName} · ${level}`;
  // On screen the model name gives way first, and the reasoning level is never cut.
  const chipLabel = (
    <>
      <span className="composer-chip-name">{models.discovering ? "Loading models…" : name}</span>
      {!models.discovering && level !== "" && (
        <>
          {" "}
          <span className="composer-chip-level">· {level}</span>
        </>
      )}
    </>
  );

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
  if (available === null) {
    actions.push({
      label: "Load available models",
      disabled: modelsBusy,
      onSelect: () => {
        models.discover();
      },
    });
  } else {
    // A sole shown model is not a choice: its name is the chip, and the menu starts at Reasoning.
    // Models of two or more providers sit under a heading each, in the order the core reports them.
    const providers = [...new Set(available.map((model) => model.provider))];
    const modelAction = (model: AgentModel): MenuItemAction => ({
      id: `model:${agentModelKey(model)}`,
      label: model.display_name,
      checked: agentModelKey(model) === modelValue,
      keepOpen: true,
      disabled: modelsBusy,
      onSelect: () => {
        choose(model, levelForChosenModel(model, effort));
      },
    });
    if (onlyModel) {
      // The chip names it; the menu lists no models.
    } else if (providers.length > 1) {
      providers.forEach((provider, index) => {
        actions.push({
          kind: "group",
          id: `provider:${provider}`,
          label: providerNames[provider],
          separated: index > 0,
          items: available.filter((model) => model.provider === provider).map(modelAction),
        });
      });
    } else {
      actions.push({ kind: "header", label: "Model" }, ...available.map(modelAction));
    }
    if (selected !== undefined && hasReasoningLevels(selected)) {
      const levels = selected.reasoning_efforts;
      actions.push(
        { id: "reasoning-header", kind: "header", label: "Reasoning", separated: !onlyModel },
        {
          id: "reasoning-control",
          kind: "control",
          label: "Reasoning",
          content: (
            <div className="ps-menu-reserve">
              <SegmentedControl
                label="Reasoning"
                segments={levels.map((level) => ({ value: level, label: reasoningLabel(level) }))}
                value={effort}
                disabled={modelsBusy}
                // A lone level is shown selected, not offered as a choice.
                readOnly={levels.length === 1}
                onChange={(level) => {
                  choose(selected, level);
                  // Restore focus after the segmented control finishes its arrow-key handling.
                  focusAfterChoice.current = true;
                  close();
                }}
              />
              <LevelSetReservations models={available} />
            </div>
          ),
        },
      );
    }
    if (current !== null) {
      const provider = current.provider;
      actions.push(
        { id: "approvals-header", kind: "header", label: "Approvals", separated: true },
        ...approvalModes.map((mode): MenuItemAction => ({
          id: `approvals:${mode}`,
          label: approvalModeLabels[mode],
          checked: approvals.mode === mode,
          keepOpen: true,
          disabled: approvals.busy || !approvals.offered.includes(mode),
          title:
            approvals.mode !== null && !approvals.offered.includes(mode)
              ? approvalModeUnavailable(provider, mode)
              : undefined,
          onSelect: () => {
            approvals.choose(mode);
          },
        })),
      );
      const approvalsFailure =
        approvals.readFailure ?? (approvals.status.kind === "failed" ? approvals.status.message : null);
      if (approvalsFailure !== null) {
        actions.push({
          id: "approvals-failure",
          kind: "control",
          label: "Approvals failure",
          content: <InlineNotice density="compact">{approvalsFailure}</InlineNotice>,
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

  if (onlyModel && onlyEffort && !models.discovering) {
    return (
      <span className="composer-options">
        <span
          className="composer-chip"
          data-choice="none"
          title="Only this model and reasoning level are shown (Settings › Models)"
        >
          {chipLabel}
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
        {chipLabel}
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

/**
 * Invisible copies of every distinct level set among `models`, sharing the grid cell of the real
 * control so the menu keeps the width and height of the largest set whichever model is selected
 * (the browser lays each copy out with the menu's own wrapping).
 */
function LevelSetReservations({ models }: { models: readonly AgentModel[] }): ReactElement {
  const sets = new Map(
    models
      .filter(hasReasoningLevels)
      .map((model) => [model.reasoning_efforts.join(","), model.reasoning_efforts]),
  );
  return (
    <>
      {[...sets].map(([key, levels]) => (
        <div key={key} className="ps-segmented" aria-hidden="true">
          {levels.map((level) => (
            <span key={level} className="ps-segment">
              {reasoningLabel(level)}
            </span>
          ))}
        </div>
      ))}
    </>
  );
}
