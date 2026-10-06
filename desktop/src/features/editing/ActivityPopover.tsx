import {
  type KeyboardEvent,
  type ReactElement,
  type RefObject,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";

import {
  Button,
  Icon,
  IconButton,
  InfoButton,
  InlineNotice,
  LoadingStatus,
  MenuButton,
  useFocusAfterBusy,
} from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { EditingJob } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { conversationSnapshot } from "../../ipc/discussions";
import { useDiscussions } from "../discussions/DiscussionsContext";
import { ActivityOptions } from "./ActivityOptions";
import { AgentModeNote, AgentModePicker, EditingFailures } from "./AgentModePicker";
import { useActivityPresenter } from "./ActivityPresenter";
import {
  agentModeInfo,
  blockerDescription,
  modeDescription,
  modeName,
  nextContextLabel,
  skipLabel,
  workerContextChoices,
} from "./editingModel";
import { JobDetail } from "./JobDetail";
import { RequestList } from "./RequestList";
import { type EditingState, useSpecificationEditing } from "./useEditing";

import "./activity.css";

/**
 * The toolbar's Activity button and the popover under it (`agent.md` §2): a 720 by 520 panel for
 * the selected specification's agent mode, request queue and options. It is the same state the
 * composers' receipts and Settings show, from the core, refreshed by `EditingChanged` notices and
 * never polled. The button is disabled while no specification is selected, and shows a warning
 * dot while a request needs attention. The popover is a non-modal dialog: Escape closes it and
 * returns focus to the button; so does a click outside it or focus leaving it.
 */
export function ActivityButton(): ReactElement {
  const presenter = useActivityPresenter();
  const { specificationId } = useDiscussions();
  const editing = useSpecificationEditing(specificationId);
  const button = useRef<HTMLButtonElement>(null);
  const open = presenter?.open === true && specificationId !== null;
  const attention = editing.activity?.jobs.some((job) => job.needs_attention) === true;
  return (
    <>
      <IconButton
        ref={button}
        variant="toolbar"
        label={attention ? "Activity, a request needs attention" : "Activity"}
        icon={
          <span className="activity-button-icon">
            <Icon name="activity" />
            {attention && <span className="activity-attention-dot" aria-hidden="true" />}
          </span>
        }
        aria-haspopup="dialog"
        aria-expanded={open}
        disabled={presenter === null || specificationId === null}
        onClick={() => {
          presenter?.toggle();
        }}
      />
      {open && <ActivityPopover editing={editing} specificationId={specificationId} anchor={button} />}
    </>
  );
}

function ActivityPopover({
  editing,
  specificationId,
  anchor,
}: {
  editing: EditingState;
  specificationId: string;
  anchor: RefObject<HTMLButtonElement | null>;
}): ReactElement | null {
  const presenter = useActivityPresenter();
  const discussions = useDiscussions();
  const popover = useRef<HTMLDivElement>(null);
  const detail = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [optionsOpen, setOptionsOpen] = useState(false);
  const [contextOpen, setContextOpen] = useState(false);
  const [navigationFailure, setNavigationFailure] = useState<string | null>(null);
  const focused = useRef(false);
  const { activity, busy } = editing;
  useFocusAfterBusy(busy);

  const close = useCallback(
    (restoreFocus: boolean) => {
      presenter?.close();
      if (restoreFocus) anchor.current?.focus();
    },
    [presenter, anchor],
  );
  const dismissOutside = useCallback(() => {
    presenter?.close();
  }, [presenter]);
  useDismissOnOutsidePress(true, popover, anchor, dismissOutside);
  useAnchoredOverlay(true, popover, anchor, "end", 6);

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
    conversationSnapshot(job.conversation_id).then(
      (snapshot) => {
        discussions.openDiscussionIn(specificationId, job.conversation_id, snapshot.conversation.scope);
        close(false);
      },
      (error: unknown) => {
        setNavigationFailure(describeFailure(error));
      },
    );
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>): void => {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    // A modal question (Run now) and the options panel take Escape for themselves.
    if (event.target instanceof Element && event.target.closest("dialog") !== null) return;
    event.preventDefault();
    event.stopPropagation();
    close(true);
  };

  const showRevised = (newId: string): void => {
    presenter?.select(newId);
    // The superseded request's detail goes away with the revision; focus stays in the panel.
    window.requestAnimationFrame(() => {
      detail.current?.focus({ preventScroll: true });
    });
  };

  return (
    <div
      ref={popover}
      className="activity-popover"
      // The popover hangs in the title bar, whose drag region would otherwise drag the window from its text.
      data-tauri-drag-region="false"
      role="dialog"
      aria-labelledby={titleId}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      onBlur={(event) => {
        const next = event.relatedTarget;
        if (next instanceof Node && !popover.current?.contains(next) && anchor.current !== next) {
          presenter?.close();
        }
      }}
    >
      {activity === null ? (
        <>
          <h2 id={titleId} className="ps-visually-hidden">
            Activity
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
            contextOpen={contextOpen}
            onContextOpenChange={setContextOpen}
          />
          {activity.blocker !== null && activity.blocker.job_ids[0] !== undefined && (
            <BlockerBar editing={editing} onShow={(jobId) => presenter?.select(jobId)} />
          )}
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
    </div>
  );
}

function ActivityHeader({
  editing,
  titleId,
  onOpenOptions,
  contextOpen,
  onContextOpenChange,
}: {
  editing: EditingState;
  titleId: string;
  onOpenOptions: () => void;
  contextOpen: boolean;
  onContextOpenChange: (open: boolean) => void;
}): ReactElement | null {
  const { activity, actions, busy } = editing;
  if (activity === null) return null;
  const ordered = activity.effective_mode !== "ParallelSessions";
  const workerMode = activity.selected_mode === "SingleWorker" && activity.effective_mode === "SingleWorker";
  const compactUnavailable = activity.compact_context === "Unavailable";
  const showsReason = ordered && activity.reason !== null && activity.blocker?.kind !== "NeedsAttention";

  return (
    <div className="activity-header">
      <div className="activity-header-text" aria-live="polite">
        <h2 id={titleId} className="activity-title">
          Activity
        </h2>
        <p className="activity-caption">{modeDescription(activity.effective_mode)}</p>
        {activity.mode_change_pending && (
          <p className="activity-caption">{`Next mode: ${modeName(activity.selected_mode)} · Finishing existing work`}</p>
        )}
        {showsReason && <p className="activity-caption">{activity.reason}</p>}
        {workerMode && activity.next_context_action !== null && (
          <p className="activity-caption">{`Next worker request: ${nextContextLabel(activity.next_context_action)}`}</p>
        )}
        {workerMode && compactUnavailable && (
          <p className="activity-caption">Compaction is not available for this worker’s provider.</p>
        )}
      </div>
      <div className="activity-header-controls">
        <div className="activity-mode">
          <span>Agent mode</span>
          <AgentModePicker editing={editing} size="small" />
          <InfoButton title={agentModeInfo.title} details={agentModeInfo.details} />
        </div>
        <div className="activity-header-buttons">
          {ordered && (
            <Button
              size="small"
              disabled={busy}
              title={activity.paused ? "Resume queued work" : "Pause after the current request"}
              onClick={() => {
                void (activity.paused ? actions?.resume() : actions?.pause());
              }}
            >
              {activity.paused ? "Resume" : "Pause"}
            </Button>
          )}
          {workerMode && (
            <MenuButton
              label="Worker context for the next submitted request"
              icon={<Icon name="refresh" size={14} />}
              variant="borderless"
              size="small"
              align="end"
              disabled={busy}
              open={contextOpen}
              onOpenChange={onContextOpenChange}
              actions={workerContextChoices(activity).map((choice) => ({
                label: choice.label,
                checked: choice.checked,
                disabled: choice.disabled,
                onSelect: () => {
                  void actions?.nextContext(choice.compact);
                },
              }))}
            />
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

function BlockerBar({
  editing,
  onShow,
}: {
  editing: EditingState;
  onShow: (jobId: string) => void;
}): ReactElement | null {
  const { activity, actions, busy } = editing;
  const blocker = activity?.blocker ?? null;
  const first = blocker?.job_ids[0];
  if (activity === null || blocker === null || first === undefined) return null;
  return (
    <div className="activity-blocker">
      <span className="activity-blocker-text">
        <Icon name="error" size={14} />
        <span role="status">{blockerDescription(blocker, activity.jobs)}</span>
      </span>
      <span className="activity-pane-spacer" />
      <Button
        size="small"
        onClick={() => {
          onShow(first);
        }}
      >
        Show request
      </Button>
      {/* Only ended requests can be skipped; recovery and resubmission need the person's own action. */}
      {blocker.kind === "NeedsAttention" && (
        <Button
          size="small"
          disabled={busy}
          title="Mark these requests as skipped and resume the queue. Requests that depend on them remain blocked."
          onClick={() => {
            void actions?.resume(true);
          }}
        >
          {skipLabel(blocker)}
        </Button>
      )}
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
