import { type ReactElement, type ReactNode, useId } from "react";

import { Button, Icon, InfoButton } from "../../components";
import type { ModelSource, ProviderKind } from "../../generated/bindings";
import { GuardedButton } from "./GuardedButton";
import { modelSourceView, providerNames } from "./providerState";

/** Props of {@link ModelProviderGroup}. */
export interface ModelProviderGroupProps {
  provider: ProviderKind;
  /** How many of the provider's models the pickers show, and how many it lists. */
  shown: number;
  total: number;
  /** Whether the group's models are listed under the heading; ignored for a group without models. */
  expanded: boolean;
  onExpandedChange: (expanded: boolean) => void;
  /**
   * Where the provider's list comes from, as its status reports it; a list that is not from the
   * program is labelled as such. `null` while the core reported no status for the provider.
   */
  modelSource: ModelSource | null;
  /**
   * The group toggle, shown only for a group with models: Show all, or Hide all once everything
   * is shown. `refusal` says why it is unavailable, as its tooltip; `null` while it works.
   */
  toggle: { allShown: boolean; refusal: string | null; onToggle: () => void };
  /**
   * Why the provider lists no models (Off, Not signed in, ...), with the link to its row on the
   * Providers page; `null` for a provider that lists models or is ready and lists none.
   */
  notReady: { reason: string; onOpenProvider: () => void } | null;
  /** The group's models, drawn as the table; hidden (not removed) while the group is collapsed. */
  children: ReactNode;
}

/**
 * One provider's group in the Models table (SPEC-021 D4): a heading with the provider's name, "‹n›
 * of ‹m› shown", "Built-in list" with its explanation when the list is not from the program
 * (REQ-140.2), the collapse disclosure and the group toggle, then the provider's models. A
 * provider that is off or not ready has no models, so its heading says why and links to its row on
 * the Providers page instead of an empty group (REQ-136.4).
 */
export function ModelProviderGroup({
  provider,
  shown,
  total,
  expanded,
  onExpandedChange,
  modelSource,
  toggle,
  notReady,
  children,
}: ModelProviderGroupProps): ReactElement {
  const headingId = useId();
  const bodyId = useId();
  const name = providerNames[provider];
  const hasModels = total > 0;
  const source = modelSource === null ? null : modelSourceView(provider, modelSource);
  return (
    <section className="settings-model-group" aria-labelledby={headingId}>
      <div className="settings-model-group-head">
        <h4 id={headingId} className="settings-model-group-title" data-muted={!hasModels || undefined}>
          {hasModels ? (
            <button
              type="button"
              className="settings-model-group-disclosure"
              aria-expanded={expanded}
              aria-controls={bodyId}
              onClick={() => {
                onExpandedChange(!expanded);
              }}
            >
              <Icon name={expanded ? "disclosureExpanded" : "disclosure"} size={11} />
              {name}
            </button>
          ) : (
            name
          )}
        </h4>
        <span className="settings-model-group-count">
          {hasModels
            ? `${String(shown)} of ${String(total)} shown`
            : (notReady?.reason ?? "No models listed")}
        </span>
        {hasModels && source !== null && source.explanation !== null && (
          <span className="settings-model-group-source">
            {source.label}
            <InfoButton title={`About the ${name} model list`} details={source.explanation} />
          </span>
        )}
        <span className="settings-spacer" />
        {hasModels && (
          <GuardedButton
            variant="borderless"
            size="small"
            aria-label={`${toggle.allShown ? "Hide" : "Show"} all ${name} models`}
            refusal={toggle.refusal}
            onClick={toggle.onToggle}
          >
            {toggle.allShown ? "Hide all" : "Show all"}
          </GuardedButton>
        )}
        {notReady !== null && (
          <Button
            variant="borderless"
            size="small"
            aria-label={`Open ${name} in Providers`}
            onClick={notReady.onOpenProvider}
          >
            Providers
          </Button>
        )}
      </div>
      {hasModels && (
        <div id={bodyId} hidden={!expanded}>
          {children}
        </div>
      )}
    </section>
  );
}
