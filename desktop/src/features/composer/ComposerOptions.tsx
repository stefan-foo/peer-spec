import { type ReactElement, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { Icon, type MenuAction, type MenuItemAction, MenuPopup, SegmentedControl } from "../../components";
import type { AgentModel } from "../../generated/bindings";
import { agentModelKey, modelKey, reasoningLabel } from "../settings/agentChoice";
import { providerNames } from "../settings/providerState";
import { useAgentModels } from "./AgentModels";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

/**
 * The model and reasoning effort of this message as a text chip, and the menu behind it
 * (`conversations-review.md` §6.2, SPEC-015 prototype `.mmenu`). The one menu lists, under a "Model"
 * header, the models the provider advertises (hidden models and levels of Settings > Agent > Models
 * are not offered; the models of two or more providers sit under a heading each), then under
 * "Reasoning" the chosen model's levels as an inline segmented control, then Refresh models and
 * Refine prompt; it carries no footnote. The menu keeps its width and height while the choice
 * changes: Reasoning is there for every model (a lone level is shown selected and quiet) and an
 * invisible copy of the widest level set reserves its room (SPEC-021 D5). Choosing saves the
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
  const explicit = snapshot.model;
  const selection = snapshot.state?.selection ?? null;
  // Models of every provider share the picker, so a model is its provider and identifier.
  const current = explicit?.model ?? selection?.model ?? models.configuration?.model ?? null;
  const modelValue = current === null ? "" : modelKey(current);
  const savedEffort =
    explicit?.reasoning_effort ?? selection?.reasoning_effort ?? models.configuration?.reasoning_effort ?? "";
  const available = models.pickable?.models ?? null;
  const selected: AgentModel | undefined = available?.find((model) => agentModelKey(model) === modelValue);
  // A saved level the selected model does not offer is replaced by the model's default (D5).
  const effort =
    selected === undefined || selected.reasoning_efforts.includes(savedEffort)
      ? savedEffort
      : selected.default_reasoning_effort;
  // The core would refuse a turn at the unsupported level, so the shown replacement is saved as the
  // discussion's choice too. Nothing changes while a message is being recorded or a run is active.
  useEffect(() => {
    if (!agentControls || modelsBusy || selected === undefined || effort === savedEffort) return;
    session.setModel({
      model: { provider: selected.provider, model_id: selected.id },
      reasoning_effort: effort,
    });
  }, [agentControls, modelsBusy, selected, effort, savedEffort, session]);

  if (!agentControls) return <></>;

  const name =
    selected?.display_name ??
    (current === null || current.model_id === "" ? "Choose model" : current.model_id);
  const level = reasoningLabel(effort);
  // The text for assistive technology and the tooltip: the whole choice, never shortened.
  const chipText = models.discovering ? "Loading models…" : level === "" ? name : `${name} · ${level}`;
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
        choose(model, model.reasoning_efforts.includes(effort) ? effort : model.default_reasoning_effort);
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
    if (selected !== undefined) {
      const levels = selected.reasoning_efforts;
      actions.push(
        { id: "reasoning-header", kind: "header", label: "Reasoning", separated: !onlyModel },
        {
          id: "reasoning-control",
          kind: "control",
          label: "Reasoning",
          content: (
            <div className="ps-menu-reserve" data-single={levels.length === 1 || undefined}>
              <SegmentedControl
                label="Reasoning"
                segments={levels.map((level) => ({ value: level, label: reasoningLabel(level) }))}
                value={effort}
                // A lone level is shown selected, not offered as a choice.
                disabled={modelsBusy || levels.length === 1}
                onChange={(level) => {
                  choose(selected, level);
                  // Restore focus after the segmented control finishes its arrow-key handling.
                  focusAfterChoice.current = true;
                  close();
                }}
              />
              {/* Reserves the width and height of the widest level set, whichever model is selected. */}
              <div className="ps-segmented" aria-hidden="true">
                {widestLevelSet(available).map((level) => (
                  <span key={level} className="ps-segment">
                    {reasoningLabel(level)}
                  </span>
                ))}
              </div>
            </div>
          ),
        },
      );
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
          title="Only this model and reasoning level are shown (Settings › Agent › Models)"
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

/** The level set that takes the most room on one row among `models`, which the menu reserves. */
function widestLevelSet(models: readonly AgentModel[]): readonly string[] {
  const room = (levels: readonly string[]) =>
    levels.reduce((total, level) => total + reasoningLabel(level).length + 2, 0);
  let widest: readonly string[] = [];
  for (const model of models) {
    if (room(model.reasoning_efforts) > room(widest)) widest = model.reasoning_efforts;
  }
  return widest;
}
