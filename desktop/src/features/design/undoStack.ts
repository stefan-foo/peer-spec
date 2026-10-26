/**
 * The interface's undo stack of one open design (SPEC-024 REQ-239.2, design §14): the local history
 * entries of the person's own changes made from it, newest last, with a cursor between what is done
 * and what can be redone. Pure; the core undoes and redoes by entry id and refuses what it cannot
 * (the file is no longer as the entry left it, or the entry left local history).
 */

/** One own change on the stack. */
export interface UndoEntry {
  /** The local history entry of the change. */
  entryId: number;
  /** The file it wrote: the design, or a stylesheet a token edit wrote. */
  path: string;
  /** Why the core refused to undo or redo it the last time, or `null`. */
  refused: string | null;
}

/** The stack: `entries[0 … cursor)` are done, `entries[cursor …]` are undone and can be redone. */
export interface UndoStack {
  entries: readonly UndoEntry[];
  cursor: number;
}

export const emptyUndoStack: UndoStack = { entries: [], cursor: 0 };

/** A new own change: it goes on top, and what could be redone is gone. */
export function recorded(stack: UndoStack, entryId: number, path: string): UndoStack {
  const entries = [...stack.entries.slice(0, stack.cursor), { entryId, path, refused: null }];
  return { entries, cursor: entries.length };
}

/** The entry Undo acts on, or `null` when nothing is done. */
export function undoTarget(stack: UndoStack): UndoEntry | null {
  return stack.entries[stack.cursor - 1] ?? null;
}

/** The entry Redo acts on, or `null` when nothing is undone. */
export function redoTarget(stack: UndoStack): UndoEntry | null {
  return stack.entries[stack.cursor] ?? null;
}

function replaced(stack: UndoStack, entryId: number, refused: string | null, cursor: number): UndoStack {
  return {
    entries: stack.entries.map((entry) => (entry.entryId === entryId ? { ...entry, refused } : entry)),
    cursor,
  };
}

/** The newest done entry was undone. */
export function undone(stack: UndoStack, entryId: number): UndoStack {
  return replaced(stack, entryId, null, stack.cursor - 1);
}

/** The oldest undone entry was redone. */
export function redone(stack: UndoStack, entryId: number): UndoStack {
  return replaced(stack, entryId, null, stack.cursor + 1);
}

/** The core refused to undo or redo `entryId`, for `reason`; the control stays disabled with it. */
export function refusedOn(stack: UndoStack, entryId: number, reason: string): UndoStack {
  return replaced(stack, entryId, reason, stack.cursor);
}
