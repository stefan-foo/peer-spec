import { Button } from "../../components";
import { currentPlatform } from "../../theme/platform";
import {
  checkDictation,
  installDictationPack,
  useDictationAvailability,
} from "../composer/dictationAvailability";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

export const dictationSearchTerms = ["Dictation", "Speech recognition", "Speech pack", "Microphone"];

const languageNames = new Intl.DisplayNames(undefined, { type: "language" });
const languageName = (tag: string) => languageNames.of(tag) ?? tag;

/** Shows the local recognizer the composer will use and installs browser speech packs on request. */
export function DictationSettings() {
  const { language, support, checking, installing, failure } = useDictationAvailability();
  const recognition = support?.recognizer;
  let description = "Checking installed speech languages…";
  if (support) {
    if (recognition) {
      const installed = languageName(recognition.language);
      description =
        recognition.source === "windows"
          ? `Dictation uses the installed Windows speech recognizer for ${installed}.`
          : `On-device speech pack installed for ${installed}.`;
    } else if (typeof support.pack === "object")
      description = `Install the ${languageName(language)} pack to dictate on this device.`;
    else if (support.pack === "downloading")
      description = `Downloading the ${languageName(language)} speech pack…`;
    else if (support.windowsFailure !== null)
      description = "Couldn’t check installed Windows speech languages.";
    else if (currentPlatform === "windows")
      description = `To add speech recognition for ${languageName(language)}, open Windows Settings → Time & language → Language & region → Language options.`;
    else description = `On-device speech recognition is unavailable for ${languageName(language)}.`;
  } else if (failure) description = "Couldn’t check installed speech languages.";
  const error = failure ?? support?.windowsFailure;
  return (
    <SettingsSection title="Dictation">
      <SettingsRow
        label="Speech recognition"
        searchTerms={dictationSearchTerms}
        description={description}
        {...(error ? { status: { kind: "failed" as const, message: error } } : {})}
      >
        {typeof support?.pack === "object" && (
          <Button disabled={checking || installing} onClick={() => void installDictationPack()}>
            {installing
              ? "Installing…"
              : recognition
                ? `Install optional ${languageName(language)} pack`
                : "Install speech pack"}
          </Button>
        )}
        {((!recognition && typeof support?.pack !== "object") || error) && (
          <Button disabled={checking || installing} onClick={() => void checkDictation()}>
            Check again
          </Button>
        )}
      </SettingsRow>
    </SettingsSection>
  );
}
