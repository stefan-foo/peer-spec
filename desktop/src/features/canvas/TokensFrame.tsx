import type { CustomProperty } from "../../generated/bindings";
import type { TokensFrame as TokensFrameModel } from "./componentsSection";

/**
 * The Tokens frame of the Components section (SPEC-024 REQ-235.2, design §23), drawn in the
 * canvas stage at its box: each token of the design system's `tokens.css` with a sample (a swatch
 * for a colour, a bar for a length) and its value. The interface draws it from the tokens list;
 * it is not a design frame and runs nothing. `previews` holds values Tweaks is previewing.
 */
export function TokensFrame({
  frame,
  previews,
}: {
  frame: TokensFrameModel;
  previews: ReadonlyMap<string, string>;
}) {
  const { box, tokens } = frame;
  return (
    <div
      className="canvas-tokens"
      data-node-id={frame.id}
      style={{ left: box.x, top: box.y, width: box.width, height: box.height }}
    >
      <ul className="canvas-tokens-list">
        {tokens.map((token) => {
          const value = previews.get(token.name) ?? token.value;
          return (
            <li key={token.name} className="canvas-token">
              <TokenSample token={token} value={value} />
              <span className="canvas-token-name">{token.name}</span>
              <span className="canvas-token-value">{value}</span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** A colour's swatch or a length's bar; other tokens have none. Values the app cannot resolve show nothing. */
function TokenSample({ token, value }: { token: CustomProperty; value: string }) {
  if (token.kind === "Colour") {
    return <span className="canvas-token-sample canvas-token-swatch" style={{ background: value }} />;
  }
  if (token.kind === "Length") {
    return (
      <span className="canvas-token-sample">
        <span className="canvas-token-bar" style={{ width: value }} />
      </span>
    );
  }
  return <span className="canvas-token-sample" />;
}
