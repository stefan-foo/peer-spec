import { Icon, IconButton } from "../../components";
import type { useComposerDictation } from "./useComposerDictation";

export function DictationControls({
  dictation,
  disabled,
}: {
  dictation: ReturnType<typeof useComposerDictation>;
  disabled: boolean;
}) {
  const { phase, availability, begin, cancel, finish } = dictation;
  if (phase === "idle") {
    const { support, checking } = availability;
    let tooltip = "Dictate on this device";
    if (checking) tooltip = "Checking on-device speech recognition…";
    else if (availability.installStartedAt !== null && !support?.recognizer)
      tooltip = "Installing the speech pack in Settings → General → Dictation.";
    else if (!support?.recognizer) {
      if (typeof support?.pack === "object")
        tooltip = "Install a speech pack in Settings → General → Dictation.";
      else if (support?.pack === "downloading")
        tooltip = "Speech pack downloading. Check Settings → General → Dictation.";
      else tooltip = "Dictation is unavailable. See Settings → General → Dictation.";
    }
    const unavailable = checking || !support?.recognizer;
    return (
      <IconButton
        size="small"
        variant="borderless"
        label="Dictate"
        tooltipLabel={tooltip}
        icon={<Icon name="dictate" size={14} />}
        disabled={disabled}
        aria-disabled={unavailable || undefined}
        aria-description={unavailable ? tooltip : undefined}
        onClick={unavailable ? undefined : () => void begin()}
      />
    );
  }
  return (
    <span className="composer-dictation-controls" role="group" aria-label="Dictation">
      <span role="status">{phase === "finishing" ? "Finishing…" : "Listening"}</span>
      <IconButton
        size="small"
        label="Cancel dictation"
        tooltipLabel="Cancel dictation and discard the recording"
        icon={<Icon name="close" size={12} />}
        onClick={cancel}
      />
      <IconButton
        size="small"
        variant="prominent"
        label="Stop dictation"
        tooltipLabel="Stop dictation and keep the text"
        icon={<span className="agent-stop-glyph" aria-hidden="true" />}
        disabled={disabled || phase === "finishing"}
        onClick={() => void finish()}
      />
    </span>
  );
}
