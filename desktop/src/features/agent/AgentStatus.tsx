import { useCallback, useEffect, useId, useRef, useState } from "react";

import { commandShortcutLabel, useAppCommand } from "../../app/appCommands";
import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton, InlineNotice, WorkingText, useMinuteClock } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { DiscussionInboxRow } from "../../generated/bindings";
import { stopAgent } from "../../ipc/agentRuns";
import { conversationSnapshot, markDiscussionsRead } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
import { ActivityPanel } from "../editing/ActivityPopover";
import { useActivityPresenter } from "../editing/ActivityPresenter";
import { EditingFailures } from "../editing/EditingFailures";
import { EditingPausedNotice } from "../editing/QueuePausedNotice";
import { useSpecificationEditing } from "../editing/useEditing";
import { useHome } from "../home/HomeState";
import { InboxRow } from "../home/InboxRow";
import { agentStatusModel, agentStatusSections, replyReadTargets } from "./agentStatusModel";
import { AppViewApproval, useAppViewApprovals } from "./AppViewApproval";
import { isActiveStatus } from "./runPresentation";
import { useAgentRun } from "./useRunData";
import { useRunWork } from "./useRunWork";
import { workLineModel } from "./workLineModel";
import { useSecondClock } from "../../components/useMinuteClock";

import "./agentStatus.css";

