import type { RefObject } from "react";

import type { CustomProperty } from "../../generated/bindings";
import { ColourWell, LengthSlider, ValueText, lengthOf } from "./DesignValueFields";
import { DesignPopover } from "./DesignPopover";
import { outsideReason, writable } from "./designValues";

/**
 * Tweaks (SPEC-024 REQ-180.5, design §25): the custom properties the design declares on `:root` or
 * `html`, with their values: colours with a colour well and text, lengths with a slider and text,
 * others as text. A change previews in the frame while it is being made and is applied on release
 * or Enter. A property declared where no own change can write it is listed read only with the reason.
 */
export function TweaksPopover({
  anchor,
  tokens,
  disabled,
  onPreview,
  onRevert,
  onApply,
  onClose,
}: {
  anchor: RefObject<HTMLElement | null>;
  tokens: readonly CustomProperty[];
  /** A change is being written. */
  disabled: boolean;
  onPreview: (token: CustomProperty, value: string) => void;
  onRevert: () => void;
  onApply: (token: CustomProperty, value: string) => void;
  onClose: () => void;
}) {
  return (
    <DesignPopover label="Tweaks" anchor={anchor} align="start" onClose={onClose}>
      <div className="tweaks-list">
        {tokens.map((token) => {
          const readOnly = !writable(token);
          const off = disabled || readOnly;
          const preview = (value: string) => {
            onPreview(token, value);
          };
          const apply = (value: string) => {
            onApply(token, value);
          };
          const length = token.kind === "Length" ? lengthOf(token.value) : null;
          return (
            <div key={token.name} className="tweaks-row" title={readOnly ? outsideReason : undefined}>
              <span className="tweaks-name">{token.name}</span>
              <span className="tweaks-value">
                {token.kind === "Colour" && (
                  <ColourWell label={token.name} value={token.value} disabled={off} onPreview={preview} onApply={apply} />
                )}
                {length !== null && (
                  <LengthSlider label={token.name} length={length} disabled={off} onPreview={preview} onApply={apply} />
                )}
                <ValueText
                  label={`${token.name} value`}
                  value={token.value}
                  steps={token.kind === "Length"}
                  disabled={off}
                  onPreview={preview}
                  onRevert={onRevert}
                  onApply={apply}
                />
              </span>
            </div>
          );
        })}
      </div>
    </DesignPopover>
  );
}
