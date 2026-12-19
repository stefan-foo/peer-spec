import { Button, Progress } from "../../components";
import { useSecondClock } from "../../components/useMinuteClock";
import { currentPlatform } from "../../theme/platform";
import { workClock } from "../agent/workLineModel";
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

function InstallElapsed({ since }: { since: number }) {
  const now = useSecondClock();
  return <small role="timer">{workClock(now.getTime() - since)} elapsed</small>;
}

/** Shows the local recognizer the composer will use and installs browser speech packs on request. */
export function DictationSettings() {
  const { language, support, checking, installStartedAt, failure } = useDictationAvailability();
  const installing = installStartedAt !== null;
  const inProgress = installing || support?.pack === "downloading";
  const recognition = support?.recognizer;
  let description = "Checking installed speech languages…";
  if (support) {
    if (inProgress) {
      const pack = languageName(language);
      description = installing
        ? `Installing the ${pack} speech pack…`
        : `Downloading the ${pack} speech pack…`;
      if (recognition?.source === "windows")
        description += ` You can dictate in ${languageName(recognition.language)} with Windows speech recognition now.`;
    } else if (recognition) {
      const installed = languageName(recognition.language);
      description =
        recognition.source === "windows"
          ? `Dictation uses the installed Windows speech recognizer for ${installed}.`
          : `On-device speech pack installed for ${installed}.`;
    } else if (typeof support.pack === "object")
      description = `Install the ${languageName(language)} pack to dictate on this device.`;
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
        description={<span role="status">{description}</span>}
        {...(error ? { status: { kind: "failed" as const, message: error } } : {})}
      >
        {inProgress && (
          <>
            <Progress label="Speech pack installation" value={null} total={null} />
            {installStartedAt !== null && <InstallElapsed since={installStartedAt} />}
          </>
        )}
        {!inProgress && typeof support?.pack === "object" && (
          <Button disabled={checking} onClick={() => void installDictationPack()}>
            {recognition ? `Install optional ${languageName(language)} pack` : "Install speech pack"}
          </Button>
        )}
        {!inProgress && ((!recognition && typeof support?.pack !== "object") || error) && (
          <Button disabled={checking} onClick={() => void checkDictation()}>
            Check again
          </Button>
        )}
      </SettingsRow>
    </SettingsSection>
  );
}
