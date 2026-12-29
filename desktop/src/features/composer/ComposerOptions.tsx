import { type ReactElement, useCallback, useLayoutEffect, useRef, useState } from "react";

import { Icon, type MenuAction, type MenuItemAction, MenuPopup, SegmentedControl } from "../../components";
import type { AgentModel, InlineChatDefaults } from "../../generated/bindings";
import {
  advertisedModel,
  agentModelKey,
  hasReasoningLevels,
  levelForChosenModel,
  reasoningLabel,
} from "../settings/agentChoice";
import { providerNames } from "../settings/providerState";
import { useAgentModels } from "./AgentModels";
import type { ComposerSession } from "./composerSession";
import { useComposerSnapshot } from "./ComposerSessions";
import { shortModelName } from "./modelLabel";
import { modelName, selectedModel } from "./selectedModel";

/**
 * The model and reasoning effort of this message as a text chip, and the menu behind it
 * (`conversations-review.md` §6.2, SPEC-015 prototype `.mmenu`). The menu lists, under a "Model"
 * header, the models the provider advertises (hidden models and levels of Settings > Models
 * are not offered; the models of two or more providers sit under a heading each), then under
 * "Reasoning" the chosen model's levels as an inline segmented control, then Refresh models; it
 * carries no footnote. The menu keeps its width and height while the choice changes: Reasoning is
 * there for models that offer it (a lone level is shown selected and quiet) and invisible copies of
 * every level set reserve the room of the largest (SPEC-021 D5). Choosing a model or level saves the
 * discussion's own selection and leaves the Settings defaults alone. The launch discovers the models (SPEC-014 D12); until a
 * discovery settled with models the menu offers to load them. Discovery never happens because a
 * composer rendered. The composer shows it only when the message goes to an agent. One model at one
 * level is plain text without a menu.
 *
 * The menu's last entry is the discussion's second agent, or **Add a second agent** where it can have
 * one: a submenu with the same choice for it, which ends with **Remove second agent**.
 */
