import { useMemo, useState } from "react";

import { Button, Icon, IconButton, InlineNotice, MenuButton, ModalDialog } from "../../components";
import type { VersionEntry, VersionHistory } from "../../generated/bindings";
import type { ViewedVersion } from "./useVersionHistory";
import { type VersionRow, versionAuthor, versionDays, versionTime } from "./versionHistoryModel";

/** Whether `entry` can be shown: its after side is stored and the file existed after the change. */
function viewable(entry: VersionEntry): boolean {
  return entry.stored && entry.after_revision !== null;
}

/**
 * The Version history panel of a design (SPEC-024 REQ-240, design §26): the versions kept on this
 * device, newest first, sectioned by day, with consecutive own changes folded into expandable groups
 * and the oldest kept version last. Choosing one shows the design as it was (the surface asks the
 * core for a `HistoryVersion` view); the ⋯ menu holds Clear history…, which asks first.
 */
export function VersionHistoryPanel({
  documentName,
  history,
  viewed,
  failure,
  onSelect,
  onOpenDiscussion,
  onClear,
  onClose,
  onDismissFailure,
}: {
  documentName: string;
  history: VersionHistory | null;
  viewed: ViewedVersion | null;
  failure: string | null;
  onSelect: (version: ViewedVersion) => void;
  onOpenDiscussion: (conversationId: string) => void;
  onClear: () => void;
  onClose: () => void;
  onDismissFailure: () => void;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [expanded, setExpanded] = useState<ReadonlySet<number>>(new Set());
  const days = useMemo(() => (history === null ? [] : versionDays(history.entries, new Date())), [history]);
  const oldest = history?.oldest ?? null;

  const entryRow = (entry: VersionEntry) => {
    const selected = viewed?.entryId === entry.entry_id && viewed.side === "After";
    const canView = viewable(entry);
    return (
      <li key={entry.entry_id} className="version-item">
        <button
          type="button"
          className="version-row"
          aria-pressed={selected}
          disabled={!canView}
          title={canView ? undefined : "This version is no longer stored"}
          onClick={() => {
            onSelect({ entryId: entry.entry_id, side: "After", recordedAt: entry.recorded_at });
          }}
        >
          <span className="version-who">{versionAuthor(entry)}</span>
          <span className="version-time">{versionTime(entry.recorded_at)}</span>
          <span className="version-summary">
            {entry.summary}
            {entry.undone ? " (undone)" : ""}
          </span>
        </button>
        {entry.conversation_id !== null && (
          <button
            type="button"
            className="version-link"
            onClick={() => {
              if (entry.conversation_id !== null) onOpenDiscussion(entry.conversation_id);
            }}
          >
            Discussion
          </button>
        )}
      </li>
    );
  };

  const row = (item: VersionRow) => {
    if (item.kind === "entry") return entryRow(item.entry);
    const open = expanded.has(item.id);
    const newest = item.entries[0];
    const earliest = item.entries[item.entries.length - 1];
    if (newest === undefined || earliest === undefined) return null;
    return (
      <li key={item.id} className="version-item">
        <button
          type="button"
          className="version-row"
          aria-expanded={open}
          onClick={() => {
            setExpanded((current) => {
              const next = new Set(current);
              if (!next.delete(item.id)) next.add(item.id);
              return next;
            });
          }}
        >
          <span className="version-who">{versionAuthor(newest)}</span>
          <span className="version-time">{`${versionTime(earliest.recorded_at)}–${versionTime(newest.recorded_at)}`}</span>
          <span className="version-summary">
            <Icon name={open ? "disclosureExpanded" : "disclosure"} size={10} /> {String(item.entries.length)} changes
          </span>
        </button>
        {open && <ul className="version-list version-nested">{item.entries.map(entryRow)}</ul>}
      </li>
    );
  };

  return (
    <aside className="design-side-panel version-panel" aria-label="Version history">
      <header className="version-header">
        <h2 className="version-title">Version history</h2>
        <MenuButton
          label="More version history actions"
          icon={<Icon name="more" size={14} />}
          variant="borderless"
          size="small"
          open={menuOpen}
          onOpenChange={setMenuOpen}
          actions={[
            {
              label: "Clear history…",
              onSelect: () => {
                setConfirming(true);
              },
            },
          ]}
        />
        <IconButton size="small" label="Close" icon={<Icon name="close" size={12} />} onClick={onClose} />
      </header>
      {failure !== null && (
        <InlineNotice title="Couldn’t complete that" onDismiss={onDismissFailure} density="compact">
          {failure}
        </InlineNotice>
      )}
      <div className="version-body">
        {history !== null && history.entries.length === 0 && <p className="version-empty">No versions kept</p>}
        {days.map((day) => (
          <section key={day.label} className="version-day">
            <h3 className="version-day-label">{day.label}</h3>
            <ul className="version-list">{day.rows.map(row)}</ul>
          </section>
        ))}
        {oldest !== null && (
          <section className="version-day">
            <ul className="version-list">
              <li className="version-item">
                <button
                  type="button"
                  className="version-row"
                  aria-pressed={viewed?.entryId === oldest.entry_id && viewed.side === "Before"}
                  disabled={!oldest.stored}
                  title={oldest.stored ? undefined : "This version is no longer stored"}
                  onClick={() => {
                    onSelect({ entryId: oldest.entry_id, side: "Before", recordedAt: null });
                  }}
                >
                  <span className="version-who">Oldest kept version</span>
                </button>
              </li>
            </ul>
          </section>
        )}
      </div>
      {confirming && (
        <ModalDialog
          title="Clear version history?"
          onCancel={() => {
            setConfirming(false);
          }}
          dismissOnOutsidePress
        >
          <div className="dialog-form">
            <p className="dialog-note">
              Remove every kept version of {documentName} on this device. The file, its discussions and change
              cards stay.
            </p>
            <div className="dialog-actions">
              <Button
                onClick={() => {
                  setConfirming(false);
                }}
              >
                Cancel
              </Button>
              <Button
                variant="prominent"
                onClick={() => {
                  setConfirming(false);
                  onClear();
                }}
              >
                Clear history
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
    </aside>
  );
}
