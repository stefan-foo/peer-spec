import { type ReactElement, useCallback, useEffect, useId, useRef, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import {
  Button,
  Icon,
  InfoButton,
  InlineNotice,
  LoadingStatus,
  useFocusAfterBusy,
  useModalDialog,
} from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { conversationSnapshot } from "../../ipc/discussions";
import { useDiscussionActions, useDiscussionScope } from "../discussions/DiscussionsContext";
import { ActivityOptions } from "./ActivityOptions";
import { AgentModeNote, AgentModePicker, EditingFailures } from "./AgentModePicker";
import { useActivityPresenter } from "./ActivityPresenter";
import { agentModeInfo, modeDescription, modeName } from "./editingModel";
import { JobDetail } from "./JobDetail";
import { EditingPausedNotice } from "./QueuePausedNotice";
import { RequestList } from "./RequestList";
import { type EditingState, useSpecificationEditing } from "./useEditing";

import "./activity.css";

/** Today's queue and history as a dialog, opened explicitly from Agent Status or a receipt. */
export function ActivityPanel() {
  const presenter = useActivityPresenter();
  const { specificationId } = useDiscussionScope();
  const editing = useSpecificationEditing(specificationId);
  const toggleActivity = useCallback(() => {
    presenter?.toggle();
  }, [presenter]);
  // Edit history belongs to a specification, so the command acts (and the palette offers it) only with one.
  useAppCommand("show_activity", toggleActivity, specificationId !== null && presenter !== null);
  return presenter?.open === true && specificationId !== null ? (
    <ActivityDialog editing={editing} specificationId={specificationId} />
  ) : null;
}

function ActivityDialog({
  editing,
  specificationId,
}: {
  editing: EditingState;
  specificationId: string;
}): ReactElement | null {
  const presenter = useActivityPresenter();
  const discussions = useDiscussionActions();
  const popover = useRef<HTMLDialogElement>(null);
  const detail = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [optionsOpen, setOptionsOpen] = useState(false);
  const [revising, setRevising] = useState(false);
  const [navigationFailure, setNavigationFailure] = useState<string | null>(null);
  const focused = useRef(false);
  const { activity, busy } = editing;
  useFocusAfterBusy(busy);

  const close = useCallback(() => {
    presenter?.close();
  }, [presenter]);
  // A press outside closes Edit history, unless its settings or a revised request hold a draft.
  const dialogHandlers = useModalDialog(popover, {
    onCancel: close,
    dismissOnOutsidePress: !optionsOpen && !revising,
  });

  // The list takes focus once the requests are shown, so the keyboard reaches them at once.
  const loaded = activity !== null;
  const hasJobs = activity !== null && activity.jobs.length > 0;
  useEffect(() => {
    if (!loaded || focused.current) return;
    focused.current = true;
    const target =
      popover.current?.querySelector<HTMLElement>('[role="listbox"]') ?? popover.current ?? undefined;
    target?.focus();
  }, [loaded, hasJobs]);

  const selectedId =
    activity?.jobs.some((job) => job.job_id === presenter?.selectedJobId) === true
      ? (presenter?.selectedJobId ?? null)
      : null;
  const selected = activity?.jobs.find((job) => job.job_id === selectedId) ?? null;

  const goToChat = (job: EditingJob): void => {
    setNavigationFailure(null);
    // The discussion is read first, so a deleted one reports why instead of opening nothing.
    conversationSnapshot(job.conversation_id).then(
      () => {
        discussions.openDiscussionIn(specificationId, job.conversation_id);
        close();
      },
      (error: unknown) => {
        setNavigationFailure(describeFailure(error));
      },
    );
  };

  const showRevised = (newId: string): void => {
    presenter?.select(newId);
    // The superseded request's detail goes away with the revision; focus stays in the panel.
    window.requestAnimationFrame(() => {
      detail.current?.focus({ preventScroll: true });
    });
  };

  return (
    <dialog
      ref={popover}
      className="activity-panel modal-sheet"
      aria-labelledby={titleId}
      data-tauri-drag-region="false"
      {...dialogHandlers}
    >
      <div className="activity-panel-close">
        <Button variant="borderless" size="small" onClick={close}>
          Close
        </Button>
      </div>
      {activity === null ? (
        <>
          <h2 id={titleId} className="ps-visually-hidden">
            Edit history
          </h2>
          {editing.loadFailure === null ? (
            <div className="activity-empty">
              <LoadingStatus>Loading activity…</LoadingStatus>
            </div>
          ) : (
            <div className="activity-notices">
              <EditingFailures editing={editing} />
            </div>
          )}
        </>
      ) : (
        <>
          <ActivityHeader
            editing={editing}
            titleId={titleId}
            onOpenOptions={() => {
              setOptionsOpen(true);
            }}
          />
          <EditingPausedNotice editing={editing} onShowRequest={(jobId) => presenter?.select(jobId)} />
          <hr className="activity-rule" />
          {activity.jobs.length === 0 ? (
            <EmptyState
              title="No activity yet"
              detail="Agent requests for this specification will appear here."
            />
          ) : (
            <div className="activity-body">
              <RequestList
                editing={editing}
                selectedId={selectedId}
                onSelect={(jobId) => {
                  presenter?.select(jobId);
                }}
              />
              <div ref={detail} className="activity-detail" tabIndex={-1} aria-label="Request details">
                {selected === null ? (
                  <EmptyState
                    title="Select a request"
                    detail="Inspect its instruction, progress and outcome."
                  />
                ) : (
                  <JobDetail
                    key={selected.job_id}
                    job={selected}
                    editing={editing}
                    onGoToChat={goToChat}
                    onRevised={showRevised}
                    onRevisingChange={setRevising}
                  />
                )}
              </div>
            </div>
          )}
          <div className="activity-notices">
            <EditingFailures editing={editing} />
            {navigationFailure !== null && (
              <InlineNotice
                onDismiss={() => {
                  setNavigationFailure(null);
                }}
              >
                {navigationFailure}
              </InlineNotice>
            )}
            {editing.dispatchFailure !== null && (
              <InlineNotice severity="warning" title="The queue stopped dispatching work">
                {`${editing.dispatchFailure} Resume the queue to continue.`}
              </InlineNotice>
            )}
          </div>
          {optionsOpen && (
            <ActivityOptions
              editing={editing}
              onClose={() => {
                setOptionsOpen(false);
              }}
            />
          )}
        </>
      )}
    </dialog>
  );
}

function ActivityHeader({
  editing,
  titleId,
  onOpenOptions,
}: {
  editing: EditingState;
  titleId: string;
  onOpenOptions: () => void;
}): ReactElement | null {
  const { activity, actions, busy } = editing;
  if (activity === null) return null;
  const ordered = activity.effective_mode !== "ParallelSessions";

  return (
    <div className="activity-header">
      <div className="activity-header-text" aria-live="polite">
        <h2 id={titleId} className="activity-title">
          Edit history
        </h2>
        <p className="activity-caption">{modeDescription(activity.effective_mode)}</p>
        {activity.mode_change_pending && (
          <p className="activity-caption">{`Next mode: ${modeName(activity.selected_mode)} · Finishing existing work`}</p>
        )}
      </div>
      <div className="activity-header-controls">
        <div className="activity-mode">
          <span>Agent mode</span>
          <AgentModePicker editing={editing} size="small" />
          <InfoButton title={agentModeInfo.title} details={agentModeInfo.details} />
        </div>
        <div className="activity-header-buttons">
          {ordered && !activity.paused && (
            <Button
              size="small"
              disabled={busy}
              title="Pause after the current request"
              onClick={() => {
                void actions?.pause();
              }}
            >
              Pause
            </Button>
          )}
          <Button
            size="small"
            aria-haspopup="dialog"
            title="Options for this specification"
            onClick={onOpenOptions}
          >
            <Icon name="settings" size={12} />
            Options
          </Button>
        </div>
        <AgentModeNote editing={editing} />
      </div>
    </div>
  );
}

function EmptyState({ title, detail }: { title: string; detail: string }): ReactElement {
  return (
    <div className="activity-empty">
      <Icon name="activity" size={28} />
      <p className="activity-empty-title">{title}</p>
      <p>{detail}</p>
    </div>
  );
}
