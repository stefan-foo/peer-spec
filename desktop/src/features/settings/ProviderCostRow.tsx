import type { ReactElement } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { fullCostText, unavailableText } from "../usage/usageModel";
import { useProviderCost } from "../usage/useProviderCost";
import { DetailRow } from "./DetailRow";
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
  return (
    <Searchable terms={costSearchTerms}>
      <DetailRow
        label="Cost"
        value={
          cost === null ? (
            <span title={failure ?? undefined}>{unavailableText}</span>
          ) : (
            <span>{fullCostText(cost.totals)}</span>
          )
        }
      />
    </Searchable>
  );
}
