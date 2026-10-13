import { type ReactElement, useCallback, useLayoutEffect, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup, SegmentedControl } from "../../components";
import type { AgentModel } from "../../generated/bindings";
import { agentModelKey, modelKey, reasoningLabel } from "../settings/agentChoice";
import { useAgentModels } from "./AgentModels";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";

/**
 * The model and reasoning effort of this message as a text chip, and the menu behind it
 * (`conversations-review.md` §6.2, SPEC-015 prototype `.mmenu`). The one menu lists, under a "Model"
 * header, the models the provider advertises (hidden models and levels of Settings > Agent > Models
 * are not offered), then under "Reasoning" the chosen model's levels as an inline segmented control,
 * then Refresh models and Refine prompt; it carries no footnote. Choosing saves the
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

  if (!agentControls) return <></>;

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
    if (!onlyModel) actions.push({ kind: "header", label: "Model" });
    for (const model of onlyModel ? [] : available) {
      actions.push({
        id: `model:${agentModelKey(model)}`,
        label: model.display_name,
        checked: agentModelKey(model) === modelValue,
        keepOpen: true,
        disabled: modelsBusy,
        onSelect: () => {
          choose(model, model.reasoning_efforts.includes(effort) ? effort : model.default_reasoning_effort);
        },
      });
    }
    if (selected !== undefined) {
      const levels = selected.reasoning_efforts;
      if (levels.length > 1 || !levels.includes(effort)) {
        actions.push(
          { id: "reasoning-header", kind: "header", label: "Reasoning", separated: !onlyModel },
          {
            id: "reasoning-control",
            kind: "control",
            label: "Reasoning",
            content: (
              <SegmentedControl
                label="Reasoning"
                segments={levels.map((level) => ({ value: level, label: reasoningLabel(level) }))}
                value={effort}
                disabled={modelsBusy}
                onChange={(level) => {
                  choose(selected, level);
                  // Restore focus after the segmented control finishes its arrow-key handling.
                  focusAfterChoice.current = true;
                  close();
                }}
              />
            ),
          },
        );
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