/** One explicit agent entry point; incoming replies only refresh state, never open or focus UI. */
export function AgentStatus({
  specificationId,
  onOpen,
}: {
  specificationId: string | null;
  onOpen: (item: DiscussionInboxRow) => void;
}) {
  const { waiting } = useHome();
  const screenshots = useAppViewApprovals();
  const editing = useSpecificationEditing(specificationId);
  const presenter = useActivityPresenter();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const now = useMinuteClock();
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const toggle = useCallback(() => {
    setOpen((held) => !held);
  }, []);
  useAppCommand("show_notifications", toggle);
  useDismissOnOutsidePress(open, popover, button, close);
  useAnchoredOverlay(open, popover, button, "end", 6);
  // Focus only follows an explicit open action, never a data update.
  useEffect(() => {
    if (open) popover.current?.focus();
  }, [open]);

  const { inbox, replies } = waiting;
  // The attention count is Home's one core count, so the toolbar and the sidebar never disagree.
  const model =
    inbox !== null && replies !== null ? agentStatusModel(waiting.count, inbox.counts.working) : null;
  const sections = inbox !== null && replies !== null ? agentStatusSections(inbox, replies) : null;
  const screenshotCount = screenshots.requests.length;
  const screenshotLabel =
    screenshotCount === 0
      ? ""
      : `${String(screenshotCount)} screenshot ${screenshotCount === 1 ? "approval" : "approvals"} pending`;
  const statusLabel = [model?.text, screenshotLabel].filter(Boolean).join(", ");
  const targets = replies === null ? [] : replyReadTargets(replies.items);
  const openRow = (item: DiscussionInboxRow) => {
    close();
    onOpen(item);
  };
  const showHistory = (jobId?: string) => {
    close();
    presenter?.show(jobId);
  };
  const markRead = async () => {
    setBusy(true);
    setFailure(null);
    try {
      await markDiscussionsRead(targets);
      waiting.refresh();
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setBusy(false);
    }
  };
  return (
    <span className="agent-status" data-state={model?.kind ?? "loading"}>
      <span className="agent-status-fit">
        <button
          ref={button}
          type="button"
          className="agent-status-button"
          data-state={model?.kind ?? "loading"}
          data-screenshot-approval={screenshotCount > 0 || undefined}
          aria-label={`Agent work${statusLabel === "" ? "" : `, ${statusLabel}`}`}
          title={`Agent work${statusLabel === "" ? "" : `: ${statusLabel.replace(" · ", ", ")}`} · ${commandShortcutLabel("show_notifications")}`}
          aria-haspopup="dialog"
          aria-expanded={open}
          onClick={toggle}
        >
          {model === null || model.kind === "idle" ? (
            screenshotCount === 0 && (
              <span className="agent-status-glyph">
                <Icon name="agent" />
              </span>
            )
          ) : (
            <>
              {model.needsYou > 0 && (
                <span className="agent-status-segment" data-kind="needs-you">
                  <span className="agent-status-dot" aria-hidden="true" />
                  <span className="agent-status-words">{String(model.needsYou)} need you</span>
                  <span className="agent-status-count">{model.needsYou}</span>
                </span>
              )}
              {model.running > 0 && (
                <span className="agent-status-segment" data-kind="running">
                  <span className="agent-status-words">
                    <WorkingText>{`${String(model.running)} working`}</WorkingText>
                  </span>
                  <span className="agent-status-count">{model.running}</span>
                </span>
              )}
            </>
          )}
          {screenshotCount > 0 && (
            <span className="agent-status-screenshot-indicator" aria-hidden="true">
              <Icon name="image" size={14} />
            </span>
          )}
        </button>
      </span>
      <span className="ps-visually-hidden" role="status">
        {screenshotLabel}
      </span>
      {open && (
        <div
          ref={popover}
          className="agent-status-popover"
          popover="manual"
          role="dialog"
          aria-labelledby={titleId}
          data-tauri-drag-region="false"
          tabIndex={-1}
          onKeyDown={(event) => {
            if (event.key === "Escape" && !event.defaultPrevented) {
              event.preventDefault();
              close();
              button.current?.focus();
            }
          }}
        >
          <header className="agent-status-header">
            <h2 id={titleId}>Agent work</h2>
            <span className="agent-status-scope">all projects</span>
            <IconButton
              variant="toolbar"
              size="small"
              label="Close"
              shortcut="Esc"
              icon={<Icon name="close" />}
              onClick={() => {
                close();
                button.current?.focus();
              }}
            />
          </header>
          {waiting.failure !== null && (
            <InlineNotice title="Couldn’t read agent status">{waiting.failure}</InlineNotice>
          )}
          {failure !== null && <InlineNotice>{failure}</InlineNotice>}
          {screenshots.failure !== null && (
            <InlineNotice title="Couldn’t read screenshot requests">{screenshots.failure}</InlineNotice>
          )}
          {screenshotCount > 0 && (
            <section aria-label="Screenshot approvals">
              <h3>Screenshot approvals</h3>
              <div className="agent-status-screenshot-approvals">
                {screenshots.requests.map((request) => (
                  <AppViewApproval
                    key={request.request_id}
                    request={request}
                    showConversation
                    onDecided={screenshots.refresh}
                  />
                ))}
              </div>
            </section>
          )}
          {sections === null && waiting.failure === null && <p>Loading agent status…</p>}
          {sections !== null && (
            <>
              {sections.needsYou.length === 0 && sections.working.length === 0 && screenshotCount === 0 && (
                <p>Nothing needs your attention</p>
              )}
              {sections.needsYou.length > 0 && (
                <section aria-label="Needs you">
                  <h3>Needs you · {sections.needsYou.length}</h3>
                  <ul className="home-waiting-list">
                    {sections.needsYou.map((item) => (
                      <li key={item.discussion.id}>
                        <InboxRow item={item} now={now} onOpen={openRow} />
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {sections.working.length > 0 && (
                <section aria-label="Working">
                  <h3>Working · {inbox?.counts.working ?? sections.working.length}</h3>
                  <ul className="home-waiting-list">
                    {sections.working.map((item) => (
                      <WorkingRow
                        key={item.discussion.id}
                        item={item}
                        now={now}
                        onOpen={openRow}
                        // Edit history shows the shown specification only.
                        {...(presenter !== null && item.specification_id === specificationId
                          ? { onShowHistory: showHistory }
                          : {})}
                      />
                    ))}
                  </ul>
                </section>
              )}
              {sections.replies.length > 0 && (
                <section aria-label="Replies">
                  <div className="agent-status-section-heading">
                    <h3>Replies</h3>
                    <Button
                      size="small"
                      variant="borderless"
                      disabled={busy || targets.length === 0}
                      onClick={() => {
                        void markRead();
                      }}
                    >
                      Mark replies read
                    </Button>
                  </div>
                  <ul className="home-waiting-list">
                    {sections.replies.map((item) => (
                      <li key={item.discussion.id}>
                        <InboxRow item={item} now={now} onOpen={openRow} />
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {waiting.more && (
                <Button size="small" variant="borderless" onClick={waiting.showMore}>
                  Show more discussions
                </Button>
              )}
            </>
          )}
          {specificationId !== null && (
            <footer>
              {editing.activity !== null &&
                editing.activity.effective_mode !== "ParallelSessions" &&
                !editing.activity.paused && (
                  <Button
                    size="small"
                    disabled={editing.busy}
                    onClick={() => {
                      void editing.actions?.pause();
                    }}
                  >
                    Pause
                  </Button>
                )}
              <EditingPausedNotice editing={editing} onShowRequest={showHistory} />
              <EditingFailures editing={editing} />
              <Button
                size="small"
                onClick={() => {
                  showHistory();
                }}
              >
                Edit history…
              </Button>
            </footer>
          )}
        </div>
      )}
      <ActivityPanel />
    </span>
  );
}

const conversationKey = (id: string) => entityKeys.conversation(id);

/**
 * Stop is offered only for the discussion's own active run, as its composer offers it. A running
 * edit request also offers, on hover or focus, to show it in Edit history.
 */
function WorkingRow({
  item,
  now,
  onOpen,
  onShowHistory,
}: {
  item: DiscussionInboxRow;
  now: Date;
  onOpen: (item: DiscussionInboxRow) => void;
  /** Opens Edit history on a request; absent where Edit history cannot show this row's specification. */
  onShowHistory?: (jobId: string) => void;
}) {
  const { cache } = useWorkbenchData();
  const editing = useSpecificationEditing(item.specification_id);
  const worker = editing.activity?.jobs.find(
    (job) =>
      job.conversation_id === item.discussion.id &&
      job.mode === "SingleWorker" &&
      isActiveStatus(job.run.status),
  );
  // The running request Edit history can show, when this row's specification is the shown one.
  const historyRequest =
    onShowHistory === undefined
      ? undefined
      : editing.activity?.jobs.find(
          (job) => job.conversation_id === item.discussion.id && job.state === "Running",
        );
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const { run: workerRun } = useAgentRun(worker?.run.run_id ?? null);
  const stopRunId = workerRun !== null && isActiveStatus(workerRun.status) ? workerRun.run_id : activeRunId;
  const [failure, setFailure] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);
  const work = useRunWork(stopRunId);
  const clock = useSecondClock();
  const elapsed = workLineModel("Running", work?.steps ?? null, clock.getTime()).elapsed;
  const refresh = useCoalescedRead(item.discussion.id, conversationKey, async (id, current) => {
    try {
      const snapshot = await conversationSnapshot(id);
      if (current()) {
        setActiveRunId(snapshot.active_run_id);
        setFailure(null);
      }
    } catch (error: unknown) {
      if (current()) setFailure(describeFailure(error));
    }
  });
  // The run's own notices end the Stop offer when the turn settles.
  useEffect(
    () => (activeRunId === null ? undefined : cache.subscribe(entityKeys.run(activeRunId), refresh)),
    [cache, activeRunId, refresh],
  );
  const stop = async (runId: string) => {
    setStopping(true);
    try {
      await stopAgent(runId);
      refresh();
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setStopping(false);
    }
  };
  return (
    <li>
      <div className="agent-status-working-row" data-history={historyRequest !== undefined || undefined}>
        <InboxRow item={item} now={now} onOpen={onOpen} elapsed={elapsed} />
        {onShowHistory !== undefined && historyRequest !== undefined && (
          <IconButton
            size="small"
            variant="borderless"
            label="Show in edit history"
            icon={<Icon name="activity" size={12} />}
            onClick={() => {
              onShowHistory(historyRequest.job_id);
            }}
          />
        )}
        {stopRunId !== null && (
          <Button
            size="small"
            disabled={stopping}
            onClick={() => {
              void stop(stopRunId);
            }}
          >
            Stop
          </Button>
        )}
      </div>
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
    </li>
  );
}
