import { type ReactNode, useCallback, useEffect, useId, useRef, useState } from "react";

import { runAppCommand } from "../../app/appCommands";
import { Icon, IconButton, InlineNotice, LoadingStatus, MenuPopup } from "../../components";
import type { Draft, ProjectRow, SubmitReceipt } from "../../generated/bindings";
import { Composer } from "../composer/Composer";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import { ownAgent } from "../composer/recipient";
import { useHome } from "./HomeState";
import { chooseProjectReason, chosenProject, projectMenuActions } from "./startComposerModel";

/** The prompt of the empty start field on Home: two examples of what the agent can do (prototype). */
const homePlaceholder =
  'Tell the agent what you need, e.g. "Draft a spec for cash-out limits" or "Which specs still use offset paging?"';

/** The prompt of a project page's field. */
function projectPlaceholder(label: string): string {
  return `Tell the agent what you need in ${label}, e.g. "Draft a spec for usage limits"`;
}

/**
 * The start composer of Home and a project page (SPEC-014 D11, SPEC-015 D6, REQ-076.3–076.5): the
 * discussion composer as a card with no mode control, because everything typed goes to the agent,
 * which answers or drafts a new specification. On Home the project it starts in is the first
 * control of its row; its menu lists every loaded project and ends with Open project…. A project
 * page passes no `onChooseProject`: its project is the page's. Posting creates a project discussion
 * through the composer's own path and calls `onPosted`, which opens it on its project page. Until
 * a project is chosen the field takes text but Send waits, and the text moves into the chosen
 * project's composer. Each project keeps its own unposted discussion (the core's draft), through
 * navigation and restart.
 */
export function StartComposer({
  projects,
  projectId,
  onChooseProject,
  onPosted,
}: {
  /** The loaded projects in the sidebar's order; `null` while the catalog is being read. */
  projects: ReadonlyArray<ProjectRow> | null;
  /** The chosen project; one that is no longer loaded counts as none. */
  projectId: string | null;
  /** Chooses another project in the menu; absent where the project is fixed (a project page). */
  onChooseProject?: (projectId: string) => void;
  /** The core recorded the first message: the new project discussion `receipt.conversation_id`. */
  onPosted: (projectId: string, receipt: SubmitReceipt) => void;
}) {
  const home = useHome();
  // While the catalog is read the chosen project is not known to be gone: wait instead of
  // showing "Choose project" for a moment.
  const project = projects === null ? null : chosenProject(projects, projectId);
  const { startDrafts } = home;
  const chosenId = project?.id ?? null;
  useEffect(() => {
    if (chosenId !== null) startDrafts.open(chosenId);
  }, [chosenId, startDrafts]);
  const start = chosenId === null ? undefined : startDrafts.of(chosenId);

  const selector =
    onChooseProject === undefined ? undefined : (
      <ProjectSelector projects={projects ?? []} project={project} onChoose={onChooseProject} />
    );
  if (projects === null && projectId !== null) {
    return (
      <div className="home-start-composer">
        <div className="composer home-start-placeholder" data-presentation="start">
          <LoadingStatus>Opening the composer…</LoadingStatus>
        </div>
      </div>
    );
  }
  if (project === null) {
    return <UnboundComposer selector={selector} placeholder={homePlaceholder} />;
  }
  if (start === undefined) {
    return (
      <div className="home-start-composer">
        <div className="composer home-start-placeholder" data-presentation="start">
          <LoadingStatus>Opening the composer…</LoadingStatus>
        </div>
      </div>
    );
  }
  if (start.kind === "failed") {
    return (
      <div className="home-start-composer">
        <div className="composer" data-presentation="start">
          <InlineNotice>{start.failure}</InlineNotice>
        </div>
      </div>
    );
  }
  return (
    <ProjectStartComposer
      key={start.draft.id}
      draft={start.draft}
      selector={selector}
      placeholder={onChooseProject === undefined ? projectPlaceholder(project.label) : homePlaceholder}
      onPosted={(receipt) => {
        startDrafts.posted(project.id, start.draft.id);
        onPosted(project.id, receipt);
      }}
    />
  );
}

