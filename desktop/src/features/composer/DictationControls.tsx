import { Button, Icon, IconButton } from "../../components";
import type { useComposerDictation } from "./useComposerDictation";

export function DictationControls({
  dictation,
  disabled,
}: {
  dictation: ReturnType<typeof useComposerDictation>;
  disabled: boolean;
}) {
  const { phase, pack, begin, cancel, finish } = dictation;
  if (phase === "idle" && !pack) {
    return (
      <IconButton
        size="small"
        variant="borderless"
        label="Dictate"
        tooltipLabel="Dictate on this device"
        icon={<Icon name="dictate" size={14} />}
        disabled={disabled}
        onClick={() => void begin("check")}
      />
    );
  }
  const waiting = phase === "checking" || phase === "installing" || phase === "finishing";
  let label = "Dictate";
  if (phase === "checking") label = "Checking speech…";
  else if (phase === "installing") label = "Installing speech pack…";
  else if (phase === "finishing") label = "Finishing dictation…";
  else if (phase === "listening") label = "Finish dictation";
  else if (pack?.kind === "install") label = "Install speech pack";
  else if (pack?.kind === "downloading") label = "Check speech pack";
  return (
    <>
      <Button
        size="small"
        variant="borderless"
        disabled={disabled || waiting}
        title={label}
        onClick={() => {
          if (phase === "listening") void finish();
          else void begin(pack?.kind === "install" ? "install" : "check");
        }}
      >
        {label}
      </Button>
      {phase === "idle" && pack?.windows && (
        <Button size="small" variant="borderless" onClick={() => void begin("windows")}>
          Use Windows speech
        </Button>
      )}
      {(phase !== "idle" || pack) && (
        <Button size="small" variant="borderless" onClick={cancel}>
          {phase === "idle" || phase === "installing" ? "Dismiss" : "Cancel dictation"}
        </Button>
      )}
    </>
  );
}
