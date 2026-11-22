import { type ReactElement, useState } from "react";

import { PopUpButton } from "../../components";
import { DetailRow } from "./DetailRow";
import { ProviderCommand } from "./ProviderCommand";

const backends = [
  { value: "any", label: "Choose in terminal" },
  { value: "google", label: "Google Gemini" },
  { value: "deepseek", label: "DeepSeek" },
] as const;

type Backend = (typeof backends)[number]["value"];

export function OpenCodeSignIn({
  command,
  version,
}: {
  command: string;
  version: string | null;
}): ReactElement {
  const [backend, setBackend] = useState<Backend>("any");
  let login = command;
  if (backend !== "any") {
    // The 1.x positional argument is a URL. OpenCode 2 accepts an integration ID there.
    if (version?.startsWith("1.")) login = `${command} --provider ${backend}`;
    if (version?.startsWith("2.")) login = `${command} ${backend}`;
  }
  return (
    <>
      <DetailRow
        label="Connect provider"
        value={
          <PopUpButton
            label="OpenCode model provider"
            size="small"
            options={backends}
            value={backend}
            onChange={setBackend}
          />
        }
      />
      <ProviderCommand
        command={login}
        infoTitle="How to sign in to OpenCode"
        info="Run this command in a terminal. OpenCode stores the credentials. Choose Check again in Peer Spec to refresh the model list."
      />
      {backend !== "any" && (
        <p className="settings-secondary">
          {backend === "google"
            ? "Connect Google with a Gemini API key from Google AI Studio."
            : "Connect DeepSeek with your DeepSeek API key."}{" "}
          Enter the key in OpenCode’s terminal prompt. Choose Check again here, then select a model starting
          with <code>{backend}/</code>.
        </p>
      )}
    </>
  );
}