/** The composer of a chosen project; text written before the choice is moved into it once it is read. */
function ProjectStartComposer({
  draft,
  selector,
  placeholder,
  onPosted,
}: {
  draft: Draft;
  selector: ReactNode;
  placeholder: string;
  onPosted: (receipt: SubmitReceipt) => void;
}) {
  const { unboundText, setUnboundText } = useHome();
  const session = useComposerSession(draft);
  const snapshot = useComposerSnapshot(session);
  // Everything typed here goes to the agent (D6), whatever the saved draft holds.
  const toKind = snapshot.to.kind;
  useEffect(() => {
    if (snapshot.loaded && toKind !== "own_agent") session.setTo(ownAgent);
  }, [snapshot.loaded, toKind, session]);
  const [focusRequest, setFocusRequest] = useState(0);
  useEffect(() => {
    if (!snapshot.loaded || unboundText.trim() === "") return;
    setUnboundText("");
    void session.restoreQueued(unboundText).then(() => {
      setFocusRequest((count) => count + 1);
    });
  }, [snapshot.loaded, unboundText, setUnboundText, session]);
  return (
    <div className="home-start-composer">
      <Composer
        draft={draft}
        presentation="start"
        placeholder={placeholder}
        leading={selector}
        focusRequest={focusRequest}
        onPosted={onPosted}
      />
    </div>
  );
}

/**
 * The start composer before a project is chosen: the same field and control row, where Send waits
 * for a project and says why in its tooltip. There is no draft yet, because a draft belongs to a project; the text
 * is kept by Home and moves into the project's composer when one is chosen.
 */
function UnboundComposer({ selector, placeholder }: { selector: ReactNode; placeholder: string }) {
  const { unboundText, setUnboundText } = useHome();
  const reason = useId();
  return (
    <div className="home-start-composer">
      <div className="composer" data-presentation="start">
        <div className="composer-box">
          <div className="composer-field">
            <textarea
              className="composer-input"
              aria-label="Message"
              placeholder={placeholder}
              spellCheck
              rows={2}
              value={unboundText}
              onChange={(event) => {
                setUnboundText(event.target.value);
              }}
            />
          </div>
          <div className="composer-controls">
            {selector}
            <span className="composer-controls-spacer" />
            {/* The reason is read with the disabled Send; sighted users get it as the tooltip. */}
            <span id={reason} className="ps-visually-hidden">
              {chooseProjectReason}
            </span>
            <IconButton
              variant="prominent"
              size="small"
              label="Send"
              title={chooseProjectReason}
              icon={<Icon name="send" size={12} />}
              disabled
              aria-describedby={reason}
            />
          </div>
        </div>
      </div>
    </div>
  );
}

/**
 * The project the discussion starts in, as a compact pop-up in the composer's control row: the
 * project's name (or "Choose project") with a chevron. Its menu lists every
 * loaded project, the chosen one checked, then Open project…, which runs the Add project flow
 * (the sidebar selects the added project, which chooses it here too).
 */
function ProjectSelector({
  projects,
  project,
  onChoose,
}: {
  projects: ReadonlyArray<ProjectRow>;
  project: ProjectRow | null;
  onChoose: (projectId: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const actions = projectMenuActions(projects, project?.id ?? null, onChoose, () => {
    runAppCommand("add_project");
  });
  return (
    <span className="home-project-selector">
      <button
        ref={button}
        type="button"
        className="home-project-button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={project === null ? "Choose project" : `Project: ${project.label}`}
        title={project === null ? "Choose the project this discussion starts in" : project.path}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span className="home-project-label">{project?.label ?? "Choose project"}</span>
        <Icon name="menu" size={10} />
      </button>
      {open && (
        <MenuPopup
          label="Projects"
          actions={actions}
          anchor={button}
          align="start"
          onDismiss={close}
          onCloseAll={() => {
            close();
            button.current?.focus();
          }}
        />
      )}
    </span>
  );
}
