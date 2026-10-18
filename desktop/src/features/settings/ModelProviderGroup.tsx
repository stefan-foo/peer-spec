import { type ReactElement, type ReactNode, useId } from "react";

import { Button, Icon } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { GuardedButton } from "./GuardedButton";
import { providerNames } from "./providerState";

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
 * of ‹m› shown", the collapse disclosure and the group toggle, then the provider's models. A
 * provider that is off or not ready has no models, so its heading says why and links to its row on
 * the Providers page instead of an empty group (REQ-136.4).
 */
export function ModelProviderGroup({
  provider,
  shown,
  total,
  expanded,
  onExpandedChange,
  toggle,
  notReady,
  children,
}: ModelProviderGroupProps): ReactElement {
  const headingId = useId();
  const bodyId = useId();
  const name = providerNames[provider];
  const hasModels = total > 0;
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
        {/* SPEC-021 D7: a provider whose list is not from its program also shows "Built-in list" and an info popover here. */}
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
