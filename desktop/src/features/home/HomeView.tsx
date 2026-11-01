import { type KeyboardEvent, useRef, useState } from "react";

import { Button, Icon, IconButton, InlineNotice, type MenuAction, MenuButton, useMinuteClock } from "../../components";
import type { DiscussionInboxRow, ProjectRow, SubmitReceipt } from "../../generated/bindings";
import {
  useDiscussionActions,
  useDiscussionScope,
  useDiscussionSelection,
} from "../discussions/DiscussionsContext";
import { DiscussionThread } from "../discussions/DiscussionThread";
import { type RenderThread, SideChatLayout } from "../discussions/SideChatLayout";
import { useCatalog } from "../projects/useCatalog";
import { useSpecificationMarks } from "../projects/useSpecificationMarks";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
import { PathText } from "../settings/PathText";
import { useJoinRequests } from "../collaboration/JoinRequests";
import { ContinueSection } from "./ContinueSection";
import { HomeSection } from "./HomeSection";
import { useHome } from "./HomeState";
import {
  countLabel,
  discussionLine,
  joinRequestLines,
  needsYouRows,
  projectDiscussionRows,
  workingRows,
} from "./homeModel";
import { ActionRow, NeedsYouSection } from "./NeedsYouSection";
import { SharedWithYouSection } from "./SharedWithYouSection";
import { SpecificationList } from "./SpecificationList";
import { StartComposer } from "./StartComposer";
import { useProjectDiscussions } from "./useProjectDiscussions";
import { WorkingSection } from "./WorkingSection";

import "./home.css";

/** What Home and the project page do outside themselves. */
export interface HomeActions {
  /** Shows a listed discussion where it lives. */
  onOpen: (item: DiscussionInboxRow) => void;
  /** The start composer posted: shows the new project discussion on its project page. */
  onStarted: (projectId: string, receipt: SubmitReceipt) => void;
  /** Shows a specification, in the document it was last read at. */
  onOpenSpecification: (specificationId: string) => void;
  /** Shows one document of a specification. */
  onOpenDocument: (specificationId: string, path: string) => void;
}

/**
 * Home, the content shown while nothing is selected (SPEC-015 REQ-096, D6): the start composer
 * with its project and model and no mode control, then one column of lists: what needs
 * the person and what runs, and what was shared with them and what to continue reading. Every
 * section is absent while it has nothing to list; with nothing needing the person Home says so
 * in one line. The composer starts a project discussion in the project chosen in its menu or last
 * chosen in the sidebar; choosing one in the menu does not leave Home.
 */
export function HomeView({ onOpen, onStarted, onOpenDocument }: HomeActions) {
  const home = useHome();
  const catalog = useCatalog("");
  const { inbox, failure, more, showMore } = home.waiting;
  const needsYou = inbox === null ? [] : needsYouRows(inbox.items);
  const working = inbox === null ? [] : workingRows(inbox.items);
  const joinRequests = useJoinRequests();
  const joins = joinRequestLines(joinRequests.requests, catalog.presentation);
  return (
    <main className="reader home" aria-label="Home">
      <div className="home-column">
        <div>
          <h1 className="home-title">Home</h1>
          {inbox !== null && (joins.length + needsYou.length + working.length > 0 || more) && (
            // The loaded inbox rows; "+" when more pages wait behind Show more. Nothing to count says nothing.
            <p className="home-subtitle">
              {countLabel(joins.length + needsYou.length)}
              {more ? "+" : ""} need you · {countLabel(working.length)}
              {more ? "+" : ""} working
            </p>
          )}
        </div>
        {catalog.catalogFailure !== null && (
          <InlineNotice title="Couldn’t load specifications">{catalog.catalogFailure}</InlineNotice>
        )}
        <StartComposer
          projects={catalog.presentation?.projects ?? null}
          projectId={home.composerProjectId}
          onChooseProject={home.chooseComposerProject}
          onPosted={onStarted}
        />
        {failure !== null && <InlineNotice title="Couldn’t load what needs you">{failure}</InlineNotice>}
        <div className="home-lanes">
          <div className="home-lane">
            {inbox !== null && needsYou.length === 0 && joins.length === 0 && (
              <p className="home-empty">Nothing needs your attention</p>
            )}
            <NeedsYouSection
              joinRequests={joins}
              items={needsYou}
              onOpen={onOpen}
              onReviewJoin={joinRequests.review}
            />
            <WorkingSection items={working} onOpen={onOpen} />
            {more && (
              <Button size="small" variant="borderless" onClick={showMore}>
                Show more discussions
              </Button>
            )}
          </div>
          <div className="home-lane">
            <SharedWithYouSection />
            <ContinueSection presentation={catalog.presentation} onOpenDocument={onOpenDocument} />
          </div>
        </div>
      </div>
    </main>
  );
}

