import { useRef, useState } from "react";

import { runAppCommand } from "../../app/appCommands";
import { Button, Icon, InlineNotice } from "../../components";
import type { DiscussionInboxRow, ProjectRow, SubmitReceipt } from "../../generated/bindings";
import { useCollaborationEnabled } from "../collaboration/useSharing";
import { useDiscussions } from "../discussions/DiscussionsContext";
import { DiscussionThread } from "../discussions/DiscussionThread";
import { canAddSpecification } from "../projects/treeModel";
import { useCatalog } from "../projects/useCatalog";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
import { useHome } from "./HomeState";
import { waitingStrip } from "./homeModel";
import { StartComposer } from "./StartComposer";
import { useProjectDiscussions } from "./useProjectDiscussions";
import { WaitingStrip } from "./WaitingStrip";

import "./home.css";

/** What Home and the project page do outside themselves. */
export interface HomeActions {
  /** Shows a listed discussion where it lives. */
  onOpen: (item: DiscussionInboxRow) => void;
  /** Shows a project's page (the sidebar selects it). */
  onShowProject: (projectId: string) => void;
  /** The start composer posted: shows the new project discussion on its project page. */
  onStarted: (projectId: string, receipt: SubmitReceipt) => void;
}

/**
 * Home, the content shown while nothing is selected (SPEC-014 D6, D11): a calm column with New
 * specification…, the start composer and "Waiting for you", the discussions across the catalog
 * that need the person. The composer starts a project discussion in the project chosen in its
 * menu or last chosen in the sidebar; choosing one in the menu does not leave Home. With nothing
 * waiting the strip is not drawn at all.
 */
export function HomeView({ onOpen, onStarted }: Omit<HomeActions, "onShowProject">) {
  const home = useHome();
  const catalog = useCatalog("");
  const strip = waitingStrip(home.waiting.items, home.waitingExpanded);
  return (
    <main className="reader home" aria-label="Home">
      <div className="home-column">
        <PageHeading title="Home" canAdd={canAddSpecification(catalog.presentation)} />
        {catalog.catalogFailure !== null && (
          <InlineNotice title="Couldn’t load specifications">{catalog.catalogFailure}</InlineNotice>
        )}
        <StartComposer
          projects={catalog.presentation?.projects ?? null}
          projectId={home.composerProjectId}
          onChooseProject={home.chooseComposerProject}
          onPosted={onStarted}
        />
        {home.waiting.failure !== null && (
          <InlineNotice title="Couldn’t load waiting discussions">{home.waiting.failure}</InlineNotice>
        )}
        {strip !== null && (
          <WaitingStrip
            strip={strip}
            expanded={home.waitingExpanded}
            onToggleExpanded={() => {
              home.setWaitingExpanded(!home.waitingExpanded);
            }}
            onOpen={onOpen}
          />
        )}
        {home.waitingExpanded && home.waiting.more && (
          <Button size="small" variant="borderless" onClick={home.waiting.showMore}>
            Show more discussions
          </Button>
        )}
      </div>
    </main>
  );
}

/**
 * A project's page (SPEC-014 D11, REQ-076.5): Home scoped to the project selected in the sidebar.
 * It shows the project's name with New specification… (the Add specification dialog for this
 * project), what blocks recovery in the project (as the project's placeholder showed), the start
 * composer with this project chosen, and the project's open discussions.
 * Choosing another project in the composer's menu shows that project's page. A project discussion
 * opened here (from the list, the inbox or by posting) takes the page's whole width with the
 * standard thread, and Back to project returns to the overview.
 */
export function ProjectPage({
  project,
  onOpen,
  onShowProject,
  onStarted,
}: { project: ProjectRow } & HomeActions) {
  const discussions = useDiscussions();
  const catalog = useCatalog("");
  const listed = useProjectDiscussions(project.id);
  const [expanded, setExpanded] = useState(false);
  const strip = waitingStrip(listed.items, expanded);
  const shownThread =
    discussions.owner !== null && "Project" in discussions.owner ? discussions.selectedId : null;

  if (shownThread !== null) {
    return (
      <ProjectThread
        project={project}
        conversationId={shownThread}
        onBack={() => {
          discussions.select(null);
        }}
      />
    );
  }
  return (
    <main className="reader home" aria-label={project.label}>
      <div className="home-column">
        <PageHeading
          title={project.label}
          detail={project.path}
          canAdd={canAddSpecification(catalog.presentation)}
        />
        <RecoveryBlockerList
          placement={{ kind: "project", id: project.id }}
          layout="summary"
          showsReadFailure
        />
        <StartComposer
          projects={catalog.presentation?.projects ?? null}
          projectId={project.id}
          onChooseProject={onShowProject}
          onPosted={onStarted}
        />
        {listed.failure !== null && (
          <InlineNotice title="Couldn’t load the project’s discussions">{listed.failure}</InlineNotice>
        )}
        {strip !== null && (
          <WaitingStrip
            title="Discussions"
            strip={strip}
            expanded={expanded}
            onToggleExpanded={() => {
              setExpanded(!expanded);
            }}
            onOpen={onOpen}
          />
        )}
        {listed.loaded && listed.items.length === 0 && listed.failure === null && (
          <p className="home-empty">No open discussions in this project</p>
        )}
        {expanded && listed.more && (
          <Button size="small" variant="borderless" onClick={listed.showMore}>
            Show more discussions
          </Button>
        )}
      </div>
    </main>
  );
}

/** The page's title row: its title (with the folder as the tooltip) and New specification…. */
function PageHeading({ title, detail, canAdd }: { title: string; detail?: string; canAdd: boolean }) {
  // Joining is offered where sharing exists: with Collaboration on. Single-user Home is unchanged.
  const collaborating = useCollaborationEnabled() === true;
  return (
    <div className="home-heading">
      <h1 className="home-title" title={detail}>
        {title}
      </h1>
      <div className="home-heading-actions">
        <Button
          size="small"
          variant="borderless"
          disabled={!canAdd}
          title="Add a specification folder to a project"
          onClick={() => {
            runAppCommand("add_specification");
          }}
        >
          <Icon name="add" size={12} />
          New specification…
        </Button>
        {collaborating && (
          <Button
            size="small"
            variant="borderless"
            title="Join a specification someone shares"
            onClick={() => {
              runAppCommand("join_specification");
            }}
          >
            Join shared specification…
          </Button>
        )}
      </div>
    </div>
  );
}

/**
 * A project discussion over the page's whole width, as the Discussions view shows a
 * specification's thread: the standard thread (title, actions, transcript, Comment and Ask) under
 * a bar that returns to the project's page.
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
  return (
    <section
      ref={scope}
      className="discussions-view home-project-thread"
      aria-label={`Discussion in ${project.label}`}
    >
      <div className="discussions-view-thread">
        <div className="discussions-view-back">
          <Button size="small" variant="borderless" onClick={onBack}>
            Back to {project.label}
          </Button>
        </div>
        <DiscussionThread conversationId={conversationId} presentation="pane" shown scope={scope} />
      </div>
    </section>
  );
}
