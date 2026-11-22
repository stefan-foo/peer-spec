import { useLayoutEffect, useRef, useState } from "react";

import { describeFailure } from "../../ipc/host";
import type { ProjectionEditor } from "./SkillInput";
import { type DictationRecording, type DictationSupport, localDictationSupport } from "./localDictation";
import { type Projection, editProjectionAt } from "./mentionProjection";

type Pack = Exclude<DictationSupport, { kind: "ready" }>;
type DictationNotice = { severity: "information" | "error"; message: string };

type Phase = "idle" | "checking" | "installing" | "listening" | "finishing";

interface Attempt {
  owner: ProjectionEditor;
  original: Projection;
  start: number;
  end: number;
  recording?: DictationRecording;
}

export function useComposerDictation(editor: ProjectionEditor, projection: Projection, blocked: boolean) {
  const field = useRef<HTMLTextAreaElement>(null);
  const active = useRef<Attempt | null>(null);
  const caret = useRef<{ projection: Projection; position: number; owner: ProjectionEditor } | null>(null);
  const [phase, setPhase] = useState<Phase>("idle");
  const [pack, setPack] = useState<Pack | null>(null);
  const [notice, setNotice] = useState<DictationNotice | null>(null);

  const discard = () => {
    const pending = active.current;
    active.current = null;
    // A late microphone callback must never edit the next draft.
    void pending?.recording?.end(true).catch(() => {});
  };

  useLayoutEffect(() => {
    const pending = caret.current;
    caret.current = null;
    if (pending?.owner === editor && pending.projection === projection && field.current) {
      field.current.focus();
      field.current.setSelectionRange(pending.position, pending.position);
    }
    return () => {
      discard();
      setPhase("idle");
      setPack(null);
      setNotice(null);
    };
  }, [editor, projection, blocked]);

  const cancel = () => {
    discard();
    setPhase("idle");
    setPack(null);
    setNotice(null);
    field.current?.focus();
  };

  const begin = async (choice: "check" | "windows" | "install") => {
    const target = field.current;
    if (blocked || active.current || !target || target.value !== editor.getProjection().text) return;
    const attempt: Attempt = {
      owner: editor,
      original: editor.getProjection(),
      start: target.selectionStart,
      end: target.selectionEnd,
    };
    active.current = attempt;
    setPhase(choice === "install" ? "installing" : "checking");
    setNotice(null);
    try {
      if (choice === "install" && pack?.kind === "install") {
        const installed = await pack.install();
        if (active.current !== attempt) return;
        if (installed) setPack(null);
        setNotice(
          installed
            ? { severity: "information", message: "Speech pack installed." }
            : { severity: "error", message: "Couldn’t install the speech pack." },
        );
        return;
      }
      const support =
        choice === "windows" && pack?.windows
          ? { kind: "ready" as const, start: pack.windows }
          : await localDictationSupport(navigator.language);
      if (active.current !== attempt) return;
      if (support.kind !== "ready") {
        setPack(support);
        setNotice({
          severity: "information",
          message:
            support.kind === "install"
              ? `Install the ${navigator.language} speech pack for on-device dictation.`
              : `Downloading the ${navigator.language} speech pack.`,
        });
        return;
      }
      setPack(null);
      attempt.recording = support.start();
      setPhase("listening");
      const transcript = (await attempt.recording.result).trim();
      if (active.current !== attempt || attempt.owner.getProjection() !== attempt.original) return;
      if (!transcript) {
        setNotice({ severity: "information", message: "No speech detected." });
        target.focus();
        return;
      }
      const text =
        attempt.original.text.slice(0, attempt.start) + transcript + attempt.original.text.slice(attempt.end);
      const edited = editProjectionAt(attempt.original, text, attempt.start + transcript.length);
      active.current = null;
      setPhase("idle");
      // setProjection synchronously notifies the session's subscribers.
      caret.current = { owner: editor, projection: edited.projection, position: edited.caret };
      if (!editor.setProjection(edited.projection)) {
        caret.current = null;
        target.focus();
      }
    } catch (error) {
      if (active.current === attempt) setNotice({ severity: "error", message: describeFailure(error) });
    } finally {
      if (active.current === attempt) {
        active.current = null;
        setPhase("idle");
      }
    }
  };

  const finish = async () => {
    const attempt = active.current;
    if (!attempt?.recording || phase !== "listening") return;
    setPhase("finishing");
    try {
      await attempt.recording.end(false);
    } catch (error) {
      if (active.current !== attempt) return;
      discard();
      setPhase("idle");
      setNotice({ severity: "error", message: describeFailure(error) });
    }
  };

  return { field, phase, pack, notice, begin, cancel, finish };
}
