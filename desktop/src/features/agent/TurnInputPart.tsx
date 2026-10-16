import type { ReactElement, ReactNode } from "react";

import { Icon, InlineNotice } from "../../components";

import "./workLine.css";
import "./turnInput.css";

/** Props of {@link TurnInputPart}. */
export interface TurnInputPartProps {
  /** What the part is: "Instructions", "Prompt" or a context entry's name. */
  label: string;
  /** Its size, shown beside the label. */
  meta: string;
  /** The part's text; `null` until it is loaded. */
  text: string | null;
  /** Why loading the text failed. */
  failure?: string | null;
  /** Called each time the part is opened, so a part whose `text` is `null` can load it. */
  onOpen?: () => void;
  /** Controls below the text, such as Copy. */
  children?: ReactNode;
}

/**
 * One part of what an agent received, folded until opened: a read-only, selectable text with its
 * size beside the label. A part without its text yet (an untrusted entry of a run) asks for it
 * through `onOpen` and shows that it is loading, or why it could not be read.
 */
export function TurnInputPart({
  label,
  meta,
  text,
  failure = null,
  onOpen,
  children,
}: TurnInputPartProps): ReactElement {
  return (
    <details
      className="agent-work-response agent-input-part"
      onToggle={(event) => {
        if (event.currentTarget.open) onOpen?.();
      }}
    >
      <summary>
        <span className="agent-work-chevron" aria-hidden="true">
          <Icon name="disclosure" size={11} />
        </span>
        {label}
        <small className="agent-input-meta">{meta}</small>
      </summary>
      {failure !== null ? (
        <InlineNotice density="compact" title="Couldn’t read this entry">
          {failure}
        </InlineNotice>
      ) : text === null ? (
        <p className="agent-input-loading">Loading…</p>
      ) : (
        <pre tabIndex={0} aria-label={label}>
          {text}
        </pre>
      )}
      {children}
    </details>
  );
}
