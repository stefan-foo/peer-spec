import { type ReactElement, useId, useState } from "react";

import { Button, Icon, IconButton, InfoButton, InlineNotice, ModalDialog } from "../../components";
import type { ProviderStatus } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { CopyButton } from "../agent/CopyButton";
import type { ProviderSignInControl } from "./useProviderSignIn";

import "../projects/projects.css";

/** The vendor whose API account a key bills, for the field's label. */
const keyVendors: Readonly<Record<ProviderStatus["provider"], string>> = {
  codex: "OpenAI",
  claude: "Anthropic",
};

/** Props of {@link ProviderApiKeyDialog}. */
export interface ProviderApiKeyDialogProps {
  status: ProviderStatus;
  signIn: ProviderSignInControl;
  onClose: () => void;
}

/**
 * The Use API key sheet of a provider (Settings > Providers). A provider that takes a key in the app
 * (Codex) gets a masked, paste-friendly field with Show and Hide, Cancel and Save: Save passes the key
 * to the program's own key login, which stores it, and the field is emptied at once, so the key is
 * held by the page only while it is typed. A failure keeps the sheet open with the core's message,
 * which never quotes the key. A provider whose own command signs in with an API account (Claude
 * Code's Console login) shows that command with Copy.
 */
export function ProviderApiKeyDialog({ status, signIn, onClose }: ProviderApiKeyDialogProps): ReactElement {
  const support = status.sign_in_support.api_key;
  const name = status.display_name;
  if (typeof support === "object" && "Command" in support) {
    const { command } = support.Command;
    return (
      <ModalDialog title={`${name} API key`} onCancel={onClose} className="provider-key-dialog">
        <div className="dialog-form">
          <div className="provider-command provider-key-command">
            <code>{command}</code>
            <CopyButton read={() => command} />
            <InfoButton
              title={`How to use an API key with ${name}`}
              details={`Run this command in a terminal and sign in to your ${keyVendors[status.provider]} Console account. ${name} creates an API key and keeps it; usage bills that account. Peer Spec never sees the key. The state here refreshes when this window regains focus.`}
            />
          </div>
          <div className="dialog-actions">
            <Button variant="prominent" onClick={onClose}>
              Done
            </Button>
          </div>
        </div>
      </ModalDialog>
    );
  }
  return <KeyForm status={status} signIn={signIn} onClose={onClose} />;
}

/** The masked key field of a provider that takes a key in the app. */
function KeyForm({ status, signIn, onClose }: ProviderApiKeyDialogProps): ReactElement {
  const fieldId = useId();
  const [key, setKey] = useState("");
  const [shown, setShown] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const busy = signIn.apiKeyInProgress;
  const name = status.display_name;
  const vendor = keyVendors[status.provider];

  const save = async (): Promise<void> => {
    const pasted = key;
    // The page holds the key only until Save: the field empties before the program answers.
    setKey("");
    setShown(false);
    setFailure(null);
    try {
      if ((await signIn.signInWithApiKey(pasted)) === "signed-in") onClose();
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    }
  };

  const cancel = (): void => {
    if (busy) signIn.cancel();
    else onClose();
  };

  return (
    <ModalDialog title={`${name} API key`} onCancel={cancel} busy={busy} className="provider-key-dialog">
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (!busy && key.trim() !== "") void save();
        }}
      >
        <div className="dialog-field">
          <label htmlFor={fieldId}>{`${vendor} API key`}</label>
          {/* The field comes first, so the sheet opens with the focus in it. */}
          <span className="dialog-field-row provider-key-field">
            <input
              id={fieldId}
              type={shown ? "text" : "password"}
              autoComplete="off"
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              placeholder="Paste your key"
              value={key}
              disabled={busy}
              autoFocus
              onChange={(event) => {
                setKey(event.target.value);
              }}
            />
            <IconButton
              size="small"
              label={shown ? "Hide key" : "Show key"}
              icon={<Icon name={shown ? "hidden" : "shown"} />}
              aria-pressed={shown}
              disabled={busy}
              onClick={() => {
                setShown((current) => !current);
              }}
            />
            <InfoButton
              title={`About ${name} API keys`}
              details={`${name} stores the key and bills your ${vendor} API account. Peer Spec passes the key to ${name} once and does not keep it. Sign out removes it from ${name}.`}
            />
          </span>
        </div>
        {failure !== null && <InlineNotice title="The key was not saved">{failure}</InlineNotice>}
        <div className="dialog-actions">
          <span className="dialog-status" role="status">
            {busy ? `Passing the key to ${name}…` : ""}
          </span>
          <Button onClick={cancel}>Cancel</Button>
          <Button variant="prominent" submit disabled={busy || key.trim() === ""}>
            Save
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