export function ComposerOptions({ session }: { session: ComposerSession }): ReactElement {
  const snapshot = useComposerSnapshot(session);
  const models = useAgentModels();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const [levelChoices, setLevelChoices] = useState(0);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const closeAfterLevel = () => {
    setOpen(false);
    setLevelChoices((count) => count + 1);
  };
  // Restores focus after the segmented control finished its arrow-key handling.
  useLayoutEffect(() => {
    if (levelChoices > 0) button.current?.focus();
  }, [levelChoices]);

  const modelsBusy =
    models.discovering || snapshot.posting || snapshot.activeRunId !== null || snapshot.continuing;
  // The core's answer describes the choices shown now, with the level the model offers in place of
  // a saved one it does not (REQ-137.2); while a changed choice is read, the choice itself is shown.
  const selection = snapshot.state?.selection ?? null;
  const explicit = snapshot.model;
  // Models of every provider share the picker, so a model is its provider and identifier.
  const { chosen: current, advertised: selected } = selectedModel(snapshot, models);
  const effort =
    selection?.reasoning_effort ?? explicit?.reasoning_effort ?? models.configuration?.reasoning_effort ?? "";
  const available = models.pickable?.models ?? null;
  const companion = snapshot.secondAgent?.companion ?? null;
  const { may_add: mayChoose = false, providers = [] } = snapshot.secondAgent ?? {};
  const partners = mayChoose ? (available?.filter((model) => providers.includes(model.provider)) ?? []) : [];
  const showsSecondAgent = companion !== null || partners.length > 0;

  const fullName =
    selected?.display_name ??
    (current === null || current.model_id === "" ? "Choose model" : current.model_id);
  const separator = fullName.indexOf("/");
  const name =
    current?.provider === "opencode" && separator >= 0 ? fullName.slice(separator + 1).trimStart() : fullName;
  const level =
    (current?.provider === "opencode" || current?.provider === "antigravity") && effort === "default"
      ? ""
      : reasoningLabel(effort);
  // The text for assistive technology and the tooltip: the whole choice, never shortened.
  const chipText = models.discovering
    ? "Loading models…"
    : level === ""
      ? fullName
      : `${fullName} · ${level}`;
  // On screen the model name gives way first, and the reasoning level is never cut. A narrow control row
  // shows the family name without its vendor word (modelLabel.ts); the CSS picks one of the two spans.
  const shortName = shortModelName(name);
  const chipLabel = (
    <>
      {models.discovering || shortName === name ? (
        <span className="composer-chip-name">{models.discovering ? "Loading models…" : name}</span>
      ) : (
        <>
          <span className="composer-chip-name" data-name="full">
            {name}
          </span>
          <span className="composer-chip-name" data-name="short">
            {shortName}
          </span>
        </>
      )}
      {!models.discovering && level !== "" && (
        <>
          {" "}
          <span className="composer-chip-level">· {level}</span>
        </>
      )}
    </>
  );

  // One shown model, or one shown level, leaves nothing to choose: the chip is plain text for it (D12).
  const onlyModel = available?.length === 1 && selected !== undefined;
  const onlyEffort =
    selected !== undefined &&
    selected.reasoning_efforts.length === 1 &&
    selected.reasoning_efforts[0] === effort;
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
    actions.push(
      ...choiceEntries({
        models: available,
        selected,
        effort,
        disabled: modelsBusy,
        onChoose: (choice) => {
          session.setModel(choice);
        },
        onLevelChosen: closeAfterLevel,
      }),
      {
        label: "Refresh models",
        separated: true,
        disabled: modelsBusy,
        onSelect: () => {
          models.discover();
        },
      },
    );
  }
  if (showsSecondAgent) {
    const choice =
      partners.length === 0
        ? []
        : choiceEntries({
            models: partners,
            selected: companion === null ? undefined : advertisedModel(partners, companion.model),
            effort: companion?.reasoning_effort ?? "",
            disabled: models.discovering || snapshot.posting,
            onChoose: (chosen) => {
              void session.setSecondAgent(chosen);
            },
            onLevelChosen: closeAfterLevel,
          });
    // One entry before and after adding, so its submenu stays open for the reasoning level.
    actions.push({
      id: "second-agent",
      label: companion === null ? "Add a second agent" : "Second agent",
      detail: companion === null ? undefined : modelName(companion.model, models),
      separated: true,
      submenu:
        companion === null
          ? choice
          : [
              ...choice,
              {
                label: "Remove second agent",
                separated: choice.length > 0,
                disabled: snapshot.posting,
                onSelect: () => {
                  void session.removeSecondAgent();
                },
              },
            ],
    });
  }
  // A separator only divides two groups, so the first entry never has one.
  const [first, ...rest] = actions;
  const menu: MenuAction[] = first === undefined ? [] : [{ ...first, separated: false }, ...rest];

  if (onlyModel && onlyEffort && !showsSecondAgent && !models.discovering) {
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
        aria-label={`Model: ${chipText}`}
        title={`Model and reasoning effort: ${chipText}`}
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
        <Icon name="menu" size={12} />
      </button>
      {open && (
        <MenuPopup
          label="Model and reasoning"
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

/** The entries that choose one of `models` and its reasoning level for an agent. */
function choiceEntries({
  models,
  selected,
  effort,
  disabled,
  onChoose,
  onLevelChosen,
}: {
  models: readonly AgentModel[];
  selected: AgentModel | undefined;
  effort: string;
  disabled: boolean;
  onChoose: (choice: InlineChatDefaults) => void;
  onLevelChosen: () => void;
}): MenuAction[] {
  const choose = (model: AgentModel, reasoning: string) => {
    onChoose({ model: { provider: model.provider, model_id: model.id }, reasoning_effort: reasoning });
  };
  const onlyModel = models.length === 1 && selected !== undefined;
  const actions: MenuAction[] = [];
  // A sole shown model is not a choice: its agent already names it, and the entries start at Reasoning.
  // Models of two or more providers sit under a heading each, in the order the core reports them.
  const providers = [...new Set(models.map((model) => model.provider))];
  const modelAction = (model: AgentModel): MenuItemAction => ({
    id: `model:${agentModelKey(model)}`,
    label: model.display_name,
    checked: selected !== undefined && agentModelKey(model) === agentModelKey(selected),
    keepOpen: true,
    disabled,
    onSelect: () => {
      choose(model, levelForChosenModel(model, effort));
    },
  });
  if (onlyModel) {
    // No models are listed.
  } else if (providers.length > 1) {
    providers.forEach((provider, index) => {
      actions.push({
        kind: "group",
        id: `provider:${provider}`,
        label: providerNames[provider],
        separated: index > 0,
        items: models.filter((model) => model.provider === provider).map(modelAction),
      });
    });
  } else {
    actions.push({ kind: "header", label: "Model" }, ...models.map(modelAction));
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
              disabled={disabled}
              // A lone level is shown selected, not offered as a choice.
              readOnly={levels.length === 1}
              onChange={(level) => {
                choose(selected, level);
                onLevelChosen();
              }}
            />
            <LevelSetReservations models={models} />
          </div>
        ),
      },
    );
  }
  return actions;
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
