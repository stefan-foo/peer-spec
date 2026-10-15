import { type ReactElement, type RefObject, useCallback, useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";

import { Button, InfoButton, InlineNotice, Switch } from "../../components";
import { useDismissOnOutsidePress, useAnchoredOverlay } from "../../components/anchoredOverlay";
import type { PersonRef } from "../../generated/bindings";
import { setAgentTalkOverride } from "../../ipc/agentSettings";
import { overrideForToggle, talkPolicyFor } from "../settings/agentTalk";
import { RowStatusView } from "../settings/SettingsRow";
import { useSavedChoice } from "../settings/savedChoice";
import { useAgentTalkSettings } from "../settings/useAgentTalk";

import "../settings/settings.css";
import "./collaboration.css";

const talkInfo = {
  title: "About talking to your agent without asking",
  details:
    "This person's messages for your agent run as soon as they arrive, in every specification, instead of waiting for you to approve each one. Switch it off to approve each message again.",
};

/**
 * Another person's card (SPEC-018 REQ-115.4): their name and whether they are connected, and
 * "Talk to my agent without asking", which overrides "Let others talk to my agent" for this person
 * in every specification. It shows the person's own choice, else the global one, and saves when
 * switched; switching to what the global choice already is makes the person follow it again. Escape,
 * a press outside or the avatar again closes it. Only another person with a known device key has a
 * card (the override is stored by key pin).
 */
export function PersonCard({
  person,
  pin,
  connected,
  anchor,
  onClose,
}: {
  person: PersonRef;
  /** The person's device key pin, the identity the override is stored with. */
  pin: string;
  connected: boolean;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
}): ReactElement {
  const card = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const talk = useAgentTalkSettings();
  const settings = talk.settings;
  const withoutAsking = useSavedChoice<boolean>(async (on) => {
    if (settings === null) throw new Error("The agent settings are not loaded.");
    await setAgentTalkOverride(pin, overrideForToggle(settings, on));
  });
  const load = withoutAsking.load;
  useEffect(() => {
    if (settings !== null) load(talkPolicyFor(settings, pin) === "without_asking");
  }, [settings, pin, load]);
  const close = useCallback(() => {
    onClose();
  }, [onClose]);
  useDismissOnOutsidePress(true, card, anchor, close);
  useAnchoredOverlay(true, card, anchor, "start", 6);
  // Opened by an explicit press, so it takes the focus.
  useEffect(() => {
    card.current?.focus();
  }, []);
  return createPortal(
    <div
      ref={card}
      className="people-popover person-card"
      role="dialog"
      aria-labelledby={titleId}
      data-tauri-drag-region="false"
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented) {
          event.preventDefault();
          event.stopPropagation();
          close();
          anchor.current?.focus();
        }
      }}
    >
      <div className="people-popover-head">
        <span id={titleId} className="people-popover-title">
          {person.label}
        </span>
        {connected && <span className="person-card-state">Connected</span>}
      </div>
      {talk.failure !== null && (
        <div className="settings-row-notice">
          <InlineNotice>{talk.failure}</InlineNotice>
          <Button size="small" onClick={talk.reload}>
            Retry
          </Button>
        </div>
      )}
      {withoutAsking.value !== null && (
        <div className="person-card-row">
          <span className="person-card-label">Talk to my agent without asking</span>
          <InfoButton title={talkInfo.title} details={talkInfo.details} />
          <RowStatusView status={withoutAsking.status} />
          <Switch
            label="Talk to my agent without asking"
            checked={withoutAsking.value}
            disabled={withoutAsking.busy}
            onChange={withoutAsking.choose}
          />
        </div>
      )}
      {withoutAsking.status.kind === "failed" && (
        <div className="settings-row-notice">
          <InlineNotice>{withoutAsking.status.message}</InlineNotice>
          <Button size="small" onClick={withoutAsking.retry}>
            Retry
          </Button>
        </div>
      )}
    </div>,
    document.body,
  );
}
