import { Button, Icon, IconButton } from "../../components";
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
    else if (availability.installing && !support?.recognizer)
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
    <>
      <Button
        size="small"
        variant="borderless"
        disabled={disabled || phase === "finishing"}
        onClick={() => void finish()}
      >
        {phase === "finishing" ? "Finishing dictation…" : "Finish dictation"}
      </Button>
      <Button size="small" variant="borderless" onClick={cancel}>
        Cancel dictation
      </Button>
    </>
  );
}