/** The actions of a project's ⋯ menu, as the navigator offers them. */
export type ProjectActionsOf = (project: ProjectRow) => MenuAction[];

/**
 * A project's page (SPEC-015 REQ-096.2, D7): the project's name and folder with its ⋯ menu (the
 * navigator's), what blocks recovery in the project, the project's composer with no mode control,
 * its specifications as a table, and its own discussions with the creation proposals marked.
 * A project discussion opened here (from the list, the inbox or by posting) takes the page's whole
 * width with the standard thread, and Back to project returns to the overview.
 */
export function ProjectPage({
  project,
  projectActions,
  onOpen,
  onStarted,
  onOpenSpecification,
}: {
  project: ProjectRow;
  projectActions: ProjectActionsOf;
} & Omit<HomeActions, "onOpenDocument">) {
  const { owner } = useDiscussionScope();
  const { selectedId } = useDiscussionSelection();
  const { select } = useDiscussionActions();
  const catalog = useCatalog("");
  const marks = useSpecificationMarks();
  const listed = useProjectDiscussions(project.id);
  const now = useMinuteClock();
  const [menuOpen, setMenuOpen] = useState(false);
  const own = projectDiscussionRows(listed.items);
  const shownThread = owner !== null && "Project" in owner ? selectedId : null;

  if (shownThread !== null) {
    return (
      <ProjectThread
        project={project}
        conversationId={shownThread}
        onBack={() => {
          select(null);
        }}
      />
    );
  }
  return (
    <main className="reader home" aria-label={project.label}>
      <div className="home-column">
        <div className="home-heading">
          <div className="home-heading-text">
            <h1 className="home-title">{project.label}</h1>
            <p className="home-path">
              <PathText path={project.path} />
            </p>
          </div>
          <MenuButton
            label={`Actions for ${project.label}`}
            icon={<Icon name="more" />}
            actions={menuOpen ? projectActions(project) : []}
            open={menuOpen}
            onOpenChange={setMenuOpen}
          />
        </div>
        <RecoveryBlockerList
          placement={{ kind: "project", id: project.id }}
          layout="summary"
          showsReadFailure
        />
        <StartComposer
          projects={catalog.presentation?.projects ?? null}
          projectId={project.id}
          onPosted={onStarted}
        />
        <SpecificationList
          specifications={project.specifications}
          marks={marks.marks}
          onOpen={onOpenSpecification}
        />
        {listed.failure !== null && (
          <InlineNotice title="Couldn’t load the project’s discussions">{listed.failure}</InlineNotice>
        )}
        {own.length > 0 && (
          <HomeSection title="Project discussions" count={own.length}>
            {own.map((item) => (
              <ActionRow
                key={item.discussion.id}
                item={item}
                line={discussionLine(item, now)}
                onOpen={onOpen}
              />
            ))}
          </HomeSection>
        )}
        {listed.more && (
          <Button size="small" variant="borderless" onClick={listed.showMore}>
            Show more discussions
          </Button>
        )}
      </div>
    </main>
  );
}

/**
 * A project discussion over the page's whole width, as the Discussions view shows a
 * specification's thread: the standard thread (title, actions, transcript, Comment and Ask) under
 * a bar that returns to the project's page. A side chat of it (SPEC-033 REQ-253.3) is shown as in
 * the expanded browser: a column in the margin of the reading column.
 */
function ProjectThread({
  project,
  conversationId,
  onBack,
}: {
  project: ProjectRow;
  conversationId: string;
  onBack: () => void;
}) {
  const scope = useRef<HTMLElement>(null);
  // Escape returns to the project page, as it returns to the list in the Discussions panel; a
  // control that used the key (the composer's stop, a menu) has already prevented it.
  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (
      event.defaultPrevented ||
      event.key !== "Escape" ||
      event.ctrlKey ||
      event.altKey ||
      event.metaKey ||
      event.shiftKey ||
      event.nativeEvent.isComposing ||
      (event.target instanceof Element && event.target.closest("dialog, [popover]") !== null)
    )
      return;
    event.preventDefault();
    onBack();
  };
  const renderThread: RenderThread = (id, thread) => (
    <DiscussionThread
      conversationId={id}
      presentation="pane"
      shown={thread.shown}
      scope={scope}
      sideChats={thread.sideChats}
      sideChat={thread.sideChat}
    />
  );
  return (
    <section
      ref={scope}
      className="discussions-view home-project-thread"
      aria-label={`Discussion in ${project.label}`}
      onKeyDown={handleKeyDown}
    >
      <div className="discussions-view-thread">
        <div className="discussions-view-back">
          <IconButton
            variant="borderless"
            size="small"
            label={`Back to ${project.label}`}
            shortcut="Esc"
            icon={<Icon name="back" />}
            onClick={onBack}
          />
        </div>
        <SideChatLayout host="browser" parentId={conversationId} shown renderThread={renderThread} />
      </div>
    </section>
  );
}
