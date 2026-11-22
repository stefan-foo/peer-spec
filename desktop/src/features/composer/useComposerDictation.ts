import { useLayoutEffect, useRef, useState } from "react";

import { describeFailure } from "../../ipc/host";
import type { ProjectionEditor } from "./SkillInput";
import { useDictationAvailability } from "./dictationAvailability";
import type { DictationRecording } from "./localDictation";
import { type Projection, editProjectionAt } from "./mentionProjection";

type DictationNotice = { severity: "information" | "error"; message: string };

type Phase = "idle" | "listening" | "finishing";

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
  const availability = useDictationAvailability();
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
      setNotice(null);
    };
  }, [editor, projection, blocked]);

  const cancel = () => {
    discard();
    setPhase("idle");
    setNotice(null);
    field.current?.focus();
  };

  const begin = async () => {
    const recognizer = availability.support?.recognizer;
    const target = field.current;
    if (
      blocked ||
      availability.checking ||
      !recognizer ||
      active.current ||
      !target ||
      target.value !== editor.getProjection().text
    )
      return;
    const attempt: Attempt = {
      owner: editor,
      original: editor.getProjection(),
      start: target.selectionStart,
      end: target.selectionEnd,
    };
    active.current = attempt;
    setNotice(null);
    try {
      attempt.recording = recognizer.start();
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

  return { field, phase, availability, notice, begin, cancel, finish };
}
