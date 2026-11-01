import type { ReactElement } from "react";

import { InfoButton } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { fullCostText, unavailableText } from "../usage/usageModel";
import { useProviderCost } from "../usage/useProviderCost";
import { DetailRow } from "./DetailRow";
import { providerNames } from "./providerState";
import { Searchable } from "./Searchable";

/** What the Settings search matches the reported cost by. */
const costSearchTerms = ["Reported cost", "Cost", "Spend"] as const;

/**
 * The Cost row of one turned-on provider's details: the sum of the costs its sessions
 * reported, all of them ever, per currency, from the core's cost ledger. Shown only for a
 * provider that reports cost (the core's `ProviderCost.support`); never a balance or a bill.
 */
export function ProviderCostRow({ provider }: { provider: ProviderKind }): ReactElement | null {
  const { cost, failure } = useProviderCost(provider);
  if (failure === null && (cost === null || cost.support === "NotReported")) return null;
  const name = providerNames[provider];
  return (
    <Searchable terms={costSearchTerms}>
      <DetailRow
        label="Cost"
        value={
          <>
            {cost === null ? (
              <span title={failure ?? undefined}>{unavailableText}</span>
            ) : (
              <span>{fullCostText(cost.totals)}</span>
            )}
            <InfoButton
              title="About the reported cost"
              details={`The total of what ${name} reported its sessions cost, kept when discussions are deleted. It is not a bill or a balance.`}
            />
          </>
        }
      />
    </Searchable>
  );
}
