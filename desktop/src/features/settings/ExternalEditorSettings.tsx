import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice } from "../../components";
import { presentationPreferences, updatePresentationPreferences } from "../../ipc/catalog";
import { describeFailure, hasHost } from "../../ipc/host";
import { chooseProgramFile } from "../../ipc/agentSettings";
import { PathText } from "./PathText";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

const info = {
  title: "About the editor",
  details:
    "Open in editor in the View menu, and a clicked file citation, start the program you choose here with the file. Without a choice, the system opens each file with the application it associates with that type. A file Peer Spec cannot preview always offers Open in native app, which uses that association. This choice is saved immediately and starts nothing.",
};

/**
 * The Editor section of General: the program that opens files from the View menu and file
 * citations, chosen in the native file dialog. The empty path is "no choice": the system
 * association opens the file. It saves at once into the presentation preferences, against the
 * values saved at the moment of the change.
 */
export function ExternalEditorSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [chooseFailure, setChooseFailure] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  // Another window saved the presentation preferences.
  const settingsRevision = useSettingsRevision("Presentation");
  const choice = useSavedChoice<string>(async (path) => {
    await updatePresentationPreferences((saved) => ({ ...saved, external_application_path: path }));
  });
  const { load } = choice;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    presentationPreferences()
      .then((saved) => {
        if (current) load(saved.external_application_path);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [load, settingsRevision]);

  const choose = async () => {
    setChooseFailure(null);
    setChoosing(true);
    try {
      const path = await chooseProgramFile("Choose an editor");
      if (path !== null) choice.choose(path);
    } catch (error: unknown) {
      setChooseFailure(describeFailure(error));
    } finally {
      setChoosing(false);
    }
  };

  return (
    <SettingsSection title="Editor" description="The program that opens files from Peer Spec.">
      <SettingsRow label="Open files with" info={info} status={choice.status} onRetry={choice.retry}>
        {choice.value === null || choice.value === "" ? (
          <span className="settings-secondary">Default application</span>
        ) : (
          <PathText path={choice.value} />
        )}
        <Button
          disabled={choice.busy || choosing}
          onClick={() => {
            void choose();
          }}
        >
          Choose…
        </Button>
        {choice.value !== null && choice.value !== "" && (
          <Button
            disabled={choice.busy || choosing}
            onClick={() => {
              choice.choose("");
            }}
          >
            Use default
          </Button>
        )}
      </SettingsRow>
      {chooseFailure !== null && <InlineNotice>{chooseFailure}</InlineNotice>}
      {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
    </SettingsSection>
  );
}
